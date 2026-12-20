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

/// The tables holding one profile's own data: its library, progress and seen marks.
pub(crate) const PER_PROFILE_TABLES: [&str; 3] = ["library", "progress", "watched"];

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

    /// The family lock: only the main profile changes the add-ons.
    pub fn family_locked(&self) -> Result<bool> {
        Ok(self.setting(keys::FAMILY_LOCK)?.is_some_and(|v| v == "1"))
    }

    /// Whether `active` may install, remove, switch or reorder add-ons (R-ADD-4).
    pub fn may_change_addons(&self, active: i64) -> Result<bool> {
        Ok(!self.family_locked()? || self.is_main_profile(active)?)
    }

    /// Whether `active` may rename or restyle `target`: the main profile is edited only by
    /// itself; anyone edits the others (R-PROF-6).
    pub fn may_edit_profile(&self, active: i64, target: i64) -> Result<bool> {
        Ok(self.is_main_profile(active)? || !self.is_main_profile(target)?)
    }

    /// Whether `active` may delete `target`: never the main profile; with the family lock on,
    /// only the main profile deletes someone else's (R-PROF-3, R-PROF-6). The errors are the
    /// codes the interface translates.
    pub fn check_profile_delete(&self, active: i64, target: i64) -> Result<()> {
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

    #[test]
    fn the_family_lock_leaves_add_ons_and_the_main_profile_to_the_main_profile() {
        let s = Store::open_in_memory().unwrap();
        let kid = s.create_profile("Kid", PROFILE_COLOR, None).unwrap().id;
        let other = s.create_profile("Other", PROFILE_COLOR, None).unwrap().id;
        assert!(s.may_change_addons(kid).unwrap(), "unlocked: anyone");
        s.set_setting(keys::FAMILY_LOCK, "1").unwrap();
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
}
