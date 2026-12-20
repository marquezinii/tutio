//! How hard TMDB is asked: a few requests at once, and a rest after failures in a row.
//! Part of the app state; the `localize` commands go through it.

use std::time::{Duration, Instant};

/// Requests to TMDB at once, across every batch.
pub const PARALLEL: usize = 6;
/// Failures in a row after which TMDB rests (offline, the token revoked): every card would
/// otherwise wait on its own timeout.
pub(crate) const GIVE_UP_AFTER: u32 = 4;
/// How long TMDB isn't asked after giving up. Then one more failure is enough to rest again,
/// so a revoked token costs a few requests every few minutes, and only while cards ask.
const REST: Duration = Duration::from_secs(5 * 60);

/// Whether TMDB is being asked: failures in a row past `GIVE_UP_AFTER` make it rest for
/// `REST`, a success forgets them.
#[derive(Debug, Default)]
pub struct Breaker {
    pub(crate) failures: u32,
    resting_until: Option<Instant>,
}

impl Breaker {
    pub(crate) fn allows(&self, now: Instant) -> bool {
        self.resting_until.is_none_or(|until| now >= until)
    }

    pub(crate) fn succeeded(&mut self) {
        *self = Self::default();
    }

    /// Counts a failure; true when this one makes it give up after asking normally (to log
    /// once, not for every request that was already out).
    pub(crate) fn failed(&mut self, now: Instant) -> bool {
        self.failures += 1;
        if self.failures < GIVE_UP_AFTER {
            return false;
        }
        let was_asking = self.resting_until.is_none();
        self.resting_until = Some(now + REST);
        // After the rest, the first failure sends it back to rest.
        self.failures = GIVE_UP_AFTER - 1;
        was_asking
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Giving up on TMDB lasts a rest, not the whole run: a phone that opened offline (or lost
    /// Wi-Fi for a moment while six requests were out) gets localized titles back by itself.
    #[test]
    fn giving_up_on_tmdb_lasts_a_rest_not_the_whole_run() {
        let t0 = Instant::now();
        let mut b = Breaker::default();
        assert!(b.allows(t0));
        for n in 1..GIVE_UP_AFTER {
            assert!(!b.failed(t0), "{n}");
            assert!(b.allows(t0));
        }
        assert!(b.failed(t0), "gives up (and says so) once");
        assert!(!b.allows(t0));
        assert!(!b.allows(t0 + REST - Duration::from_secs(1)));
        // A request still in flight failing meanwhile doesn't log again.
        assert!(!b.failed(t0));
        let later = t0 + REST * 2;
        assert!(b.allows(later), "tried again after the rest");
        // One more failure right away is enough to rest again.
        b.failed(later);
        assert!(!b.allows(later));
        // A success forgets the failures.
        let after = later + REST * 2;
        assert!(b.allows(after));
        b.succeeded();
        for _ in 1..GIVE_UP_AFTER {
            b.failed(after);
        }
        assert!(b.allows(after));
    }
}
