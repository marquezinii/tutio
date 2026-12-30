//! Profiles: the people sharing the app, each with their own library and history.

use rusqlite::{OptionalExtension, params};

use super::{
    MAX_PROFILES, PER_PROFILE_TABLES, PROFILE_ORDER, Profile, ProfileData, Store, now, profile_name,
};
use crate::error::{Error, Result};

/// The highest place in the profile list a backup can restore (places are only an order).
const MAX_POSITION: i64 = 1000;

impl Store {
    /// The profile this device starts on: the one saved as active if it is still here, else
    /// the first one.
    pub fn starting_profile(&self) -> Result<i64> {
        let profiles = self.profiles()?;
        Ok(self
            .setting(crate::keys::ACTIVE_PROFILE)?
            .and_then(|v| v.parse::<i64>().ok())
            .filter(|id| profiles.iter().any(|p| p.id == *id))
            .or_else(|| profiles.first().map(|p| p.id))
            .unwrap_or(super::SEEDED_PROFILE))
    }

    /// After a sync the profile in use (`active`) may be gone (merged into the account's copy,
    /// or deleted on another device): the one it was merged into (saved as active then), or the
    /// first profile, takes its place and is saved as the active one. `Some(id)` when that
    /// happened.
    pub fn replace_missing_profile(&self, active: i64) -> Result<Option<i64>> {
        let profiles = self.profiles()?;
        if profiles.is_empty() || profiles.iter().any(|p| p.id == active) {
            return Ok(None);
        }
        let next = self.starting_profile()?;
        self.set_setting(crate::keys::ACTIVE_PROFILE, &next.to_string())?;
        Ok(Some(next))
    }

    pub fn profiles(&self) -> Result<Vec<Profile>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT id, uid, name, color, position, avatar, pin IS NOT NULL, kids FROM profiles
             ORDER BY {PROFILE_ORDER}"
        ))?;
        let rows = stmt.query_map([], |r| {
            Ok(Profile {
                id: r.get(0)?,
                uid: r.get(1)?,
                name: r.get(2)?,
                color: r.get(3)?,
                position: r.get(4)?,
                avatar: r.get(5)?,
                locked: r.get(6)?,
                kids: r.get::<_, i64>(7)? != 0,
            })
        })?;
        let mut list: Vec<Profile> = rows.collect::<Result<_, _>>()?;
        // The main profile speaks for the household: a kids mark on it is not followed, or
        // nobody could manage the household from the app (R-PROF-10).
        if list.iter().any(|p| p.kids)
            && let Some(main) = self.main_profile_id()?
        {
            for p in list.iter_mut().filter(|p| p.id == main) {
                p.kids = false;
            }
        }
        Ok(list)
    }

    /// Add a profile at the end of the list (the interface does it through
    /// [`Store::add_profile`]). Refused with a code the interface translates:
    /// `profile_name_empty`, or `profile_limit` at [`MAX_PROFILES`] (R-PROF-1).
    pub fn create_profile(&self, name: &str, color: &str, avatar: Option<&str>) -> Result<Profile> {
        let name = profile_name(name)?;
        if self.profiles()?.len() >= MAX_PROFILES {
            return Err(Error::Invalid("profile_limit".into()));
        }
        let t = now();
        self.conn.execute(
            "INSERT INTO profiles (name, color, avatar, position, created_at, updated_at)
             VALUES (?1, ?2, ?3, (SELECT COALESCE(MAX(position) + 1, 0) FROM profiles), ?4, ?4)",
            params![name, color, avatar, t],
        )?;
        let id = self.conn.last_insert_rowid();
        self.profiles()?
            .into_iter()
            .find(|p| p.id == id)
            .ok_or_else(|| Error::Invalid("profile vanished after insert".into()))
    }

    pub fn update_profile(
        &self,
        id: i64,
        name: &str,
        color: &str,
        avatar: Option<&str>,
    ) -> Result<()> {
        let name = profile_name(name)?;
        self.conn.execute(
            "UPDATE profiles SET name = ?2, color = ?3, avatar = ?4,
               updated_at = MAX(?5, updated_at + 1), dirty = 1
             WHERE id = ?1",
            params![id, name, color, avatar, now()],
        )?;
        Ok(())
    }

    /// Restoring a backup: the profile gets back the avatar and the place in the list it had
    /// there. What the backup doesn't say (older backups) stays as it is. The place is only an
    /// order, kept within `0..=MAX_POSITION`: a huge one would overflow the next new profile's.
    pub fn restore_profile_look(&self, id: i64, data: &ProfileData) -> Result<()> {
        let position = data.position.map(|p| p.clamp(0, MAX_POSITION));
        self.conn.execute(
            "UPDATE profiles SET avatar = COALESCE(?2, avatar), position = COALESCE(?3, position),
               updated_at = MAX(?4, updated_at + 1), dirty = 1
             WHERE id = ?1
               AND NOT (avatar IS COALESCE(?2, avatar) AND position IS COALESCE(?3, position))",
            params![id, data.avatar, position, now()],
        )?;
        Ok(())
    }

    /// Puts `id` first in the list, keeping the others' order: with no main profile recorded,
    /// the first one is the main one, and a restore must not hand that over.
    pub fn keep_first(&self, id: i64) -> Result<()> {
        let min_other: Option<i64> = self.conn.query_row(
            "SELECT MIN(position) FROM profiles WHERE id != ?1",
            [id],
            |r| r.get(0),
        )?;
        let Some(min_other) = min_other else {
            return Ok(());
        };
        if min_other < 1 {
            self.conn.execute(
                "UPDATE profiles SET position = position + ?2,
                   updated_at = MAX(?3, updated_at + 1), dirty = 1
                 WHERE id != ?1",
                params![id, 1 - min_other, now()],
            )?;
        }
        self.conn.execute(
            "UPDATE profiles SET position = ?2, updated_at = MAX(?3, updated_at + 1), dirty = 1
             WHERE id = ?1 AND position != ?2",
            params![id, (min_other - 1).max(0), now()],
        )?;
        Ok(())
    }

    /// The PIN hash of profile `id`, when it has one (checked with `pin::verify_pin`).
    pub fn profile_pin(&self, id: i64) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row("SELECT pin FROM profiles WHERE id = ?1", [id], |r| r.get(0))
            .optional()?
            .flatten())
    }

    /// Records whether the account marks profile `id` as a kids profile, like
    /// [`Store::set_account_pin`]: the account's alone, never a change of this device's.
    pub fn set_account_kids(&self, id: i64, kids: bool) -> Result<()> {
        self.conn.execute(
            "UPDATE profiles SET kids = ?2 WHERE id = ?1",
            params![id, kids],
        )?;
        Ok(())
    }

    /// Records the PIN hash the account holds for profile `id` (`None`: no PIN), without dating
    /// it as a change of this device's: PINs are the account's, set on its web page and only
    /// read here (pulls do this; tests too). Never sent.
    pub fn set_account_pin(&self, id: i64, hash: Option<&str>) -> Result<()> {
        self.conn.execute(
            "UPDATE profiles SET pin = ?2 WHERE id = ?1",
            params![id, hash.filter(|h| !h.is_empty())],
        )?;
        Ok(())
    }

    /// Deletes a profile and all of its data. Neither the last remaining profile nor the main
    /// one can be deleted; who may delete whom is [`Store::check_profile_delete`].
    pub fn delete_profile(&self, id: i64) -> Result<()> {
        let profiles = self.profiles()?;
        if profiles.len() <= 1 {
            return Err(Error::Invalid("last_profile".into()));
        }
        if self.main_profile_id()? == Some(id) {
            return Err(Error::Invalid("main_profile".into()));
        }
        if let Some(p) = profiles.iter().find(|p| p.id == id) {
            self.tombstone(0, "profile", &p.uid)?;
        }
        self.erase_profile(id)
    }

    /// Remove a profile's row and everything kept under it (library, progress, seen marks,
    /// their deletion markers, its preferences and its connected services). Checks no rule and records no
    /// deletion: the caller did both, is applying a deletion the account already has, or merged
    /// the profile into another one.
    pub(crate) fn erase_profile(&self, id: i64) -> Result<()> {
        self.atomically(|| {
            self.erase_viewing(id)?;
            // Its connections to Trakt and SIMKL (this device's only, C-1) and its taste too.
            for table in PER_PROFILE_TABLES.iter().chain(&[
                "tombstones",
                "tracker_queue",
                "tracker_accounts",
                "taste_marks",
                "taste_pool",
                "source_habits",
            ]) {
                self.conn
                    .execute(&format!("DELETE FROM {table} WHERE profile_id = ?1"), [id])?;
            }
            self.conn.execute(
                "DELETE FROM settings WHERE key IN (?1, ?2)
                   OR key IN (SELECT ?3 || uid FROM profiles WHERE id = ?4)
                   OR key IN (SELECT ?5 || uid FROM profiles WHERE id = ?4)",
                params![
                    crate::keys::subs_choice(id),
                    crate::keys::pin_tries(id),
                    crate::keys::PROFILE_PREFS_PREFIX,
                    id,
                    crate::keys::LANGUAGE_RATING_PREFIX
                ],
            )?;
            self.conn
                .execute("DELETE FROM profiles WHERE id = ?1", [id])?;
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::ProfileData;
    use crate::store::tests::P;

    /// `keep_first` puts one profile first and keeps the others' order, ties included.
    #[test]
    fn keep_first_moves_one_profile_and_keeps_the_rest() {
        let s = Store::open_in_memory().unwrap();
        let b = s.create_profile("B", "#000", None).unwrap().id;
        let c = s.create_profile("C", "#000", None).unwrap().id;
        let at = |id: i64, position: i64| {
            s.restore_profile_look(
                id,
                &ProfileData {
                    position: Some(position),
                    ..Default::default()
                },
            )
            .unwrap();
        };
        at(P, 0);
        at(b, 0);
        at(c, 3);
        s.keep_first(c).unwrap();
        let order: Vec<i64> = s.profiles().unwrap().iter().map(|p| p.id).collect();
        // P and b stay tied, in uid order (the list's tie-break, the same as the main one's).
        let mut tied = [P, b];
        tied.sort_by_key(|id| s.uid_for_test(*id));
        assert_eq!(order, [c, tied[0], tied[1]]);
        assert_eq!(s.main_profile_id().unwrap(), Some(c));
        // Already first: nothing changes.
        s.keep_first(c).unwrap();
        let again: Vec<i64> = s.profiles().unwrap().iter().map(|p| p.id).collect();
        assert_eq!(again, order);
    }

    /// A backup's place in the list is only an order: a huge one (a hand-edited or damaged
    /// file) once made the next new profile's place overflow into a value the list can't
    /// read, and the app couldn't start again.
    #[test]
    fn a_backup_place_in_the_list_cannot_break_it() {
        let s = Store::open_in_memory().unwrap();
        for position in [i64::MAX, i64::MIN, -5] {
            let look = ProfileData {
                position: Some(position),
                ..Default::default()
            };
            s.restore_profile_look(P, &look).unwrap();
            s.create_profile(&format!("after {position}"), "#000", None)
                .unwrap();
            let list = s.profiles().unwrap();
            assert!(
                list.iter()
                    .all(|p| (0..=MAX_POSITION + MAX_PROFILES as i64).contains(&p.position))
            );
        }
    }

    /// Deleting a profile takes its library, positions, seen marks and deletion markers with
    /// it, and leaves one marker for the profile itself (kept under profile 0, like add-ons').
    #[test]
    fn deleting_a_profile_leaves_only_its_own_deletion_marker() {
        let s = Store::open_in_memory().unwrap();
        let kid = s.create_profile("Kid", "#000", None).unwrap();
        s.add_to_library(kid.id, "tt1", "movie", "One", None)
            .unwrap();
        s.add_to_library(kid.id, "tt2", "movie", "Two", None)
            .unwrap();
        s.remove_from_library(kid.id, "tt2").unwrap();
        // Finished: it gets a seen mark too.
        s.save_progress(kid.id, &crate::store::tests::progress("tt3", "tt3", 95.0))
            .unwrap();
        s.delete_profile(kid.id).unwrap();
        for table in ["library", "progress", "watched", "tombstones"] {
            let left: i64 = s
                .conn
                .query_row(
                    &format!("SELECT COUNT(*) FROM {table} WHERE profile_id = ?1"),
                    [kid.id],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(left, 0, "{table}");
        }
        let markers: Vec<(i64, String, String)> = s
            .conn
            .prepare("SELECT profile_id, kind, item_key FROM tombstones")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(markers, [(0, "profile".to_string(), kid.uid)]);
    }

    #[test]
    fn profiles_keep_data_apart_and_delete_cleanly() {
        let s = Store::open_in_memory().unwrap();
        let kid = s.create_profile("Ana", "#ff0000", Some("fox")).unwrap();
        assert_eq!(kid.avatar.as_deref(), Some("fox"));
        s.add_to_library(P, "tt1", "movie", "One", None).unwrap();
        s.add_to_library(kid.id, "tt2", "movie", "Two", None)
            .unwrap();
        assert_eq!(s.library(P).unwrap().len(), 1);
        assert_eq!(s.library(kid.id).unwrap()[0].meta_id, "tt2");
        s.delete_profile(kid.id).unwrap();
        assert_eq!(s.profiles().unwrap().len(), 1);
        assert!(s.delete_profile(P).is_err(), "the last profile stays");
        assert!(s.create_profile("  ", "#000", None).is_err());
        for i in 0..7 {
            s.create_profile(&format!("p{i}"), "#000", None).unwrap();
        }
        assert_eq!(s.profiles().unwrap().len(), MAX_PROFILES);
        assert!(
            s.create_profile("ninth", "#000", None).is_err(),
            "eight at most"
        );
    }
}

#[cfg(test)]
mod active_profile_tests {
    use crate::Store;
    use crate::keys::ACTIVE_PROFILE;

    /// A device starts on the profile saved as active while it exists, else the first.
    #[test]
    fn the_device_starts_on_the_saved_profile_or_the_first() {
        let st = Store::open_in_memory().unwrap();
        let first = st.profiles().unwrap()[0].id;
        assert_eq!(st.starting_profile().unwrap(), first);
        let kid = st.create_profile("Kid", "#fff", None).unwrap().id;
        st.set_setting(ACTIVE_PROFILE, &kid.to_string()).unwrap();
        assert_eq!(st.starting_profile().unwrap(), kid);
        st.set_setting(ACTIVE_PROFILE, "999").unwrap();
        assert_eq!(st.starting_profile().unwrap(), first);
    }

    /// A profile gone after a sync is replaced by the first one, which is saved as active.
    #[test]
    fn a_profile_gone_after_a_sync_is_replaced_by_the_first() {
        let st = Store::open_in_memory().unwrap();
        let first = st.profiles().unwrap()[0].id;
        assert_eq!(st.replace_missing_profile(first).unwrap(), None);
        assert_eq!(st.replace_missing_profile(999).unwrap(), Some(first));
        assert_eq!(
            st.setting(ACTIVE_PROFILE).unwrap().as_deref(),
            Some(first.to_string().as_str())
        );
    }

    #[test]
    fn erase_profile_clears_per_profile_settings() {
        let st = Store::open_in_memory().unwrap();
        let kid = st.create_profile("Kid", "#fff", None).unwrap().id;
        let subs_key = crate::keys::subs_choice(kid);
        let pin_key = crate::keys::pin_tries(kid);
        st.set_setting(&subs_key, "pt").unwrap();
        st.set_setting(&pin_key, r#"{"wrong":3,"until":9999}"#)
            .unwrap();
        st.erase_profile(kid).unwrap();
        assert_eq!(st.setting(&subs_key).unwrap(), None);
        assert_eq!(st.setting(&pin_key).unwrap(), None);
    }
}
