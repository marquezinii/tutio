//! Local-first persistence (SQLite). Everything the app needs works offline.
//!
//! Every per-person table is scoped by profile. Rows carry `updated_at` and deletions
//! leave a tombstone, so the optional cloud sync exchanges only what changed.

mod addons;
mod backup;
mod cache;
mod followed;
mod health;
mod household;
mod library;
mod lists;
mod migrations;
mod model;
mod pin;
mod prefs;
mod profiles;
mod progress;
mod settings;
mod taste;
mod trackers;
mod viewing;
mod watched;

pub(crate) use addons::marks_one_of;
pub use followed::{EPISODIC, FollowedSeries};
pub use household::{MAX_PROFILE_NAME, PROFILE_COLOR, profile_name, same_profile_name};
pub(crate) use household::{PER_PROFILE_TABLES, PROFILE_ORDER};
pub use lists::{MAX_LIST_ITEMS, MAX_LIST_NAME, MAX_LISTS, list_name};
pub(crate) use lists::{is_list_uid, item_key};
pub use model::{
    AddonEntry, BACKUP_FORMAT, Backup, CustomList, FINISHED_AT, LibraryItem, ListData, MergeCounts,
    Profile, ProfileData, Progress, SeenMark, TasteMark,
};
pub use pin::{
    PIN_ITERATIONS, PIN_TRIES, PinRefusal, PinTries, hash_pin, is_pin, is_pin_hash, switch_profile,
    verify_pin,
};
pub use prefs::PROFILE_FIELDS;
pub(crate) use prefs::{CARRIED_OVER, split_old_player};
pub use taste::MAX_TASTE_MARKS;
pub use trackers::{
    IMPORT_HEADROOM, Imported, MAX_MARK_TRIES, MAX_QUEUED_MARKS, QueuedMark, TrackerAccount,
    WaitingCode,
};
pub use viewing::ViewingStatus;
pub use watched::SeenSeries;

use rusqlite::{Connection, OptionalExtension, params};

use crate::clock::now;
use crate::error::Result;

/// Same cap as the cloud schema: one account, up to eight people.
pub const MAX_PROFILES: usize = 8;

/// The sync server's cap on an account's live seen marks, all profiles together (R-SYNC-10):
/// past it new ones stay on this device (`sync_full`). `scripts/model.test.mjs` keeps it equal
/// to the server's `watched_cap`.
pub const MAX_CLOUD_SEEN_MARKS: usize = 20000;

/// The same cap for positions (`progress_cap` on the server).
pub const MAX_CLOUD_PROGRESS: usize = 20000;

/// The latest date a backup or an import may carry (the end of year 9999): later ones (a
/// damaged or hand-edited file) would overflow the "one second later" of the next change.
const LATEST_DATE: i64 = 253_402_300_799;

/// A date from a file: within `0..=LATEST_DATE`.
fn sane_date(at: i64) -> i64 {
    at.clamp(0, LATEST_DATE)
}

/// The date of a local change: now, but always after the version it replaces (`previous`),
/// so a device whose clock runs behind still wins with the newer change.
fn stamp(previous: Option<i64>) -> i64 {
    previous.map_or(now(), |at| now().max(at.saturating_add(1)))
}

/// The profile a new device starts with (local id 1), which everything belongs to until the
/// person creates more. Not necessarily the main profile: that is whichever the account names.
pub const SEEDED_PROFILE: i64 = 1;

/// This device's database. Everything the app keeps is read and written through it.
pub struct Store {
    pub(crate) conn: Connection,
}

impl Store {
    /// Record a deletion. Call it before deleting the row: the deletion is dated after the
    /// row's own date even when this device's clock runs behind the one that wrote the row,
    /// or the cloud (last writer wins) would keep the row.
    pub(crate) fn tombstone(&self, profile: i64, kind: &str, key: &str) -> Result<()> {
        let row_at = match kind {
            "profile" => self.date_of("SELECT updated_at FROM profiles WHERE uid = ?1", [key])?,
            "addon" => self.date_of(
                "SELECT updated_at FROM addons WHERE transport_url = ?1",
                [key],
            )?,
            "library" => self.date_of(
                "SELECT updated_at FROM library WHERE profile_id = ?1 AND meta_id = ?2",
                params![profile, key],
            )?,
            "progress" => self.date_of(
                "SELECT updated_at FROM progress WHERE profile_id = ?1 AND video_id = ?2",
                params![profile, key],
            )?,
            "watched" => self.date_of(
                "SELECT marked_at FROM watched WHERE profile_id = ?1 AND item_id = ?2",
                params![profile, key],
            )?,
            "list" => self.date_of(
                "SELECT updated_at FROM lists WHERE profile_id = ?1 AND uid = ?2",
                params![profile, key],
            )?,
            // `lists::item_key`; no list uid holds a `|`.
            "list_item" => match key.split_once('|') {
                Some((list, title)) => self.date_of(
                    "SELECT updated_at FROM list_items
                     WHERE profile_id = ?1 AND list_uid = ?2 AND meta_id = ?3",
                    params![profile, list, title],
                )?,
                None => None,
            },
            _ => None,
        };
        self.conn.execute(
            "INSERT INTO tombstones (profile_id, kind, item_key, deleted_at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT DO UPDATE SET deleted_at = MAX(excluded.deleted_at, deleted_at + 1), dirty = 1",
            params![profile, kind, key, stamp(row_at)],
        )?;
        Ok(())
    }

    /// The date `sql` reads from one row, when that row exists.
    fn date_of(&self, sql: &str, key: impl rusqlite::Params) -> Result<Option<i64>> {
        Ok(self.conn.query_row(sql, key, |r| r.get(0)).optional()?)
    }

    /// Run `f` as one change: all of its writes land, or none do. A savepoint, so it also
    /// works inside a transaction already open (an import, a pull), where a second BEGIN fails.
    pub(crate) fn atomically<T>(&self, f: impl FnOnce() -> Result<T>) -> Result<T> {
        struct SavepointGuard<'a> {
            conn: &'a Connection,
            released: bool,
        }
        impl Drop for SavepointGuard<'_> {
            fn drop(&mut self) {
                if !self.released {
                    // Undo what it wrote, then close the savepoint (ROLLBACK TO leaves it open).
                    let _ = self
                        .conn
                        .execute_batch("ROLLBACK TO atomically; RELEASE atomically");
                }
            }
        }
        self.conn.execute_batch("SAVEPOINT atomically")?;
        let mut guard = SavepointGuard {
            conn: &self.conn,
            released: false,
        };
        let value = f()?;
        self.conn.execute_batch("RELEASE atomically")?;
        guard.released = true;
        Ok(value)
    }

    fn clear_tombstone(&self, profile: i64, kind: &str, key: &str) -> Result<()> {
        self.conn.execute(
            "DELETE FROM tombstones WHERE profile_id = ?1 AND kind = ?2 AND item_key = ?3",
            params![profile, kind, key],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) const P: i64 = SEEDED_PROFILE;

    pub(super) fn progress(video: &str, meta: &str, pos: f64) -> Progress {
        Progress {
            video_id: video.into(),
            meta_id: meta.into(),
            meta_type: "series".into(),
            name: meta.into(),
            poster: None,
            background: None,
            position_secs: pos,
            duration_secs: 100.0,
            updated_at: 0,
            stream: None,
        }
    }

    /// A change is dated now, but always after the version it replaces, even when that one
    /// was written by a device whose clock runs ahead.
    #[test]
    fn a_change_is_dated_after_what_it_replaces() {
        let t = now();
        assert!(stamp(None) >= t);
        assert!(stamp(Some(t - 100)) >= t, "an old version: now");
        let ahead = t + 10_000;
        assert_eq!(
            stamp(Some(ahead)),
            ahead + 1,
            "a version from the future: just after it"
        );
        assert_eq!(stamp(Some(i64::MAX)), i64::MAX, "no overflow");
    }

    /// Deleting a row written by a device whose clock runs ahead dates the deletion after the
    /// row, or the cloud (last writer wins) would bring the row back.
    #[test]
    fn a_deletion_is_dated_after_the_row_it_removes() {
        let s = Store::open_in_memory().unwrap();
        let ahead = now() + 10_000;
        s.conn
            .execute(
                "INSERT INTO watched (profile_id, item_id, meta_id, meta_type, name, marked_at)
                 VALUES (?1, 'tt1', 'tt1', 'movie', 'One', ?2)",
                params![P, ahead],
            )
            .unwrap();
        s.unmark_seen(P, "tt1").unwrap();
        let deleted_at: i64 = s
            .conn
            .query_row(
                "SELECT deleted_at FROM tombstones WHERE kind = 'watched' AND item_key = 'tt1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(deleted_at, ahead + 1);
        // Deleting again (another device's copy came back) moves the date on, never back.
        s.tombstone(P, "watched", "tt1").unwrap();
        let again: i64 = s
            .conn
            .query_row(
                "SELECT deleted_at FROM tombstones WHERE kind = 'watched' AND item_key = 'tt1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(again, ahead + 2);
    }

    /// Whatever is deleted (a profile, an add-on, a library entry, a position, a seen mark),
    /// the deletion is dated after that row's own date; with no row to read, it is dated now.
    #[test]
    fn every_kind_of_deletion_is_dated_after_its_row() {
        let s = Store::open_in_memory().unwrap();
        let ahead = now() + 10_000;
        s.conn
            .execute_batch(&format!(
                "UPDATE profiles SET uid = 'u1', updated_at = {ahead};
                 INSERT INTO addons (transport_url, position, manifest, updated_at)
                 VALUES ('https://a/manifest.json', 0, '{{}}', {ahead});
                 INSERT INTO library (profile_id, meta_id, meta_type, name, added_at, updated_at)
                 VALUES (1, 'tt1', 'movie', 'One', 1, {ahead});
                 INSERT INTO progress (profile_id, video_id, meta_id, meta_type, name,
                                       position_secs, duration_secs, updated_at)
                 VALUES (1, 'tt1', 'tt1', 'movie', 'One', 1, 100, {ahead});
                 INSERT INTO watched (profile_id, item_id, meta_id, meta_type, name, marked_at)
                 VALUES (1, 'tt1', 'tt1', 'movie', 'One', {ahead});"
            ))
            .unwrap();
        let deleted_at = |profile: i64, kind: &str, key: &str| -> i64 {
            s.tombstone(profile, kind, key).unwrap();
            s.conn
                .query_row(
                    "SELECT deleted_at FROM tombstones
                     WHERE profile_id = ?1 AND kind = ?2 AND item_key = ?3",
                    params![profile, kind, key],
                    |r| r.get(0),
                )
                .unwrap()
        };
        for (profile, kind, key) in [
            (0, "profile", "u1"),
            (0, "addon", "https://a/manifest.json"),
            (P, "library", "tt1"),
            (P, "progress", "tt1"),
            (P, "watched", "tt1"),
        ] {
            assert_eq!(deleted_at(profile, kind, key), ahead + 1, "{kind}");
        }
        let t = now();
        for (kind, key) in [("library", "tt404"), ("unknown", "tt1")] {
            let at = deleted_at(P, kind, key);
            assert!((t..ahead).contains(&at), "{kind}: {at}");
        }
    }

    #[test]
    fn atomically_rolls_back_and_releases_savepoint_on_panic() {
        let s = Store::open_in_memory().unwrap();
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = s.atomically::<()>(|| {
                s.set_setting("panicked_key", "1")?;
                panic!("boom inside transaction");
            });
        }));
        assert!(res.is_err());
        assert_eq!(s.setting("panicked_key").unwrap(), None);
        // Subsequent atomic operations must still work (no leaked savepoint).
        s.atomically(|| s.set_setting("after_panic", "ok")).unwrap();
        assert_eq!(s.setting("after_panic").unwrap().as_deref(), Some("ok"));
    }
}
