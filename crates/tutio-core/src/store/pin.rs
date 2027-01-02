//! A profile's PIN: checking a typed PIN against the stored hash, and pausing after wrong ones.
//!
//! **A convenience lock, not security.** It keeps children and relatives out of someone's
//! profile on a shared screen. A PIN has 4 to 6 digits, at most a million possibilities: anyone
//! who holds the hash (a copy of this device's database, the account's rows) finds the PIN in
//! seconds whatever the hashing costs. Nothing secret is behind it; the account's password is.
//!
//! PINs are set, changed and removed only on the account's web page (tutio.online/account),
//! which writes the hash; the app only verifies it and never sends it back. The format, which
//! the web page computes with WebCrypto, is in `docs/domain-model.md`:
//!
//! `pbkdf2-sha256$<iterations>$<salt, standard base64>$<32-byte hash, standard base64>`
//!
//! PBKDF2-HMAC-SHA256 over the PIN's digits as UTF-8, with a random 16-byte salt and
//! [`PIN_ITERATIONS`] rounds (the web page's choice; stored, so it can change).

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use subtle::ConstantTimeEq;

use super::Store;
use crate::error::Result;
use crate::keys;

/// The rounds the web page uses for new PINs. Any count within
/// `MIN_ITERATIONS..=MAX_ITERATIONS` is accepted, since the hash says its own.
pub const PIN_ITERATIONS: u32 = 100_000;
/// Fewer rounds than this is no hash the web page writes: refused.
const MIN_ITERATIONS: u32 = 1_000;
/// More would let one bad row (the account is the user's own to write) hang a profile switch
/// on a slow phone.
const MAX_ITERATIONS: u32 = 1_000_000;

/// Wrong PINs in a row before a pause.
pub const PIN_TRIES: u32 = 5;
/// The first pause, in seconds; each wrong PIN after it doubles it, up to [`PIN_LONGEST_WAIT`].
pub const PIN_WAIT: i64 = 30;
pub const PIN_LONGEST_WAIT: i64 = 5 * 60;

/// A PIN as typed: 4 to 6 digits.
pub fn is_pin(pin: &str) -> bool {
    (4..=6).contains(&pin.len()) && pin.bytes().all(|b| b.is_ascii_digit())
}

/// The hash in the stored format, from its parts (the web page's job; here for tests).
pub fn hash_pin(pin: &str, salt: &[u8], iterations: u32) -> String {
    let mut out = [0u8; 32];
    pbkdf2::pbkdf2_hmac::<sha2::Sha256>(pin.as_bytes(), salt, iterations, &mut out);
    format!(
        "pbkdf2-sha256${iterations}${}${}",
        STANDARD.encode(salt),
        STANDARD.encode(out)
    )
}

/// Whether `stored` reads as a PIN hash this app can check.
pub fn is_pin_hash(stored: &str) -> bool {
    parse(stored).is_some()
}

fn parse(stored: &str) -> Option<(u32, Vec<u8>, Vec<u8>)> {
    let mut parts = stored.split('$');
    if parts.next()? != "pbkdf2-sha256" {
        return None;
    }
    let iterations: u32 = parts.next()?.parse().ok()?;
    let salt = STANDARD.decode(parts.next()?).ok()?;
    let hash = STANDARD.decode(parts.next()?).ok()?;
    let fits = (MIN_ITERATIONS..=MAX_ITERATIONS).contains(&iterations)
        && (8..=64).contains(&salt.len())
        && hash.len() == 32
        && parts.next().is_none();
    fits.then_some((iterations, salt, hash))
}

/// Whether `pin` is the one `stored` was made from. A hash this app can't read opens nothing:
/// the profile stays locked until the web page writes a good one (or removes it).
pub fn verify_pin(stored: &str, pin: &str) -> bool {
    let Some((iterations, salt, hash)) = parse(stored) else {
        return false;
    };
    if !is_pin(pin) {
        return false;
    }
    let mut out = [0u8; 32];
    pbkdf2::pbkdf2_hmac::<sha2::Sha256>(pin.as_bytes(), &salt, iterations, &mut out);
    out.ct_eq(&hash[..]).into()
}

/// Wrong PINs in a row for one profile on this device, kept in the store
/// ([`keys::pin_tries`], a device secret: never synced, never in backups, never readable or
/// writable by the interface), so closing and opening the app doesn't end a pause. After
/// [`PIN_TRIES`] wrong ones the profile can't be tried for [`PIN_WAIT`] seconds, doubling with
/// each wrong one after the pause (up to [`PIN_LONGEST_WAIT`]). The right PIN clears it. A
/// pause, not a lockout: the person whose profile it is must never be locked out for long.
///
/// Dates are the wall clock's seconds (`clock::now`, given as `now`). A clock moved back can't
/// stretch a pause: what is left never exceeds the pause's own length (the end is moved to
/// `now + pause`), so the profile opens at most that long after any clock change. Moving the
/// clock forward does end a pause early: anyone at the device can do that, and this is a
/// convenience lock, not security.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PinTries {
    /// Wrong PINs since the last right one.
    pub wrong: u32,
    /// When the current pause ends (unix seconds); 0: none.
    pub until: i64,
    /// The current pause's length in seconds.
    pub pause: i64,
}

impl PinTries {
    /// Seconds until the profile may be tried again (`None`: now). Moves the end closer when
    /// the clock went back, so the wait is never longer than the pause itself.
    pub fn wait(&mut self, now: i64) -> Option<i64> {
        if self.until <= now || self.pause <= 0 {
            return None;
        }
        if self.until - now > self.pause {
            self.until = now + self.pause;
        }
        Some(self.until - now)
    }

    /// Counts a wrong PIN; the pause it starts, in seconds, if any.
    pub fn wrong(&mut self, now: i64) -> Option<i64> {
        self.wrong = self.wrong.saturating_add(1);
        if self.wrong < PIN_TRIES {
            return None;
        }
        let doublings = (self.wrong - PIN_TRIES).min(8);
        self.pause = (PIN_WAIT << doublings).min(PIN_LONGEST_WAIT);
        self.until = now.saturating_add(self.pause);
        Some(self.pause)
    }

    /// [`Self::unlock`] at the wall clock's now (`clock::now`).
    pub fn unlock_now(
        &mut self,
        stored: Option<&str>,
        typed: Option<&str>,
    ) -> std::result::Result<(), PinRefusal> {
        self.unlock(stored, typed, crate::clock::now())
    }

    /// May a profile whose PIN hash is `stored` (`None`: no PIN) be chosen with `typed`, at
    /// `now`? Without a PIN, always. Wrong PINs are counted; while a pause lasts nothing is
    /// checked, not even the right PIN; the right one clears the count.
    pub fn unlock(
        &mut self,
        stored: Option<&str>,
        typed: Option<&str>,
        now: i64,
    ) -> std::result::Result<(), PinRefusal> {
        let Some(stored) = stored else {
            return Ok(());
        };
        if let Some(wait) = self.wait(now) {
            return Err(PinRefusal::Wait(wait));
        }
        let Some(typed) = typed.map(str::trim).filter(|t| !t.is_empty()) else {
            return Err(PinRefusal::Required);
        };
        if verify_pin(stored, typed) {
            *self = Self::default();
            return Ok(());
        }
        Err(match self.wrong(now) {
            Some(wait) => PinRefusal::Wait(wait),
            None => PinRefusal::Wrong,
        })
    }
}

impl Store {
    /// Profile `id`'s wrong PINs on this device (none recorded: a fresh start; an unreadable
    /// record too, since it can't be made to mean "forever").
    pub fn pin_tries(&self, id: i64) -> Result<PinTries> {
        let raw: Option<String> = self
            .conn
            .query_row(
                "SELECT value FROM settings WHERE key = ?1",
                [keys::pin_tries(id)],
                |r| r.get(0),
            )
            .optional()?;
        Ok(raw
            .and_then(|v| serde_json::from_str(&v).ok())
            .unwrap_or_default())
    }

    /// Keeps profile `id`'s wrong PINs (a fresh start removes the record).
    pub fn set_pin_tries(&self, id: i64, tries: &PinTries) -> Result<()> {
        if *tries == PinTries::default() {
            self.conn
                .execute("DELETE FROM settings WHERE key = ?1", [keys::pin_tries(id)])?;
            return Ok(());
        }
        self.set_setting(&keys::pin_tries(id), &serde_json::to_string(tries)?)
    }
}

/// Why choosing a locked profile was refused. The codes are the interface's (`pin_…`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PinRefusal {
    /// The profile has a PIN and none was typed.
    Required,
    /// The PIN typed is not that profile's.
    Wrong,
    /// Too many wrong PINs: try again after this many seconds.
    Wait(i64),
}

impl std::fmt::Display for PinRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Required => f.write_str("pin_required"),
            Self::Wrong => f.write_str("pin_wrong"),
            Self::Wait(s) => write!(f, "pin_wait:{}", s.max(&1)),
        }
    }
}

/// Use profile `id` while `active` is in use. One with a PIN asks it every time it is chosen,
/// even when it is the one already in use ("Who's watching?" at launch); leaving a kids profile
/// asks the main profile's (`Store::pin_guard`) or, with no PIN to ask, that a grown-up answered
/// (`grown_up`: the interface asks for numbers written out, as Disney+ does). The pause after wrong PINs is
/// [`PinTries::unlock`]'s, and the wrong PINs are kept in the store, so reopening the app
/// doesn't end a pause. On success `id` is saved as the active profile; the app keeps its own
/// copy. `turn` is held while a PIN is checked, so two tries at once can't both count from the
/// same record. The error is the code the interface shows (`pin_required`, `pin_wrong`,
/// `pin_wait:<s>`, `grown_up_required`).
pub fn switch_profile(
    store: &std::sync::Mutex<Store>,
    turn: &std::sync::Mutex<()>,
    active: i64,
    id: i64,
    pin: Option<&str>,
    grown_up: bool,
) -> std::result::Result<(), String> {
    let _turn = turn.lock().unwrap();
    let (guard, stored, mut tries) = {
        let store = store.lock().unwrap();
        if !store
            .profiles()
            .map_err(|e| e.to_string())?
            .iter()
            .any(|p| p.id == id)
        {
            return Err("profile not found".into());
        }
        // Whose PIN: the profile's own, or the main profile's when leaving a kids profile.
        match store.pin_guard(active, id).map_err(|e| e.to_string())? {
            Some(g) => (
                g,
                store.profile_pin(g).map_err(|e| e.to_string())?,
                store.pin_tries(g).map_err(|e| e.to_string())?,
            ),
            None if !grown_up && store.leaves_kids(active, id).map_err(|e| e.to_string())? => {
                return Err("grown_up_required".into());
            }
            None => (id, None, PinTries::default()),
        }
    };
    // Checked without the store: the hash takes a moment, and the app keeps using the store.
    let unlocked = tries.unlock_now(stored.as_deref(), pin);
    let store = store.lock().unwrap();
    if stored.is_some() {
        store
            .set_pin_tries(guard, &tries)
            .map_err(|e| e.to_string())?;
    }
    unlocked.map_err(|r| r.to_string())?;
    store
        .set_setting(keys::ACTIVE_PROFILE, &id.to_string())
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod switch_tests {
    use std::sync::Mutex;

    use super::switch_profile;
    use crate::Store;
    use crate::store::hash_pin;

    fn switch(
        store: &Mutex<Store>,
        active: &mut i64,
        id: i64,
        pin: Option<&str>,
    ) -> Result<(), String> {
        switch_profile(store, &Mutex::new(()), *active, id, pin, false)?;
        *active = id;
        Ok(())
    }

    #[test]
    fn a_locked_profile_is_chosen_only_with_its_pin() {
        let st = Store::open_in_memory().unwrap();
        let mut active = st.profiles().unwrap()[0].id;
        let main = active;
        let kid = st.create_profile("Kid", "#fff", None).unwrap().id;
        st.set_account_pin(main, Some(&hash_pin("1234", &[9; 16], 1_000)))
            .unwrap();
        let store = Mutex::new(st);
        switch(&store, &mut active, kid, None).unwrap();
        assert_eq!(
            switch(&store, &mut active, main, None),
            Err("pin_required".into())
        );
        assert_eq!(
            switch(&store, &mut active, main, Some("0000")),
            Err("pin_wrong".into())
        );
        assert_eq!(active, kid, "still the kid's");
        switch(&store, &mut active, main, Some("1234")).unwrap();
        assert_eq!(active, main);
        assert_eq!(
            switch(&store, &mut active, main, None),
            Err("pin_required".into()),
            "asked again even when it is the one in use"
        );
        for _ in 1..crate::store::PIN_TRIES {
            assert_eq!(
                switch(&store, &mut active, main, Some("0000")),
                Err("pin_wrong".into())
            );
        }
        assert_eq!(
            switch(&store, &mut active, main, Some("0000")),
            Err("pin_wait:30".into())
        );
        assert!(
            switch(&store, &mut active, main, Some("1234"))
                .unwrap_err()
                .starts_with("pin_wait:"),
            "five wrong ones in a row: a pause, the right PIN included"
        );
        assert!(
            store.lock().unwrap().pin_tries(main).unwrap().until > 0,
            "kept in the store, for the next launch"
        );
    }

    /// Leaving a kids profile for an open one takes the main profile's PIN (R-PROF-10).
    #[test]
    fn leaving_a_kids_profile_takes_the_main_profiles_pin() {
        let st = Store::open_in_memory().unwrap();
        let mut active = st.profiles().unwrap()[0].id;
        let main = active;
        let kid = st.create_profile("Kid", "#fff", None).unwrap().id;
        let open = st.create_profile("Open", "#fff", None).unwrap().id;
        st.set_account_kids(kid, true).unwrap();
        st.set_account_pin(main, Some(&hash_pin("1234", &[9; 16], 1_000)))
            .unwrap();
        let store = Mutex::new(st);
        switch(&store, &mut active, kid, None).unwrap();
        assert_eq!(
            switch(&store, &mut active, open, None),
            Err("pin_required".into())
        );
        assert_eq!(
            switch(&store, &mut active, open, Some("0000")),
            Err("pin_wrong".into())
        );
        assert_eq!(
            store.lock().unwrap().pin_tries(main).unwrap().wrong,
            1,
            "counted against the PIN that was asked"
        );
        switch(&store, &mut active, open, Some("1234")).unwrap();
        assert_eq!(active, open);
        assert_eq!(
            store
                .lock()
                .unwrap()
                .setting(crate::keys::ACTIVE_PROFILE)
                .unwrap()
                .as_deref(),
            Some(open.to_string().as_str())
        );
    }
}

#[cfg(test)]
mod grown_up_tests {
    use std::sync::Mutex;

    use super::switch_profile;
    use crate::Store;
    use crate::store::hash_pin;

    /// With no PIN to ask, leaving a kids profile still takes a grown-up; and a grown-up's answer
    /// stands for no PIN (R-PROF-10).
    #[test]
    fn leaving_a_kids_profile_without_any_pin_takes_a_grown_up() {
        let st = Store::open_in_memory().unwrap();
        let main = st.profiles().unwrap()[0].id;
        let kid = st.create_profile("Kid", "#fff", None).unwrap().id;
        let sister = st.create_profile("Sister", "#fff", None).unwrap().id;
        st.set_account_kids(kid, true).unwrap();
        st.set_account_kids(sister, true).unwrap();
        let store = Mutex::new(st);
        let go =
            |from, to, grown_up| switch_profile(&store, &Mutex::new(()), from, to, None, grown_up);
        assert_eq!(go(kid, main, false), Err("grown_up_required".into()));
        assert_eq!(go(kid, main, true), Ok(()));
        for (from, to) in [(main, kid), (kid, sister), (kid, kid)] {
            assert_eq!(go(from, to, false), Ok(()), "nobody leaves");
        }
        store
            .lock()
            .unwrap()
            .set_account_pin(main, Some(&hash_pin("1234", &[9; 16], 1_000)))
            .unwrap();
        assert_eq!(go(kid, main, true), Err("pin_required".into()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The vector in docs/domain-model.md, made with Python's `hashlib.pbkdf2_hmac` (not with
    /// this code): the web page that writes PINs checks itself against the same one.
    const VECTOR: &str = "pbkdf2-sha256$100000$AAECAwQFBgcICQoLDA0ODw==$hp5sg1DFvrCsw5n7qsO2DSIEM4lrJqZHc00NjxWG4fo=";

    #[test]
    fn the_documented_vector_checks_out() {
        let salt: Vec<u8> = (0u8..16).collect();
        assert_eq!(hash_pin("1234", &salt, PIN_ITERATIONS), VECTOR);
        assert!(verify_pin(VECTOR, "1234"));
        assert!(!verify_pin(VECTOR, "1235"));
        assert!(!verify_pin(VECTOR, "12345"));
    }

    #[test]
    fn a_pin_is_four_to_six_digits() {
        for ok in ["0000", "12345", "999999"] {
            assert!(is_pin(ok), "{ok}");
        }
        for bad in ["", "123", "1234567", "12a4", " 1234", "١٢٣٤"] {
            assert!(!is_pin(bad), "{bad}");
        }
    }

    /// A hash the app can't read, or one asking for too many rounds, opens nothing.
    #[test]
    fn odd_hashes_open_nothing() {
        let salt = [7u8; 16];
        let cheap = hash_pin("1234", &salt, 1_000);
        assert!(verify_pin(&cheap, "1234"));
        for bad in [
            "",
            "1234",
            "pbkdf2-sha1$1000$AAAAAAAAAAAAAAAAAAAAAA==$AAAA",
            &hash_pin("1234", &salt, 999),
            "pbkdf2-sha256$2000000$AAECAwQFBgcICQoLDA0ODw==$hp5sg1DFvrCsw5n7qsO2DSIEM4lrJqZHc00NjxWG4fo=",
            &format!("{cheap}$extra"),
            "pbkdf2-sha256$100000$not base64$hp5sg1DFvrCsw5n7qsO2DSIEM4lrJqZHc00NjxWG4fo=",
        ] {
            assert!(!is_pin_hash(bad), "{bad}");
            assert!(!verify_pin(bad, "1234"), "{bad}");
        }
    }

    #[test]
    fn choosing_a_locked_profile_takes_its_pin() {
        let t0 = 1_000_000;
        let mut g = PinTries::default();
        let hash = hash_pin("2468", &[3; 16], 1_000);
        assert_eq!(g.unlock(None, None, t0), Ok(()), "no PIN, no question");
        assert_eq!(g.unlock(Some(&hash), None, t0), Err(PinRefusal::Required));
        assert_eq!(
            g.unlock(Some(&hash), Some(" "), t0),
            Err(PinRefusal::Required)
        );
        assert_eq!(g.unlock(Some(&hash), Some("2468"), t0), Ok(()));
        for _ in 1..PIN_TRIES {
            assert_eq!(
                g.unlock(Some(&hash), Some("1111"), t0),
                Err(PinRefusal::Wrong)
            );
        }
        assert_eq!(
            g.unlock(Some(&hash), Some("1111"), t0),
            Err(PinRefusal::Wait(PIN_WAIT))
        );
        assert_eq!(
            g.unlock(Some(&hash), Some("2468"), t0 + 10),
            Err(PinRefusal::Wait(PIN_WAIT - 10)),
            "during the pause even the right PIN waits"
        );
        assert_eq!(PinRefusal::Wait(20).to_string(), "pin_wait:20");
        assert_eq!(g.unlock(Some(&hash), Some("2468"), t0 + PIN_WAIT), Ok(()));
        assert_eq!(g, PinTries::default(), "the right PIN clears the record");
    }

    #[test]
    fn five_wrong_pins_pause_and_the_pause_grows() {
        let t0 = 1_000_000;
        let mut g = PinTries::default();
        for _ in 1..PIN_TRIES {
            assert_eq!(g.wrong(t0), None);
            assert_eq!(g.wait(t0), None, "no pause before the fifth");
        }
        assert_eq!(g.wrong(t0), Some(PIN_WAIT));
        assert_eq!(g.wait(t0), Some(PIN_WAIT));
        let later = t0 + PIN_WAIT;
        assert_eq!(g.wait(later), None, "the pause ends");
        assert_eq!(
            g.wrong(later),
            Some(PIN_WAIT * 2),
            "then each wrong PIN doubles it"
        );
        let mut at = later;
        for _ in 0..20 {
            at += PIN_LONGEST_WAIT;
            assert!(g.wrong(at).unwrap() <= PIN_LONGEST_WAIT);
        }
        assert_eq!(g.wrong(at), Some(PIN_LONGEST_WAIT));
    }

    /// A clock moved back can't make a pause last longer than itself (nor forever); the
    /// record never makes a profile unusable for good.
    #[test]
    fn a_clock_moved_back_never_stretches_a_pause() {
        let t0 = 1_000_000;
        let mut g = PinTries::default();
        for _ in 0..PIN_TRIES {
            g.wrong(t0);
        }
        let back = t0 - 365 * 86_400;
        assert_eq!(
            g.wait(back),
            Some(PIN_WAIT),
            "a year back: one pause, not a year"
        );
        assert_eq!(g.wait(back + PIN_WAIT), None, "and then it opens");
        // A damaged record far in the future: the same.
        let mut odd = PinTries {
            wrong: 9,
            until: i64::MAX,
            pause: PIN_LONGEST_WAIT,
        };
        assert_eq!(odd.wait(t0), Some(PIN_LONGEST_WAIT));
        assert_eq!(odd.wait(t0 + PIN_LONGEST_WAIT), None);
    }

    /// Closing and opening the app keeps the pause: it lives in the store, as a device secret.
    #[test]
    fn the_pause_survives_opening_the_store_again() {
        let dir = std::env::temp_dir().join(format!("tutio-pin-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("tutio.db");
        let _ = std::fs::remove_file(&db);
        let now = crate::clock::now();
        {
            let s = Store::open(&db).unwrap();
            let mut g = s.pin_tries(1).unwrap();
            for _ in 0..PIN_TRIES {
                g.wrong(now);
            }
            s.set_pin_tries(1, &g).unwrap();
        }
        let s = Store::open(&db).unwrap();
        let mut g = s.pin_tries(1).unwrap();
        assert_eq!(g.wait(now), Some(PIN_WAIT));
        assert_eq!(s.pin_tries(2).unwrap(), PinTries::default(), "per profile");
        let key = keys::pin_tries(1);
        assert!(keys::is_device_secret(&key) && !keys::travels_in_backup(&key));
        assert!(
            !s.export().unwrap().settings.contains_key(&key),
            "never in a backup"
        );
        s.set_pin_tries(1, &PinTries::default()).unwrap();
        assert!(
            s.setting(&key).unwrap().is_none(),
            "a fresh start leaves nothing"
        );
        drop(s);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
