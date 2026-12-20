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

use std::collections::HashMap;
use std::time::{Duration, Instant};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use subtle::ConstantTimeEq;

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
/// The first pause; each wrong PIN after it doubles it, up to [`PIN_LONGEST_WAIT`].
pub const PIN_WAIT: Duration = Duration::from_secs(30);
pub const PIN_LONGEST_WAIT: Duration = Duration::from_secs(5 * 60);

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

/// Wrong PINs per profile on this device, in memory: after [`PIN_TRIES`] wrong ones in a row,
/// that profile can't be tried for [`PIN_WAIT`], doubling with each wrong one after the pause
/// (up to [`PIN_LONGEST_WAIT`]). The right PIN forgets them. A pause, not a lockout: the person
/// whose profile it is must never be locked out of it for long.
#[derive(Debug, Default)]
pub struct PinGuard {
    by_profile: HashMap<i64, Attempts>,
}

#[derive(Debug, Default)]
struct Attempts {
    wrong: u32,
    until: Option<Instant>,
}

impl PinGuard {
    /// How long until `profile` may be tried again (`None`: now).
    pub fn wait(&self, profile: i64, now: Instant) -> Option<Duration> {
        let until = self.by_profile.get(&profile)?.until?;
        (until > now).then(|| until - now)
    }

    /// Counts a wrong PIN for `profile`; the pause it starts, if any.
    pub fn wrong(&mut self, profile: i64, now: Instant) -> Option<Duration> {
        let a = self.by_profile.entry(profile).or_default();
        a.wrong += 1;
        if a.wrong < PIN_TRIES {
            return None;
        }
        let doublings = (a.wrong - PIN_TRIES).min(8);
        let pause = (PIN_WAIT * 2u32.pow(doublings)).min(PIN_LONGEST_WAIT);
        a.until = Some(now + pause);
        Some(pause)
    }

    /// The right PIN: `profile` starts over.
    pub fn right(&mut self, profile: i64) {
        self.by_profile.remove(&profile);
    }
}

/// Why choosing a locked profile was refused. The codes are the interface's (`pin_…`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PinRefusal {
    /// The profile has a PIN and none was typed.
    Required,
    /// The PIN typed is not that profile's.
    Wrong,
    /// Too many wrong PINs: try again after this long.
    Wait(Duration),
}

impl std::fmt::Display for PinRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Required => f.write_str("pin_required"),
            Self::Wrong => f.write_str("pin_wrong"),
            // Whole seconds, rounded up: "wait 0 s" would be a lie.
            Self::Wait(d) => write!(
                f,
                "pin_wait:{}",
                d.as_secs() + u64::from(d.subsec_nanos() > 0)
            ),
        }
    }
}

impl PinGuard {
    /// May `profile`, whose PIN hash is `stored` (`None`: no PIN), be chosen with `typed`?
    /// A profile without a PIN always may. Wrong PINs are counted, and while a pause lasts
    /// nothing is checked, not even the right PIN.
    pub fn unlock(
        &mut self,
        profile: i64,
        stored: Option<&str>,
        typed: Option<&str>,
        now: Instant,
    ) -> Result<(), PinRefusal> {
        let Some(stored) = stored else {
            return Ok(());
        };
        if let Some(wait) = self.wait(profile, now) {
            return Err(PinRefusal::Wait(wait));
        }
        let Some(typed) = typed.map(str::trim).filter(|t| !t.is_empty()) else {
            return Err(PinRefusal::Required);
        };
        if verify_pin(stored, typed) {
            self.right(profile);
            return Ok(());
        }
        Err(match self.wrong(profile, now) {
            Some(wait) => PinRefusal::Wait(wait),
            None => PinRefusal::Wrong,
        })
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
        let t0 = Instant::now();
        let mut g = PinGuard::default();
        let hash = hash_pin("2468", &[3; 16], 1_000);
        assert_eq!(g.unlock(1, None, None, t0), Ok(()), "no PIN, no question");
        assert_eq!(
            g.unlock(1, Some(&hash), None, t0),
            Err(PinRefusal::Required)
        );
        assert_eq!(
            g.unlock(1, Some(&hash), Some(" "), t0),
            Err(PinRefusal::Required)
        );
        assert_eq!(g.unlock(1, Some(&hash), Some("2468"), t0), Ok(()));
        for _ in 1..PIN_TRIES {
            assert_eq!(
                g.unlock(1, Some(&hash), Some("1111"), t0),
                Err(PinRefusal::Wrong)
            );
        }
        assert_eq!(
            g.unlock(1, Some(&hash), Some("1111"), t0),
            Err(PinRefusal::Wait(PIN_WAIT))
        );
        let soon = t0 + Duration::from_millis(500);
        assert_eq!(
            g.unlock(1, Some(&hash), Some("2468"), soon),
            Err(PinRefusal::Wait(PIN_WAIT - Duration::from_millis(500))),
            "during the pause even the right PIN waits"
        );
        assert_eq!(
            PinRefusal::Wait(PIN_WAIT - Duration::from_millis(500)).to_string(),
            "pin_wait:30"
        );
        assert_eq!(
            g.unlock(1, Some(&hash), Some("2468"), t0 + PIN_WAIT),
            Ok(())
        );
    }

    #[test]
    fn five_wrong_pins_pause_that_profile_and_the_pause_grows() {
        let t0 = Instant::now();
        let mut g = PinGuard::default();
        for _ in 1..PIN_TRIES {
            assert_eq!(g.wrong(1, t0), None);
            assert_eq!(g.wait(1, t0), None, "no pause before the fifth");
        }
        assert_eq!(g.wrong(1, t0), Some(PIN_WAIT));
        assert_eq!(g.wait(1, t0), Some(PIN_WAIT));
        assert_eq!(g.wait(2, t0), None, "other profiles are not paused");
        let later = t0 + PIN_WAIT;
        assert_eq!(g.wait(1, later), None, "the pause ends");
        assert_eq!(
            g.wrong(1, later),
            Some(PIN_WAIT * 2),
            "then each wrong PIN doubles it"
        );
        let mut at = later;
        for _ in 0..10 {
            at += PIN_LONGEST_WAIT;
            assert!(g.wrong(1, at).unwrap() <= PIN_LONGEST_WAIT);
        }
        assert_eq!(g.wrong(1, at), Some(PIN_LONGEST_WAIT));
        g.right(1);
        assert_eq!(g.wait(1, at), None, "the right PIN forgets the wrong ones");
        assert_eq!(g.wrong(1, at), None);
    }
}
