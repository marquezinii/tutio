//! Who may do what in a household: the main profile, the family lock, and the rules for
//! profiles' names. The shell asks these questions; it never answers them itself (ADR 0004).

use rusqlite::OptionalExtension;

use super::Store;
use crate::error::{Error, Result};
use crate::keys;

/// The longest profile name, in characters: the cloud schema's limit
/// (`char_length(name) between 1 and 48`). The screen stops typing at 24, which fits a profile
/// card; names that arrive by import may be longer, up to this.
pub const MAX_PROFILE_NAME: usize = 48;

/// The colour a profile gets when nobody chose one (the first of the interface's palette).
pub const PROFILE_COLOR: &str = "#8CA0C8";

/// Order of the profile list. Uses synced data only (not the local id, which differs between
/// devices), so "the first profile", which is the main one while the account names none, is
/// the same profile everywhere, ties included.
pub(crate) const PROFILE_ORDER: &str = "position, uid";

/// The tables holding one profile's own data: its library, progress, seen marks and lists.
pub(crate) const PER_PROFILE_TABLES: [&str; 5] =
    ["library", "progress", "watched", "lists", "list_items"];

/// A profile name as stored: trimmed, not empty, at most [`MAX_PROFILE_NAME`] characters.
pub fn profile_name(raw: &str) -> Result<String> {
    let name: String = raw.trim().chars().take(MAX_PROFILE_NAME).collect();
    let name = name.trim_end();
    if name.is_empty() {
        return Err(Error::Invalid("profile_name_empty".into()));
    }
    Ok(name.to_owned())
}

/// Whether two names belong to the same person: spaces around them and letter case (accented
/// letters too) don't count. Used wherever profiles meet by name: the first sign-in on a used
/// device, restoring a backup, importing from Nuvio.
pub fn same_profile_name(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

impl Store {
    /// This device's id for the profile with `uid`.
    pub(crate) fn id_of(&self, uid: &str) -> Result<Option<i64>> {
        Ok(self
            .conn
            .prepare_cached("SELECT id FROM profiles WHERE uid = ?1")?
            .query_row([uid], |r| r.get(0))
            .optional()?)
    }

    /// Whose place in a video is saved: the profile with `uid`, which opened it, whoever is in
    /// use by now; without one, `active`. `None`: that profile is no longer here (deleted, or
    /// gone with its account), so there is nobody to save it for.
    pub fn viewer(&self, uid: Option<&str>, active: i64) -> Result<Option<i64>> {
        match uid {
            Some(uid) => self.id_of(uid),
            None => Ok(Some(active)),
        }
    }

    /// A confirmation belongs to the profile that saw the preview, even across a sync.
    pub(super) fn check_viewer(&self, active: i64, uid: &str) -> Result<()> {
        if self.id_of(uid)? != Some(active) {
            return Err(Error::Invalid("viewer_changed".into()));
        }
        Ok(())
    }

    /// The uid of the first profile in [`PROFILE_ORDER`].
    pub(crate) fn first_profile_uid(&self) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row(
                &format!("SELECT uid FROM profiles ORDER BY {PROFILE_ORDER} LIMIT 1"),
                [],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// The main profile: the account's choice when this device has that profile, else the
    /// first one in [`PROFILE_ORDER`], the same one a new account records.
    pub fn main_profile_id(&self) -> Result<Option<i64>> {
        if let Some(uid) = self.setting(keys::MAIN_PROFILE)?
            && let Some(id) = self.id_of(&uid)?
        {
            return Ok(Some(id));
        }
        match self.first_profile_uid()? {
            Some(uid) => self.id_of(&uid),
            None => Ok(None),
        }
    }

    /// Whether `id` is the main profile. With no profile at all there is no main one to
    /// protect, and anyone counts as it.
    pub fn is_main_profile(&self, id: i64) -> Result<bool> {
        Ok(self.main_profile_id()?.is_none_or(|main| main == id))
    }

    /// The family lock: only the main profile changes the add-ons. It is the account's, set on
    /// its web page (R-ADD-4), so a device signed in to no account has none, whatever an older
    /// version left in its settings when the lock was still switched here.
    pub fn family_locked(&self) -> Result<bool> {
        let signed_in = self
            .setting(keys::SYNC_SESSION)?
            .is_some_and(|s| !s.is_empty());
        Ok(signed_in && self.setting(keys::FAMILY_LOCK)?.is_some_and(|v| v == "1"))
    }

    /// Whether `id` is a kids profile (R-PROF-10), as the account marks it. Never the main
    /// profile, which speaks for the household: a mark on it is not followed.
    pub fn is_kids(&self, id: i64) -> Result<bool> {
        let marked: bool = self
            .conn
            .query_row("SELECT kids FROM profiles WHERE id = ?1", [id], |r| {
                r.get::<_, i64>(0)
            })
            .optional()?
            .is_some_and(|k| k != 0);
        Ok(marked && !self.is_main_profile(id)?)
    }

    /// Whether `id` may connect Trakt or SIMKL and send them what it watches (R-TRK-6): never a
    /// kids profile, as it can't manage the account either. Asked on connecting, importing and
    /// every send, since a profile can be marked kids after it connected.
    pub fn may_connect_services(&self, id: i64) -> Result<bool> {
        Ok(!self.is_kids(id)?)
    }

    /// Whose PIN must be typed to go from `active` to `target` (R-PROF-9, R-PROF-10): the
    /// target's own when it has one; leaving a kids profile for one that isn't, the main
    /// profile's when the target has none (so a child can't walk into an open profile); else
    /// nobody's. With no PIN to ask, [`Self::leaves_kids`] still asks for a grown-up.
    pub fn pin_guard(&self, active: i64, target: i64) -> Result<Option<i64>> {
        if self.profile_pin(target)?.is_some() {
            return Ok(Some(target));
        }
        if self.leaves_kids(active, target)? {
            let main = self.main_profile_id()?;
            if let Some(main) = main
                && self.profile_pin(main)?.is_some()
            {
                return Ok(Some(main));
            }
        }
        Ok(None)
    }

    /// Whether going from `active` to `target` takes a child out of its profile (R-PROF-10).
    pub fn leaves_kids(&self, active: i64, target: i64) -> Result<bool> {
        Ok(active != target && self.is_kids(active)? && !self.is_kids(target)?)
    }

    /// Whether `active` may save setting `key` as `value`. A kids profile may not change what
    /// decides its titles (R-PROF-10): the device's language (whose country rates them; the very
    /// first one, before any is saved, is still written; its own is
    /// [`Self::choose_language`]'s) nor "Titles and posters in your
    /// language", without which nothing is rated. Nor switch on Discord's "Watching": a kids
    /// profile connects nothing (the integrations design, 2026-12-20). Its other preferences
    /// stay its own.
    pub fn may_set_setting(&self, active: i64, key: &str, value: &str) -> Result<bool> {
        if !self.is_kids(active)? {
            return Ok(true);
        }
        let saved = self.setting(key)?;
        Ok(match key {
            keys::LANGUAGE => saved.is_none() || saved.as_deref() == Some(value),
            keys::UI => {
                crate::kids::tmdb_switch_on(saved.as_deref())
                    == crate::kids::tmdb_switch_on(Some(value))
            }
            keys::DISCORD_PRESENCE => !crate::presence::switched_on(Some(value)),
            _ => true,
        })
    }

    /// Why the interface may not save setting `key` as `value` while `active` is in use, as the
    /// code it shows; `None` when it may. `not_allowed`: the device's secrets (the session, the
    /// sync server, the active profile), a profile's preferences and the viewing log have their
    /// own commands with their own rules.
    /// `account_page`: the family lock is set on the account's page only (R-ADD-4).
    /// `main_only`: account-wide choices (synced to the whole family) are the main profile's.
    /// `kids_profile`: what a kids profile may not change ([`Self::may_set_setting`]).
    pub fn page_setting_refusal(
        &self,
        active: i64,
        key: &str,
        value: &str,
    ) -> Result<Option<&'static str>> {
        if keys::is_device_secret(key)
            || key.starts_with(keys::PROFILE_PREFS_PREFIX)
            || keys::is_viewing(key)
        {
            return Ok(Some("not_allowed"));
        }
        if keys::set_on_account_page(key) {
            return Ok(Some("account_page"));
        }
        if keys::is_account(key) && !self.is_main_profile(active)? {
            return Ok(Some("main_only"));
        }
        if !self.may_set_setting(active, key, value)? {
            return Ok(Some("kids_profile"));
        }
        Ok(None)
    }

    /// Whether `active` may change what this device holds beyond its own viewing: create
    /// profiles, import, restore a backup, sign out or point sync elsewhere. Not a kids
    /// profile (R-PROF-10): each of those would leave it a way out of its limits.
    pub fn may_manage_device(&self, active: i64) -> Result<bool> {
        Ok(!self.is_kids(active)?)
    }

    /// Refuses with the code the interface translates when [`Self::may_manage_device`] says no,
    /// and with the store's error when it can't be asked: never let through unasked.
    pub fn check_manage_device(&self, active: i64) -> Result<()> {
        if !self.may_manage_device(active)? {
            return Err(Error::Invalid("kids_profile".into()));
        }
        Ok(())
    }

    /// Whether `active` may install, remove, switch or reorder add-ons (R-ADD-4). Never a
    /// kids profile (R-PROF-10).
    pub fn may_change_addons(&self, active: i64) -> Result<bool> {
        Ok(!self.is_kids(active)? && (!self.family_locked()? || self.is_main_profile(active)?))
    }

    /// As [`Self::check_manage_device`], for [`Self::may_change_addons`].
    pub fn check_family_lock(&self, active: i64) -> Result<()> {
        if !self.may_change_addons(active)? {
            return Err(Error::Invalid("addons_locked".into()));
        }
        Ok(())
    }

    /// Whether `active` may rename or restyle `target`: the main profile is edited only by
    /// itself; anyone edits the others (R-PROF-6); a kids profile edits none (R-PROF-10).
    pub fn may_edit_profile(&self, active: i64, target: i64) -> Result<bool> {
        Ok(!self.is_kids(active)?
            && (self.is_main_profile(active)? || !self.is_main_profile(target)?))
    }

    /// Whether `active` may delete `target`: never the main profile; with the family lock on,
    /// only the main profile deletes someone else's (R-PROF-3, R-PROF-6); a kids profile
    /// deletes none, not even its own (R-PROF-10). The errors are the codes the interface
    /// translates.
    pub fn check_profile_delete(&self, active: i64, target: i64) -> Result<()> {
        if self.is_kids(active)? {
            return Err(Error::Invalid("kids_profile".into()));
        }
        if self.main_profile_id()? == Some(target) {
            return Err(Error::Invalid("main_profile".into()));
        }
        if self.family_locked()? && active != target && !self.is_main_profile(active)? {
            return Err(Error::Invalid("main_only".into()));
        }
        Ok(())
    }

    /// Whether `active` may change what belongs to the whole household's account: its
    /// settings (the main profile, the family lock) and deleting the account (R-PROF-6).
    pub fn may_manage_account(&self, active: i64) -> Result<bool> {
        self.is_main_profile(active)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::tests::P;
    use serde_json::Map;

    #[test]
    fn names_are_trimmed_required_and_cut_to_the_cloud_limit() {
        assert_eq!(profile_name("  Ana ").unwrap(), "Ana");
        assert!(profile_name("   ").is_err());
        let long = "é".repeat(60);
        assert_eq!(
            profile_name(&long).unwrap().chars().count(),
            MAX_PROFILE_NAME
        );
        // A cut that lands on a space leaves no space at the end.
        let spaced = format!("{} b", "a".repeat(MAX_PROFILE_NAME - 1));
        assert_eq!(
            profile_name(&spaced).unwrap(),
            "a".repeat(MAX_PROFILE_NAME - 1)
        );
    }

    #[test]
    fn same_name_ignores_spaces_and_case_accents_included() {
        assert!(same_profile_name(" Ana", "ana "));
        assert!(same_profile_name("Élia", "élia"));
        assert!(!same_profile_name("Ana", "Anna"));
    }

    #[test]
    fn the_main_profile_is_the_accounts_choice_else_the_first() {
        let s = Store::open_in_memory().unwrap();
        let leo = s.create_profile("Leo", PROFILE_COLOR, None).unwrap().id;
        assert_eq!(s.main_profile_id().unwrap(), Some(P));
        let uid = s
            .profiles()
            .unwrap()
            .into_iter()
            .find(|p| p.id == leo)
            .unwrap()
            .uid;
        s.set_setting(keys::MAIN_PROFILE, &uid).unwrap();
        assert_eq!(s.main_profile_id().unwrap(), Some(leo));
        // A choice naming a profile this device doesn't have falls back to the first.
        s.set_setting(keys::MAIN_PROFILE, "gone").unwrap();
        assert_eq!(s.main_profile_id().unwrap(), Some(P));
    }

    /// The player saves for whoever opened the video, even after someone else took the screen;
    /// for a profile that is gone, for nobody.
    #[test]
    fn a_video_belongs_to_the_profile_that_opened_it() {
        let s = Store::open_in_memory().unwrap();
        let ana = s.create_profile("Ana", PROFILE_COLOR, None).unwrap();
        assert_eq!(s.viewer(Some(&ana.uid), P).unwrap(), Some(ana.id));
        assert_eq!(s.viewer(None, P).unwrap(), Some(P));
        s.delete_profile(ana.id).unwrap();
        assert_eq!(s.viewer(Some(&ana.uid), P).unwrap(), None);
    }

    /// A database that can't be read refuses with its own error, and never lets anyone through.
    #[test]
    fn what_cannot_be_asked_is_refused() {
        let s = Store::open_in_memory().unwrap();
        let kid = s.create_profile("Kid", PROFILE_COLOR, None).unwrap().id;
        assert!(s.check_manage_device(kid).is_ok() && s.check_family_lock(kid).is_ok());
        s.set_account_kids(kid, true).unwrap();
        let refusal = |r: Result<()>| r.unwrap_err().to_string();
        assert_eq!(refusal(s.check_manage_device(kid)), "kids_profile");
        assert_eq!(refusal(s.check_family_lock(kid)), "addons_locked");

        s.conn
            .execute_batch("ALTER TABLE profiles RENAME COLUMN kids TO lost")
            .unwrap();
        for active in [P, kid] {
            assert!(refusal(s.check_manage_device(active)).starts_with("storage_failed: "));
            assert!(refusal(s.check_family_lock(active)).starts_with("storage_failed: "));
        }
        s.conn
            .execute_batch(
                "ALTER TABLE profiles RENAME COLUMN lost TO kids;
                            ALTER TABLE profiles RENAME COLUMN uid TO lost;",
            )
            .unwrap();
        s.set_account_kids(kid, false).unwrap();
        assert!(
            s.page_setting_refusal(kid, keys::MAIN_PROFILE, "x")
                .is_err()
        );
    }

    #[test]
    fn the_family_lock_leaves_add_ons_and_the_main_profile_to_the_main_profile() {
        let s = Store::open_in_memory().unwrap();
        let kid = s.create_profile("Kid", PROFILE_COLOR, None).unwrap().id;
        let other = s.create_profile("Other", PROFILE_COLOR, None).unwrap().id;
        assert!(s.may_change_addons(kid).unwrap(), "unlocked: anyone");
        s.set_setting(keys::FAMILY_LOCK, "1").unwrap();
        assert!(
            s.may_change_addons(kid).unwrap(),
            "no account, no lock (an older version's switch)"
        );
        s.set_setting(keys::SYNC_SESSION, "{}").unwrap();
        assert!(!s.may_change_addons(kid).unwrap());
        assert!(s.may_change_addons(P).unwrap());

        assert!(s.may_edit_profile(kid, kid).unwrap());
        assert!(
            !s.may_edit_profile(kid, P).unwrap(),
            "the main profile edits itself"
        );
        assert!(s.may_edit_profile(P, kid).unwrap());

        assert!(
            s.check_profile_delete(P, P).is_err(),
            "the main profile stays"
        );
        assert!(s.check_profile_delete(kid, kid).is_ok(), "anyone leaves");
        assert!(
            s.check_profile_delete(kid, other).is_err(),
            "locked: not someone else"
        );
        assert!(s.check_profile_delete(P, other).is_ok());
        s.set_setting(keys::FAMILY_LOCK, "0").unwrap();
        assert!(s.check_profile_delete(kid, other).is_ok());

        assert!(s.may_manage_account(P).unwrap());
        assert!(!s.may_manage_account(kid).unwrap());
    }

    /// A kids profile (marked on the account's page) keeps to watching: no add-ons, no other
    /// profiles, nothing that would undo its limits. The mark is never followed on the main
    /// profile, which must always be able to manage the household.
    #[test]
    fn a_kids_profile_keeps_to_watching() {
        let s = Store::open_in_memory().unwrap();
        let kid = s.create_profile("Kid", PROFILE_COLOR, None).unwrap().id;
        let other = s.create_profile("Other", PROFILE_COLOR, None).unwrap().id;
        assert!(s.may_manage_device(kid).unwrap());
        s.set_account_kids(kid, true).unwrap();
        assert!(s.is_kids(kid).unwrap());
        assert!(!s.may_manage_device(kid).unwrap());
        assert!(
            !s.may_change_addons(kid).unwrap(),
            "unlocked, still not a kid"
        );
        assert!(!s.may_edit_profile(kid, kid).unwrap());
        assert!(!s.may_edit_profile(kid, other).unwrap());
        assert!(s.check_profile_delete(kid, kid).is_err());
        assert!(s.check_profile_delete(kid, other).is_err());
        assert!(!s.may_manage_account(kid).unwrap());
        // Others still manage the kid's profile.
        assert!(s.may_edit_profile(P, kid).unwrap());
        assert!(s.check_profile_delete(other, kid).is_ok());

        s.set_account_kids(P, true).unwrap();
        assert!(
            !s.is_kids(P).unwrap(),
            "the main profile is never a kids profile"
        );
        assert!(s.may_change_addons(P).unwrap() && s.may_manage_account(P).unwrap());
        let listed = s.profiles().unwrap();
        assert!(!listed.iter().find(|p| p.id == P).unwrap().kids);
        assert!(listed.iter().find(|p| p.id == kid).unwrap().kids);
    }

    /// The device's language follows the system's by itself (R-SET-1), and a backup brings one:
    /// whatever writes it, a kids profile that chose none goes on rated as before.
    #[test]
    fn a_new_device_language_leaves_a_kids_profile_rated_as_before() {
        let s = Store::open_in_memory().unwrap();
        let rated = |id: i64| s.rating_language(id).unwrap();
        s.set_setting(keys::LANGUAGE, "pt-BR").unwrap();
        let kid = s.create_profile("Kid", PROFILE_COLOR, None).unwrap().id;
        s.set_account_kids(kid, true).unwrap();
        // Saving the same one again settles nothing.
        s.set_setting(keys::LANGUAGE, "pt-BR").unwrap();
        assert_eq!(s.profile_prefs(kid).unwrap().len(), 0);
        s.set_setting(keys::LANGUAGE, "en").unwrap();
        s.set_setting(keys::LANGUAGE, "fr").unwrap();
        // Its screen follows the device; the country that rates its titles doesn't.
        assert_eq!(s.language(kid).unwrap().as_deref(), Some("fr"));
        assert_eq!(rated(kid).as_deref(), Some("pt-BR"));
        // What the account's page chose for it rates it instead; an account row without one
        // takes that away and leaves the device's from before.
        s.save_profile_prefs(kid, Map::from_iter([("lang".into(), "de".into())]))
            .unwrap();
        assert_eq!(rated(kid).as_deref(), Some("de"));
        s.save_profile_prefs(
            kid,
            Map::from_iter([("lang".into(), serde_json::Value::Null)]),
        )
        .unwrap();
        assert_eq!(rated(kid).as_deref(), Some("pt-BR"));
        // It is the profile's alone: one marked afterwards is rated by the language of then.
        let later = s.create_profile("Teen", PROFILE_COLOR, None).unwrap().id;
        s.set_account_kids(later, true).unwrap();
        assert_eq!(rated(later).as_deref(), Some("fr"));
        // The interface can neither read nor move it, and it leaves with the account.
        let uid = s
            .profiles()
            .unwrap()
            .into_iter()
            .find(|p| p.id == kid)
            .unwrap()
            .uid;
        let key = keys::language_rating(&uid);
        assert_eq!(s.setting(&key).unwrap().as_deref(), Some("pt-BR"));
        assert_eq!(
            s.page_setting_refusal(P, &key, "en").unwrap(),
            Some("not_allowed")
        );
        s.forget_account("Me", &[]).unwrap();
        assert_eq!(s.setting(&key).unwrap(), None);
    }

    /// A kids profile can't change the language or the TMDB switch, which decide its titles.
    #[test]
    fn a_kids_profile_keeps_the_language_and_the_tmdb_switch() {
        let s = Store::open_in_memory().unwrap();
        let kid = s.create_profile("Kid", PROFILE_COLOR, None).unwrap().id;
        s.set_account_kids(kid, true).unwrap();
        // Before any language is saved, the first one is written.
        assert!(s.may_set_setting(kid, keys::LANGUAGE, "pt-BR").unwrap());
        s.set_setting(keys::LANGUAGE, "pt-BR").unwrap();
        assert!(!s.may_set_setting(kid, keys::LANGUAGE, "en").unwrap());
        assert!(s.may_set_setting(kid, keys::LANGUAGE, "pt-BR").unwrap());
        assert!(s.may_set_setting(P, keys::LANGUAGE, "en").unwrap());
        // The look is its own; the TMDB switch isn't, either way.
        assert!(
            s.may_set_setting(kid, keys::UI, r#"{"posterSize":"large"}"#)
                .unwrap()
        );
        assert!(
            !s.may_set_setting(kid, keys::UI, r#"{"localizedArt":false}"#)
                .unwrap()
        );
        s.set_setting(keys::UI, r#"{"localizedArt":false}"#)
            .unwrap();
        assert!(
            !s.may_set_setting(kid, keys::UI, r#"{"localizedArt":true}"#)
                .unwrap()
        );
        assert!(
            s.may_set_setting(
                kid,
                keys::UI,
                r#"{"localizedArt":false,"posterSize":"small"}"#
            )
            .unwrap()
        );
        assert!(s.may_set_setting(kid, "player", "{}").unwrap());
        // Discord's "Watching": off is fine, on is not.
        assert!(!s.may_set_setting(kid, keys::DISCORD_PRESENCE, "1").unwrap());
        assert!(s.may_set_setting(kid, keys::DISCORD_PRESENCE, "0").unwrap());
        assert!(s.may_set_setting(P, keys::DISCORD_PRESENCE, "1").unwrap());
    }

    /// Leaving a kids profile takes the main profile's PIN when the profile chosen has none of
    /// its own; another kids profile is free to choose.
    #[test]
    fn leaving_a_kids_profile_takes_a_pin() {
        let s = Store::open_in_memory().unwrap();
        let kid = s.create_profile("Kid", PROFILE_COLOR, None).unwrap().id;
        let kid2 = s.create_profile("Kid 2", PROFILE_COLOR, None).unwrap().id;
        let open = s.create_profile("Open", PROFILE_COLOR, None).unwrap().id;
        let locked = s.create_profile("Locked", PROFILE_COLOR, None).unwrap().id;
        let hash = crate::store::hash_pin("1234", &[7; 16], 1000);
        s.set_account_pin(locked, Some(&hash)).unwrap();
        s.set_account_kids(kid, true).unwrap();
        s.set_account_kids(kid2, true).unwrap();
        // No PIN on the main profile: none to ask on the way out, which still takes a grown-up.
        assert_eq!(s.pin_guard(kid, open).unwrap(), None);
        assert_eq!(s.pin_guard(kid, locked).unwrap(), Some(locked));
        s.set_account_pin(P, Some(&hash)).unwrap();
        assert_eq!(s.pin_guard(kid, open).unwrap(), Some(P));
        assert_eq!(s.pin_guard(kid, P).unwrap(), Some(P));
        assert_eq!(s.pin_guard(kid, locked).unwrap(), Some(locked));
        assert_eq!(s.pin_guard(kid, kid2).unwrap(), None);
        assert_eq!(s.pin_guard(kid, kid).unwrap(), None);
        // Anyone else: only the target's own PIN.
        assert_eq!(s.pin_guard(open, kid).unwrap(), None);
        assert_eq!(s.pin_guard(P, open).unwrap(), None);
        assert!(s.leaves_kids(kid, open).unwrap());
        for (from, to) in [(kid, kid), (kid, kid2), (open, kid), (P, open)] {
            assert!(!s.leaves_kids(from, to).unwrap());
        }
    }

    /// The store itself refuses to delete the main profile, whoever calls it.
    #[test]
    fn the_store_never_deletes_the_main_profile() {
        let s = Store::open_in_memory().unwrap();
        let kid = s.create_profile("Kid", PROFILE_COLOR, None).unwrap().id;
        assert!(s.delete_profile(P).is_err());
        s.delete_profile(kid).unwrap();
    }

    /// Ties in the list break the same way as the main profile does, so the first profile on
    /// screen is the main one.
    #[test]
    fn the_list_and_the_main_profile_break_ties_alike() {
        let s = Store::open_in_memory().unwrap();
        for n in ["B", "C", "D"] {
            s.create_profile(n, PROFILE_COLOR, None).unwrap();
        }
        for p in s.profiles().unwrap() {
            s.restore_profile_look(
                p.id,
                &crate::store::ProfileData {
                    position: Some(0),
                    ..Default::default()
                },
            )
            .unwrap();
        }
        assert_eq!(
            s.profiles().unwrap()[0].id,
            s.main_profile_id().unwrap().unwrap()
        );
    }

    /// What the interface may save, and the code it shows when it may not.
    #[test]
    fn the_page_saves_only_what_its_profile_may() {
        let s = Store::open_in_memory().unwrap();
        // The device's secrets have their own commands, for everyone.
        for key in [
            "sync.session",
            "sync.url",
            "sync.key",
            "active_profile",
            "account.prefs.u",
        ] {
            assert_eq!(
                s.page_setting_refusal(P, key, "x").unwrap(),
                Some("not_allowed"),
                "{key}"
            );
        }
        assert_eq!(s.page_setting_refusal(P, "player", "{}").unwrap(), None);
        assert_eq!(
            s.page_setting_refusal(P, keys::FAMILY_LOCK, "1").unwrap(),
            Some("account_page")
        );
        // With no main profile recorded the first one is it; another profile may not change
        // what the whole family shares.
        let bia = s.create_profile("Bia", PROFILE_COLOR, None).unwrap().id;
        assert_eq!(s.page_setting_refusal(P, "account.x", "1").unwrap(), None);
        assert_eq!(
            s.page_setting_refusal(bia, "account.x", "1").unwrap(),
            Some("main_only")
        );
        assert_eq!(s.page_setting_refusal(bia, "player", "{}").unwrap(), None);
        s.set_setting(keys::LANGUAGE, "pt-BR").unwrap();
        s.set_account_kids(bia, true).unwrap();
        assert_eq!(
            s.page_setting_refusal(bia, keys::LANGUAGE, "en").unwrap(),
            Some("kids_profile")
        );
    }
}
