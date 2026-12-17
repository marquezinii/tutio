//! Optional cloud sync (Supabase: GoTrue auth + PostgREST), local-first.
//!
//! One sync cycle:
//! 1. **Pull** every table's rows whose server `synced_at` is past our cursor and apply
//!    them when they are at least as new as the local row (last-writer-wins on
//!    `updated_at`). Remote deletions arrive as rows with `deleted = true`.
//! 2. **Push** rows marked `dirty` locally (plus deletion tombstones) as batched upserts.
//! 3. Clear `dirty` only on rows that did not change while the push was in flight.
//!
//! Stream links (which can carry personal tokens) never leave the device.

mod account;
mod apply;
mod auth;
mod outbox;
mod rest;
mod wire;

pub use auth::SignUp;
pub use wire::{
    ACCOUNT_PREFIX, AddonChanges, AddonRow, Cloud, LibraryRow, OWNER_KEY, Outbox, ProfileRow,
    ProgressRow, Session, SettingRow, SyncReport, WatchedRow,
};

use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::OptionalExtension;

use crate::error::{Error, Result};
use crate::store::Store;
/// How long deletion markers are kept, here and on the server.
const TOMBSTONE_DAYS: i64 = 180;

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or_default()
}

impl Store {
    #[cfg(test)]
    fn uid_of(&self, profile_id: i64) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row(
                "SELECT uid FROM profiles WHERE id = ?1",
                [profile_id],
                |r| r.get(0),
            )
            .optional()?)
    }

    fn id_of(&self, uid: &str) -> Result<Option<i64>> {
        Ok(self
            .conn
            .prepare_cached("SELECT id FROM profiles WHERE uid = ?1")?
            .query_row([uid], |r| r.get(0))
            .optional()?)
    }

    #[cfg(test)]
    pub(crate) fn uid_for_test(&self, id: i64) -> String {
        self.uid_of(id).unwrap().unwrap()
    }
}

const TABLES: [&str; 6] = [
    "profiles", "addons", "library", "progress", "watched", "settings",
];

/// Add-on rows under the address this app stores them by (`…/manifest.json`, see
/// `addon::normalize_transport_url`): other apps may write `…/manifest.json/` or leave the
/// manifest name out. An address that can't be read stays as it is. Rows that end up under
/// one address collapse to the newest (a removal wins a tie), in their first order.
fn normalised_addons(rows: &[AddonRow]) -> Vec<AddonRow> {
    let mut out: Vec<AddonRow> = Vec::new();
    for r in rows {
        let row = AddonRow {
            transport_url: normal_spelling(&r.transport_url),
            ..r.clone()
        };
        match out
            .iter_mut()
            .find(|o| o.transport_url == row.transport_url)
        {
            Some(o) if (row.updated_at, row.deleted) > (o.updated_at, o.deleted) => *o = row,
            Some(_) => {}
            None => out.push(row),
        }
    }
    out
}

fn normal_spelling(url: &str) -> String {
    crate::addon::normalize_transport_url(url).unwrap_or_else(|_| url.to_owned())
}

/// Live rows synced under another spelling than this app's: retired on the server, or
/// removing the add-on here would leave them live there for new devices to install again.
fn misspelled_live(rows: &[AddonRow]) -> impl Iterator<Item = &str> {
    rows.iter()
        .filter(|r| !r.deleted && normal_spelling(&r.transport_url) != r.transport_url)
        .map(|r| r.transport_url.as_str())
}

fn cursor_key(user: &str, table: &str) -> String {
    format!("sync.cursor.{user}.{table}")
}

/// Add-ons installed on another device that this one still has to fetch. Kept on the device
/// (written with the cursor that moved past them), so a failed install or push retries on the
/// next sync instead of depending on the pull overlap.
fn pending_key(user: &str) -> String {
    format!("sync.pending_addons.{user}")
}

impl Store {
    /// The main profile: the account's choice when this device has that profile, else the
    /// first one (lowest position, then oldest), which is also what a new account records.
    pub fn owner_profile_id(&self) -> Result<Option<i64>> {
        if let Some(uid) = self.setting(OWNER_KEY)?
            && let Some(id) = self.id_of(&uid)?
        {
            return Ok(Some(id));
        }
        Ok(self
            .conn
            .query_row(
                "SELECT id FROM profiles ORDER BY position, id LIMIT 1",
                [],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// Land one pull: every table, the cursors and the "joined" mark, in one transaction (it
    /// lands whole or not at all, and SQLite writes it in one go instead of once per row).
    pub fn apply_pull(
        &self,
        user_id: &str,
        rows: &Outbox,
        cursors: &[Option<String>; 6],
        first_sync: bool,
    ) -> Result<usize> {
        let mut pulled = 0;
        let tx = self.conn.unchecked_transaction()?;
        // First sign-in on this device: a fresh install adopts the account's profiles instead
        // of adding an empty one, and a used one merges same-name profiles (no duplicates).
        let pristine_uid = if first_sync && !rows.profiles.is_empty() && self.is_pristine()? {
            self.profiles()?.first().map(|p| p.uid.clone())
        } else {
            None
        };
        pulled += self.apply_profiles(&rows.profiles)?;
        if let Some(uid) = pristine_uid {
            self.drop_pristine_default(&uid)?;
        } else if first_sync {
            self.merge_same_name_profiles(&rows.profiles)?;
        }
        let addons = normalised_addons(&rows.addons);
        let changes = self.apply_addons(&addons)?;
        self.track_pending_addons(user_id, &addons, &changes.install)?;
        pulled += self.apply_library(&rows.library)?;
        pulled += self.apply_progress(&rows.progress)?;
        pulled += self.apply_watched(&rows.watched)?;
        pulled += self.apply_settings(&rows.settings)?;
        self.settle_owner()?;
        for (table, c) in TABLES.iter().zip(cursors) {
            if let Some(c) = c {
                self.set_setting(&cursor_key(user_id, table), c)?;
            }
        }
        self.set_setting(&format!("sync.joined.{user_id}"), "1")?;
        tx.commit()?;
        Ok(pulled)
    }

    /// After a pull: give the account a main profile when it has none yet, or when its
    /// profile was deleted. Chosen from synced data only (position, then uid), so two devices
    /// doing this at once write the same answer.
    fn settle_owner(&self) -> Result<()> {
        if let Some(uid) = self.setting(OWNER_KEY)?
            && self.id_of(&uid)?.is_some()
        {
            return Ok(());
        }
        let first: Option<String> = self
            .conn
            .query_row(
                "SELECT uid FROM profiles ORDER BY position, uid LIMIT 1",
                [],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(uid) = first {
            self.set_setting(OWNER_KEY, &uid)?;
        }
        Ok(())
    }

    pub fn pending_addons(&self, user: &str) -> Result<Vec<AddonRow>> {
        Ok(self
            .setting(&pending_key(user))?
            .and_then(|v| serde_json::from_str(&v).ok())
            .unwrap_or_default())
    }

    fn set_pending_addons(&self, user: &str, rows: &[AddonRow]) -> Result<()> {
        if rows.is_empty() {
            self.conn
                .execute("DELETE FROM settings WHERE key = ?1", [pending_key(user)])?;
            Ok(())
        } else {
            self.set_setting(&pending_key(user), &serde_json::to_string(rows)?)
        }
    }

    /// An add-on from the cloud was installed here (or can't be: it was removed meanwhile).
    pub fn drop_pending_addon(&self, user: &str, url: &str) -> Result<()> {
        let mut rows = self.pending_addons(user)?;
        rows.retain(|r| r.transport_url != url);
        self.set_pending_addons(user, &rows)
    }

    /// Fold a pull's add-on rows into the pending list: new installs join it, rows deleted
    /// or already installed here leave it. Rows come oldest first, so the last one wins.
    fn track_pending_addons(
        &self,
        user: &str,
        pulled: &[AddonRow],
        install: &[String],
    ) -> Result<()> {
        let mut rows = self.pending_addons(user)?;
        for r in pulled {
            rows.retain(|p| p.transport_url != r.transport_url);
            if !r.deleted && install.contains(&r.transport_url) {
                rows.push(r.clone());
            }
        }
        let installed: Vec<String> = {
            let mut stmt = self.conn.prepare("SELECT transport_url FROM addons")?;
            stmt.query_map([], |q| q.get(0))?
                .collect::<rusqlite::Result<_>>()?
        };
        rows.retain(|r| !installed.contains(&r.transport_url));
        self.set_pending_addons(user, &rows)
    }
}

/// What one sync did, and what the shell still has to do.
#[derive(Debug)]
pub struct SyncOutcome {
    pub report: SyncReport,
    /// Add-ons to fetch and install here (adopt their synced flags after installing).
    pub install: Vec<AddonRow>,
    /// A push that failed after the pull was applied: the pulled data and `install` still
    /// count, the unsent changes go out next time.
    pub push_error: Option<Error>,
}

/// Run one pull-then-push cycle. The store lock is only held between network calls.
pub async fn sync_once(
    http: &reqwest::Client,
    cloud: &Cloud,
    session: &Session,
    store: &Mutex<Store>,
) -> Result<SyncOutcome> {
    let mut report = SyncReport::default();
    let epoch = "1970-01-01T00:00:00+00:00".to_owned();
    let cursor = |table: &str| -> String {
        store
            .lock()
            .unwrap()
            .setting(&cursor_key(&session.user_id, table))
            .ok()
            .flatten()
            .unwrap_or_else(|| epoch.clone())
    };

    // 1. pull (profiles first so the other tables can map profile uids)
    // The first sync of this device with this account: recorded once it succeeds, not read
    // off the cursor, which stays at the start while the account is still empty (and would
    // run the joining steps again on every sync).
    let joined_key = format!("sync.joined.{}", session.user_id);
    // Devices that synced before this marker existed have a cursor past the start.
    let first_sync =
        store.lock().unwrap().setting(&joined_key)?.is_none() && cursor("profiles") == epoch;
    let (profiles, c1) = cloud
        .pull::<ProfileRow>(http, session, "profiles", "uid", &cursor("profiles"))
        .await?;
    let (addons, c2) = cloud
        .pull::<AddonRow>(http, session, "addons", "transport_url", &cursor("addons"))
        .await?;
    let (library, c3) = cloud
        .pull::<LibraryRow>(
            http,
            session,
            "library",
            "profile_uid,meta_id",
            &cursor("library"),
        )
        .await?;
    let (progress, c4) = cloud
        .pull::<ProgressRow>(
            http,
            session,
            "progress",
            "profile_uid,video_id",
            &cursor("progress"),
        )
        .await?;
    let (watched, c5) = cloud
        .pull::<WatchedRow>(
            http,
            session,
            "watched",
            "profile_uid,item_id",
            &cursor("watched"),
        )
        .await?;
    let (settings, c6) = cloud
        .pull::<SettingRow>(http, session, "settings", "key", &cursor("settings"))
        .await?;
    {
        let pulled = Outbox {
            profiles,
            addons,
            library,
            progress,
            watched,
            settings,
        };
        let cursors = [c1, c2, c3, c4, c5, c6];
        report.pulled +=
            store
                .lock()
                .unwrap()
                .apply_pull(&session.user_id, &pulled, &cursors, first_sync)?;
    }

    // 2. push
    // Each table on its own: one rejected batch must not stop the others from syncing.
    let out = {
        let st = store.lock().unwrap();
        st.prune_finished_progress()?;
        st.outbox()?
    };
    let mut done = Outbox::default();
    let mut failure = None;
    macro_rules! push {
        ($field:ident, $table:literal) => {
            match cloud.push(http, session, $table, &out.$field).await {
                Ok(()) => done.$field = out.$field.clone(),
                Err(e) => {
                    failure.get_or_insert(e);
                }
            }
        };
    }
    push!(profiles, "profiles");
    push!(addons, "addons");
    push!(library, "library");
    push!(progress, "progress");
    push!(watched, "watched");
    push!(settings, "settings");
    report.pushed = done.len();
    let st = store.lock().unwrap();
    st.mark_pushed(&done)?;
    // Sent deletions older than the server keeps them (see the 20261216 migration).
    st.conn.execute(
        "DELETE FROM tombstones WHERE dirty = 0 AND deleted_at < ?1",
        [now() - TOMBSTONE_DAYS * 86_400],
    )?;
    Ok(SyncOutcome {
        report,
        install: st.pending_addons(&session.user_id)?,
        push_error: failure,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{DEFAULT_PROFILE, Progress};
    pub(super) fn progress(video: &str, pos: f64, at: i64) -> Progress {
        Progress {
            video_id: video.into(),
            meta_id: "tt1".into(),
            meta_type: "series".into(),
            name: "One".into(),
            poster: None,
            background: None,
            position_secs: pos,
            duration_secs: 100.0,
            updated_at: at,
            stream: Some("{\"url\":\"secret\"}".into()),
        }
    }

    fn fastest_of_three(mut f: impl FnMut()) -> std::time::Duration {
        (0..3)
            .map(|_| {
                let t = std::time::Instant::now();
                f();
                t.elapsed()
            })
            .min()
            .unwrap()
    }

    /// A sync that brings nothing must not hold the store for long: the app's commands wait
    /// on the same lock. Measured at ~0.4 s for 19,000 rows before (release build).
    #[test]
    fn an_empty_pull_applies_quickly_on_a_big_store() {
        let s = Store::open_in_memory().unwrap();
        for i in 0..19_000 {
            s.add_to_library(DEFAULT_PROFILE, &format!("tt{i:07}"), "movie", "Film", None)
                .unwrap();
        }
        let out = s.outbox().unwrap();
        s.mark_pushed(&out).unwrap();
        s.apply_pull("user1", &Outbox::default(), &Default::default(), false)
            .unwrap();
        // The fastest of three: one slow moment on a busy machine is not the code.
        let took = fastest_of_three(|| {
            let pulled = s
                .apply_pull("user1", &Outbox::default(), &Default::default(), false)
                .unwrap();
            assert_eq!(pulled, 0);
        });
        assert!(took < std::time::Duration::from_millis(50), "{took:?}");
    }

    /// Every pull re-reads the last two minutes (OVERLAP_SECS), so right after a big push the
    /// next sync gets its own rows back. Telling them apart must not hold the store for long.
    #[test]
    fn echoed_rows_apply_quickly_on_a_big_store() {
        let s = Store::open_in_memory().unwrap();
        for i in 0..19_000 {
            s.add_to_library(DEFAULT_PROFILE, &format!("tt{i:07}"), "movie", "Film", None)
                .unwrap();
        }
        let out = s.outbox().unwrap();
        s.mark_pushed(&out).unwrap();
        let echo = Outbox {
            profiles: out.profiles.clone(),
            library: out.library.clone(),
            ..Outbox::default()
        };
        let took = fastest_of_three(|| {
            let pulled = s
                .apply_pull("user1", &echo, &Default::default(), false)
                .unwrap();
            assert_eq!(pulled, 0);
        });
        // 554 ms in a release build before statements were cached.
        let limit = if cfg!(debug_assertions) { 500 } else { 150 };
        assert!(took < std::time::Duration::from_millis(limit), "{took:?}");
    }

    #[test]
    fn addons_from_other_devices_stay_pending_until_installed() {
        let st = Store::open_in_memory().unwrap();
        let row = |url: &str, at, deleted| AddonRow {
            transport_url: url.into(),
            position: 0,
            enabled: true,
            updated_at: at,
            deleted,
        };
        let pulled = [
            row("https://a.example/manifest.json", 10, false),
            row("https://b.example/manifest.json", 10, false),
        ];
        let changes = st.apply_addons(&pulled).unwrap();
        st.track_pending_addons("u", &pulled, &changes.install)
            .unwrap();
        assert_eq!(st.pending_addons("u").unwrap().len(), 2);
        // A failed install leaves it pending; a later pull without it changes nothing.
        st.track_pending_addons("u", &[], &[]).unwrap();
        assert_eq!(st.pending_addons("u").unwrap().len(), 2);
        // Removed on the other device before this one got to it.
        let gone = [row("https://b.example/manifest.json", 20, true)];
        st.track_pending_addons("u", &gone, &[]).unwrap();
        let left = st.pending_addons("u").unwrap();
        assert_eq!(left.len(), 1);
        st.drop_pending_addon("u", &left[0].transport_url).unwrap();
        assert!(st.pending_addons("u").unwrap().is_empty());
        assert!(st.setting("sync.pending_addons.u").unwrap().is_none());
    }

    #[test]
    fn every_device_agrees_on_the_main_profile() {
        let a = Store::open_in_memory().unwrap();
        a.create_profile("Ana", "#8CA0C8", None).unwrap();
        a.create_profile("Leo", "#8CA0C8", None).unwrap();
        a.settle_owner().unwrap();
        let owner = a.setting(OWNER_KEY).unwrap().unwrap();
        assert_eq!(owner, a.uid_for_test(DEFAULT_PROFILE));

        // Device B gets the same profiles in another order, so its local ids differ.
        let b = Store::open_in_memory().unwrap();
        let mut rows = a.outbox().unwrap().profiles;
        rows.reverse();
        b.apply_profiles(&rows).unwrap();
        b.apply_settings(&a.outbox().unwrap().settings).unwrap();
        b.settle_owner().unwrap();
        let on_b = b.owner_profile_id().unwrap().unwrap();
        assert_eq!(b.uid_for_test(on_b), owner);
        assert_ne!(
            on_b,
            b.profiles().unwrap().iter().map(|p| p.id).min().unwrap()
        );
    }
}
