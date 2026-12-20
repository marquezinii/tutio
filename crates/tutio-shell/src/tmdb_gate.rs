//! How hard TMDB is asked: a few requests at once, and a rest after failures in a row; and
//! TMDB's id for a title, known or looked up once and remembered. Part of the app state; the
//! `localize` commands and the kids filter (`kids.rs`) go through it.

use std::time::{Duration, Instant};

use serde::Deserialize;
use tutio_core::Store;
use tutio_core::tmdb::{self, Tmdb};

use crate::state::AppState;

/// How long "TMDB doesn't know this IMDb id" is believed: new releases get their IMDb link on
/// TMDB days after they show up in catalogs.
pub(crate) const UNKNOWN_MAX_AGE: i64 = 2 * 24 * 3600;

/// A title as the interface knows it, for asking TMDB about it.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TitleRef {
    pub(crate) kind: String,
    pub(crate) id: String,
    /// TMDB's id when the add-on sent it (Cinemeta's `moviedb_id`).
    #[serde(default)]
    pub(crate) tmdb_id: Option<String>,
}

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

pub(crate) fn id_key(item: &TitleRef) -> String {
    format!("tmdbid|{}|{}", item.kind, item.id)
}

/// TMDB's id for an item without asking the network: sent along, `tmdb:123`, or found before
/// (kept, it never changes; `0` remembers for a while that TMDB doesn't know the title).
/// `Some(None)`: no TMDB title; `None`: needs a lookup. An id of 0 is no id (TMDB starts at 1).
pub(crate) fn known_id(store: &Store, item: &TitleRef) -> Option<Option<u64>> {
    if tmdb::media(&item.kind).is_none() {
        return Some(None);
    }
    let sent = item.tmdb_id.as_deref().and_then(|s| s.trim().parse().ok());
    if let Some(id) = sent.filter(|&id: &u64| id != 0) {
        return Some(Some(id));
    }
    if let Some(rest) = item.id.strip_prefix("tmdb:") {
        let id = rest.split(':').next().and_then(|n| n.parse().ok());
        return Some(id.filter(|&id: &u64| id != 0));
    }
    let (v, age) = store.cache_get(&id_key(item)).ok()??;
    id_from_cache(&v, age)
}

/// A remembered lookup: the id, or `0` for "TMDB doesn't know it" while that is recent enough
/// to believe.
pub(crate) fn id_from_cache(value: &str, age: i64) -> Option<Option<u64>> {
    match value.parse::<u64>().ok()? {
        0 if age > UNKNOWN_MAX_AGE => None,
        0 => Some(None),
        id => Some(Some(id)),
    }
}

/// Counts a TMDB answer: failures in a row make it rest (`Breaker`). Only the service
/// failing counts (network, refused token, rate limit, server errors). An id TMDB doesn't have
/// (404, 422: an add-on may send a wrong one) is that title's answer, "nothing in this
/// language", so one add-on can't switch the feature off for everybody's cards.
pub(crate) fn tally<T: Default>(state: &AppState, r: tutio_core::Result<T>) -> Option<T> {
    match r {
        Ok(v) => {
            state.tmdb_breaker.lock().unwrap().succeeded();
            Some(v)
        }
        Err(tutio_core::Error::Status(_, 404 | 422)) => Some(T::default()),
        Err(e) => {
            if state.tmdb_breaker.lock().unwrap().failed(Instant::now()) {
                tracing::warn!(error = %e, "TMDB keeps failing: titles stay as the add-ons send them for a while");
            }
            None
        }
    }
}

/// TMDB's id for an item: known here, or looked up (and remembered). `None`: TMDB couldn't be
/// asked; `Some(None)`: TMDB doesn't know the title.
pub(crate) async fn resolve_id(
    state: &AppState,
    tmdb: &Tmdb,
    item: &TitleRef,
) -> Option<Option<u64>> {
    let known = known_id(&state.store.lock().unwrap(), item);
    match known {
        Some(id) => Some(id),
        None => {
            let found = tally(state, tmdb.find(&item.kind, &item.id).await)?;
            let _ = state
                .store
                .lock()
                .unwrap()
                .cache_put(&id_key(item), &found.unwrap_or(0).to_string());
            Some(found)
        }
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
