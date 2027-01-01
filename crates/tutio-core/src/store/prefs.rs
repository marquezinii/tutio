//! A person's preferences (R-SET-6): what follows a profile to every device of its account
//! ([`keys::profile_prefs`]) and what stays on this one ([`keys::PLAYER`], [`keys::LANGUAGE`]).
//!
//! The interface and the players see one object, laid out as the player's preferences always
//! were; where each field lives is decided here alone.

use rusqlite::{OptionalExtension, params};
use serde_json::{Map, Value};

use super::{Profile, Store};
use crate::error::{Error, Result};
use crate::keys;

/// The player's preferences that belong to the person, as on Netflix: what they listen to and
/// read, how subtitles look, whether openings skip and the next episode starts by themselves. The
/// rest (volume, sound, the decoder, which sources to take) depends on the device and stays on it.
/// The account's web page edits the same fields (`scripts/account-page.test.mjs` keeps the lists
/// equal).
pub const PROFILE_FIELDS: [&str; 10] = [
    "audioLangs",
    "subLangs",
    "subsOff",
    "subScale",
    "subColor",
    "subStyle",
    "subPos",
    "subBold",
    "autoNext",
    "autoSkip",
];

/// The person's language, next to [`PROFILE_FIELDS`] in what the account keeps.
const LANG: &str = "lang";

/// The longest language code taken ("zh-Hant-TW" and the like).
const MAX_LANG: usize = 16;

/// Where a preference of the player's lives.
fn is_the_persons(field: &str) -> bool {
    PROFILE_FIELDS.contains(&field)
}

/// Lays `changes` over `saved`: `null` takes a field out (back to its default). Whether
/// anything changed.
fn lay_over(saved: &mut Map<String, Value>, changes: Map<String, Value>) -> bool {
    let mut changed = false;
    for (field, value) in changes {
        changed |= if value.is_null() {
            saved.remove(&field).is_some()
        } else {
            saved.insert(field, value.clone()).as_ref() != Some(&value)
        };
    }
    changed
}

/// Whether the graphics card may decode (Decoder AutoTune); on unless it says otherwise.
const HWDEC: &str = "hwdec";

/// Takes the person's fields out of a saved `player` object: what an older version kept on the
/// device, and what a backup of that version carries.
pub(crate) fn split_old_player(json: &str) -> Option<(Map<String, Value>, String)> {
    let all: Map<String, Value> = serde_json::from_str(json).ok()?;
    let (own, device): (Map<_, _>, Map<_, _>) =
        all.into_iter().partition(|(f, _)| is_the_persons(f));
    Some((own, Value::Object(device).to_string()))
}

/// The date of what nobody chose just now: a new profile's language, and what the device used
/// before each person had their own (migration v22). Anything the account holds is newer, and
/// between two of these the account's copy stays (`Store::apply_settings`).
pub(crate) const CARRIED_OVER: i64 = 1;

impl Store {
    /// A setting that holds an object. One that can't be read counts as empty (logged): the next
    /// change replaces it.
    fn object_setting(&self, key: &str) -> Result<Map<String, Value>> {
        let Some(json) = self.setting(key)? else {
            return Ok(Map::new());
        };
        Ok(serde_json::from_str(&json).unwrap_or_else(|e| {
            tracing::warn!(error = %e, "saved preferences unreadable, using defaults");
            Map::new()
        }))
    }

    pub(super) fn uid_of(&self, profile: i64) -> Result<Option<String>> {
        Ok(self
            .conn
            .prepare_cached("SELECT uid FROM profiles WHERE id = ?1")?
            .query_row([profile], |r| r.get(0))
            .optional()?)
    }

    /// What `profile` chose, as the account keeps it: only what was chosen, `lang` included.
    pub fn profile_prefs(&self, profile: i64) -> Result<Map<String, Value>> {
        match self.uid_of(profile)? {
            Some(uid) => self.object_setting(&keys::profile_prefs(&uid)),
            None => Ok(Map::new()),
        }
    }

    /// Changes some of what `profile` chose. Saved (and sent to the account) only when something
    /// did change; fields this version doesn't know stay as they are.
    pub(crate) fn save_profile_prefs(
        &self,
        profile: i64,
        changes: Map<String, Value>,
    ) -> Result<()> {
        let Some(uid) = self.uid_of(profile)? else {
            return Ok(());
        };
        let key = keys::profile_prefs(&uid);
        let mut saved = self.object_setting(&key)?;
        if lay_over(&mut saved, changes) {
            self.set_setting(&key, &Value::Object(saved).to_string())?;
        }
        Ok(())
    }

    /// The player's preferences in force for `profile`: this device's and the person's in one
    /// object. A field of the person's is read from the person alone, whatever the device's
    /// object still says.
    pub fn player_prefs(&self, profile: i64) -> Result<Map<String, Value>> {
        let mut all = self.object_setting(keys::PLAYER)?;
        all.retain(|field, _| !is_the_persons(field));
        let own = self.profile_prefs(profile)?;
        all.extend(own.into_iter().filter(|(f, _)| is_the_persons(f)));
        Ok(all)
    }

    /// Saves `changes` (some of the player's preferences; `null` for one back to its default),
    /// each where it lives.
    pub fn save_player_prefs(&self, profile: i64, changes: Map<String, Value>) -> Result<()> {
        let (own, device): (Map<_, _>, Map<_, _>) =
            changes.into_iter().partition(|(f, _)| is_the_persons(f));
        self.atomically(|| {
            self.save_profile_prefs(profile, own)?;
            let mut saved = self.object_setting(keys::PLAYER)?;
            let card_was_off = saved.get(HWDEC) == Some(&Value::Bool(false));
            if lay_over(&mut saved, device) {
                if card_was_off && saved.get(HWDEC) != Some(&Value::Bool(false)) {
                    self.forget_formats()?;
                }
                self.set_setting(keys::PLAYER, &Value::Object(saved).to_string())?;
            }
            Ok(())
        })
    }

    /// The language `profile` uses Tutio in: its own choice, which follows it to every device,
    /// else this device's (what it first opened in). `None` before the first launch settled one.
    pub fn language(&self, profile: i64) -> Result<Option<String>> {
        let own = self.profile_prefs(profile)?;
        match own.get(LANG).and_then(Value::as_str) {
            Some(lang) if !lang.is_empty() => Ok(Some(lang.to_owned())),
            _ => self.setting(keys::LANGUAGE),
        }
    }

    /// The language whose country rates a kids `profile`'s titles (R-PROF-10): its own, else
    /// the device's from before it changed under it ([`keys::language_rating`]).
    pub fn rating_language(&self, profile: i64) -> Result<Option<String>> {
        if !self.profile_prefs(profile)?.contains_key(LANG)
            && let Some(uid) = self.uid_of(profile)?
            && let Some(kept) = self.setting(&keys::language_rating(&uid))?
        {
            return Ok(Some(kept));
        }
        self.language(profile)
    }

    /// Before the device's language becomes `new`: each kids profile keeps the one it was, if
    /// it kept none yet, to go on rating its titles ([`Self::rating_language`]).
    pub(super) fn keep_rating_language(&self, new: &str) -> Result<()> {
        let Some(was) = self.setting(keys::LANGUAGE)?.filter(|was| was != new) else {
            return Ok(());
        };
        for p in self.profiles()? {
            let key = keys::language_rating(&p.uid);
            if !self.is_kids(p.id)? {
                self.conn
                    .execute("DELETE FROM settings WHERE key = ?1", [&key])?;
            } else if self.setting(&key)?.is_none() {
                self.set_setting(&key, &was)?;
            }
        }
        Ok(())
    }

    /// `profile` chooses its language. Not a kids profile (R-PROF-10): the language decides whose
    /// country rates its titles, so the account's page does it for them.
    pub fn choose_language(&self, profile: i64, lang: &str) -> Result<()> {
        if lang.is_empty() || lang.len() > MAX_LANG {
            return Err(Error::Invalid("invalid_language".into()));
        }
        if self.is_kids(profile)? {
            if self.language(profile)?.as_deref() == Some(lang) {
                return Ok(());
            }
            return Err(Error::Invalid("kids_profile".into()));
        }
        self.save_profile_prefs(profile, Map::from_iter([(LANG.into(), lang.into())]))
    }

    /// `active` adds a profile (R-PROF-1): it starts in the language whoever made it chose, and
    /// changes it from there without touching anyone else's. A maker who chose none has nothing
    /// to copy: both follow the device (R-SET-1). Dated as [`CARRIED_OVER`]: signing in may show
    /// that this person already chose theirs on another device.
    pub fn add_profile(
        &self,
        active: i64,
        name: &str,
        color: &str,
        avatar: Option<&str>,
    ) -> Result<Profile> {
        self.atomically(|| {
            let made = self.create_profile(name, color, avatar)?;
            if let Some(lang) = self.profile_prefs(active)?.remove(LANG) {
                let lang = Map::from_iter([(LANG.into(), lang)]);
                self.save_profile_prefs(made.id, lang)?;
                self.conn.execute(
                    "UPDATE settings SET updated_at = ?1 WHERE key = ?2",
                    params![CARRIED_OVER, keys::profile_prefs(&made.uid)],
                )?;
            }
            Ok(made)
        })
    }

    /// The profile with `uid` goes back to an account that had deleted it, and what its person
    /// chose with it: the server erased that along with the profile.
    pub(crate) fn send_prefs_again(&self, uid: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE settings SET dirty = 1 WHERE key = ?1",
            [keys::profile_prefs(uid)],
        )?;
        Ok(())
    }

    /// The profile `from` goes on as `to`, which keeps its own preferences when it has any.
    pub(crate) fn hand_over_prefs(&self, from: i64, to: i64) -> Result<()> {
        if let (Some(from), Some(to)) = (self.uid_of(from)?, self.uid_of(to)?) {
            self.conn.execute(
                "UPDATE OR IGNORE settings SET key = ?1, dirty = 1 WHERE key = ?2",
                [keys::profile_prefs(&to), keys::profile_prefs(&from)],
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::PROFILE_COLOR;
    use crate::store::tests::P;
    use serde_json::json;

    fn map(v: Value) -> Map<String, Value> {
        v.as_object().unwrap().clone()
    }

    fn saved(s: &Store, profile: i64) -> Value {
        Value::Object(s.profile_prefs(profile).unwrap())
    }

    /// Whatever is waiting to go to the account under a profile's preferences.
    fn waiting(s: &Store) -> Vec<String> {
        s.outbox()
            .unwrap()
            .settings
            .into_iter()
            .filter(|r| r.key.starts_with(keys::PROFILE_PREFS_PREFIX))
            .map(|r| r.value)
            .collect()
    }

    #[test]
    fn each_preference_is_kept_where_it_lives() {
        let s = Store::open_in_memory().unwrap();
        let ana = s.create_profile("Ana", PROFILE_COLOR, None).unwrap().id;
        s.save_player_prefs(
            P,
            map(json!({"volume": 60, "subScale": 1.5, "audioLangs": "pt"})),
        )
        .unwrap();
        // The person's goes with them; the device's is everyone's here.
        assert_eq!(saved(&s, P), json!({"subScale": 1.5, "audioLangs": "pt"}));
        assert_eq!(
            s.setting(keys::PLAYER).unwrap().as_deref(),
            Some(r#"{"volume":60}"#)
        );
        assert_eq!(
            Value::Object(s.player_prefs(P).unwrap()),
            json!({"volume": 60, "subScale": 1.5, "audioLangs": "pt"})
        );
        assert_eq!(
            Value::Object(s.player_prefs(ana).unwrap()),
            json!({"volume": 60})
        );
        // Back to the default: out of what is saved.
        s.save_player_prefs(P, map(json!({"audioLangs": null, "volume": null})))
            .unwrap();
        assert_eq!(saved(&s, P), json!({"subScale": 1.5}));
        assert_eq!(s.setting(keys::PLAYER).unwrap().as_deref(), Some("{}"));
    }

    /// Turning the volume knob sends nothing to the account, and neither does saving a
    /// preference as it already is.
    #[test]
    fn only_a_persons_change_goes_to_the_account() {
        let s = Store::open_in_memory().unwrap();
        s.save_player_prefs(P, map(json!({"volume": 60}))).unwrap();
        s.save_player_prefs(P, map(json!({"subsOff": null})))
            .unwrap();
        assert!(waiting(&s).is_empty());
        s.save_player_prefs(P, map(json!({"subsOff": true})))
            .unwrap();
        assert_eq!(waiting(&s), [r#"{"subsOff":true}"#]);
        s.mark_pushed(&s.outbox().unwrap()).unwrap();
        s.save_player_prefs(P, map(json!({"subsOff": true, "volume": 61})))
            .unwrap();
        assert!(waiting(&s).is_empty());
    }

    /// What an older version left in the device's object doesn't come back over the person's.
    #[test]
    fn the_devices_object_never_answers_for_the_person() {
        let s = Store::open_in_memory().unwrap();
        s.set_setting(keys::PLAYER, r#"{"subScale":2,"volume":30}"#)
            .unwrap();
        assert_eq!(
            Value::Object(s.player_prefs(P).unwrap()),
            json!({"volume": 30})
        );
        // Nor does a device's field in the person's.
        s.save_profile_prefs(P, map(json!({"volume": 99, "lang": "fr"})))
            .unwrap();
        assert_eq!(
            Value::Object(s.player_prefs(P).unwrap()),
            json!({"volume": 30})
        );
    }

    /// A newer version's fields survive a change made here; what can't be read is replaced.
    #[test]
    fn unknown_fields_stay_and_broken_ones_are_replaced() {
        let s = Store::open_in_memory().unwrap();
        let key = keys::profile_prefs(&s.uid_for_test(P));
        s.set_setting(&key, r#"{"previews":false}"#).unwrap();
        s.save_player_prefs(P, map(json!({"autoNext": false})))
            .unwrap();
        assert_eq!(saved(&s, P), json!({"previews": false, "autoNext": false}));
        for broken in ["{", "[]", "3"] {
            s.set_setting(&key, broken).unwrap();
            assert_eq!(saved(&s, P), json!({}), "{broken}");
        }
        s.save_player_prefs(P, map(json!({"autoNext": false})))
            .unwrap();
        assert_eq!(saved(&s, P), json!({"autoNext": false}));
    }

    #[test]
    fn a_language_is_the_persons_else_the_devices() {
        let s = Store::open_in_memory().unwrap();
        let ana = s.create_profile("Ana", PROFILE_COLOR, None).unwrap().id;
        assert_eq!(s.language(P).unwrap(), None);
        s.set_setting(keys::LANGUAGE, "en").unwrap();
        s.choose_language(P, "pt-BR").unwrap();
        assert_eq!(s.language(P).unwrap().as_deref(), Some("pt-BR"));
        assert_eq!(s.language(ana).unwrap().as_deref(), Some("en"));
        assert!(s.choose_language(P, "").is_err());
        assert!(s.choose_language(P, &"x".repeat(17)).is_err());
        // It is no preference of the player's.
        assert!(s.player_prefs(P).unwrap().is_empty());
    }

    /// The language decides whose country rates a kids profile's titles: not its to change, on
    /// this device or through the account.
    #[test]
    fn a_kids_profile_keeps_its_language() {
        let s = Store::open_in_memory().unwrap();
        s.set_setting(keys::LANGUAGE, "pt-BR").unwrap();
        let kid = s.create_profile("Kid", PROFILE_COLOR, None).unwrap().id;
        s.set_account_kids(kid, true).unwrap();
        let refused = s.choose_language(kid, "en").unwrap_err().to_string();
        assert_eq!(refused, "kids_profile");
        s.choose_language(kid, "pt-BR").unwrap();
        assert_eq!(saved(&s, kid), json!({}));
        // Its subtitles are its own.
        s.save_player_prefs(kid, map(json!({"subScale": 2, "lang": "en"})))
            .unwrap();
        assert_eq!(s.language(kid).unwrap().as_deref(), Some("pt-BR"));
        assert_eq!(saved(&s, kid), json!({"subScale": 2}));
    }

    /// Only a choice is copied: whoever made none follows their device's (R-SET-1), and so does
    /// the profile they add.
    #[test]
    fn a_new_profile_starts_in_the_language_its_maker_chose() {
        let s = Store::open_in_memory().unwrap();
        let early = s.add_profile(P, "Early", PROFILE_COLOR, None).unwrap().id;
        assert_eq!(saved(&s, early), json!({}), "no language settled yet");
        s.set_setting(keys::LANGUAGE, "en").unwrap();
        let auto = s.add_profile(P, "Auto", PROFILE_COLOR, None).unwrap().id;
        assert_eq!(
            saved(&s, auto),
            json!({}),
            "the device's is nobody's choice"
        );
        s.choose_language(P, "de").unwrap();
        s.save_player_prefs(P, map(json!({"subScale": 2}))).unwrap();
        let leo = s.add_profile(P, "Leo", PROFILE_COLOR, None).unwrap().id;
        assert_eq!(saved(&s, leo), json!({"lang": "de"}));
        s.choose_language(P, "fr").unwrap();
        assert_eq!(s.language(leo).unwrap().as_deref(), Some("de"));
    }

    #[test]
    fn preferences_go_with_their_profile() {
        let s = Store::open_in_memory().unwrap();
        let ana = s.create_profile("Ana", PROFILE_COLOR, None).unwrap();
        let leo = s.create_profile("Leo", PROFILE_COLOR, None).unwrap();
        s.choose_language(ana.id, "fr").unwrap();
        s.hand_over_prefs(ana.id, leo.id).unwrap();
        assert_eq!(saved(&s, leo.id), json!({"lang": "fr"}));
        assert_eq!(saved(&s, ana.id), json!({}));
        // One that has its own keeps them.
        s.choose_language(ana.id, "es").unwrap();
        s.hand_over_prefs(ana.id, leo.id).unwrap();
        assert_eq!(saved(&s, leo.id), json!({"lang": "fr"}));
        // Deleted with the profile.
        s.delete_profile(leo.id).unwrap();
        assert_eq!(s.setting(&keys::profile_prefs(&leo.uid)).unwrap(), None);
        assert_eq!(saved(&s, ana.id), json!({"lang": "es"}));
    }

    #[test]
    fn an_older_versions_object_splits_in_two() {
        let (own, device) =
            split_old_player(r#"{"subScale":2,"volume":30,"autoNext":false}"#).unwrap();
        assert_eq!(
            Value::Object(own),
            json!({"subScale": 2, "autoNext": false})
        );
        assert_eq!(device, r#"{"volume":30}"#);
        assert!(split_old_player("{").is_none());
        assert!(split_old_player("[]").is_none());
    }
}
