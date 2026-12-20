//! Titles, synopses, posters and logos in the app's language (TMDB), for what is on screen.
//!
//! The UI asks in batches for the cards it shows and lays the answers over the add-on's data
//! when drawing: what is stored and synced (library, progress, seen marks) keeps the add-on's
//! own names, so another device in another language never gets these.
//!
//! Answers are cached by TMDB's own id (`tmdb|pt-BR|movie|771`), never by the add-on's: an
//! add-on that sends a wrong TMDB id for an IMDb id only mislabels its own card, it can't
//! change what another add-on's card for that IMDb id shows.

use std::time::{Duration, Instant};

use futures::StreamExt;
use serde::Deserialize;
use tutio_core::Store;
use tutio_core::tmdb::{self, Lang, Localized, Tmdb, Trailers};

use super::CmdResult;
use crate::state::{AppState, Shared};

/// Answers are kept a month (the cache's own limit): official titles and art rarely change.
const MAX_AGE: i64 = 30 * 24 * 3600;
/// Trailers are kept a week: new ones (a dubbed one, the final trailer) arrive around a premiere.
const TRAILERS_MAX_AGE: i64 = 7 * 24 * 3600;
/// Requests to TMDB at once, across every batch.
pub const PARALLEL: usize = 6;
/// Failures in a row after which TMDB rests (offline, the token revoked): every card would
/// otherwise wait on its own timeout.
const GIVE_UP_AFTER: u32 = 4;
/// How long TMDB isn't asked after giving up. Then one more failure is enough to rest again,
/// so a revoked token costs a few requests every few minutes, and only while cards ask.
const REST: Duration = Duration::from_secs(5 * 60);
/// How long "TMDB doesn't know this IMDb id" is believed: new releases get their IMDb link on
/// TMDB days after they show up in catalogs.
const UNKNOWN_MAX_AGE: i64 = 2 * 24 * 3600;

/// Whether TMDB is being asked: failures in a row past `GIVE_UP_AFTER` make it rest for
/// `REST`, a success forgets them.
#[derive(Debug, Default)]
pub struct Breaker {
    failures: u32,
    resting_until: Option<Instant>,
}

impl Breaker {
    fn allows(&self, now: Instant) -> bool {
        self.resting_until.is_none_or(|until| now >= until)
    }

    fn succeeded(&mut self) {
        *self = Self::default();
    }

    /// Counts a failure; true when this one makes it give up after asking normally (to log
    /// once, not for every request that was already out).
    fn failed(&mut self, now: Instant) -> bool {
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

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalizeItem {
    kind: String,
    id: String,
    /// TMDB's id when the add-on sent it (Cinemeta's `moviedb_id`).
    #[serde(default)]
    tmdb_id: Option<String>,
}

/// The build has a TMDB token: Settings offers the switch only then.
#[tauri::command]
pub fn localize_available(state: Shared<'_>) -> bool {
    state.tmdb.is_some()
}

/// One answer per item, in order: what changes in `locale` (all fields empty when nothing
/// official exists in that language), or `None` when it couldn't be asked (offline, TMDB down,
/// no token): the UI shows the add-on's data and asks again another time.
#[tauri::command]
pub async fn localize(
    state: Shared<'_>,
    items: Vec<LocalizeItem>,
    locale: String,
) -> CmdResult<Vec<Option<Localized>>> {
    let (Some(tmdb), Some(lang)) = (state.tmdb.clone(), Lang::from_locale(&locale)) else {
        return Ok(items.iter().map(|_| None).collect());
    };
    let mut answers: Vec<Option<Localized>> = vec![None; items.len()];
    let mut missing = Vec::new();
    {
        let store = state.store.lock().unwrap();
        for (i, item) in items.iter().enumerate() {
            match known_id(&store, item) {
                // Not a movie or series, or TMDB doesn't know it: nothing changes.
                Some(None) => answers[i] = Some(Localized::default()),
                Some(Some(id)) => match cached_answer(&store, &locale, &item.kind, id) {
                    Some(answer) => answers[i] = Some(answer),
                    None => missing.push(i),
                },
                None => missing.push(i),
            }
        }
    }
    if missing.is_empty() {
        return Ok(answers);
    }
    let state = &*state;
    let fetched: Vec<(usize, Option<Localized>)> = futures::stream::iter(missing)
        .map(|i| {
            let (tmdb, lang, locale, item) = (&tmdb, &lang, &locale, &items[i]);
            async move {
                let _turn = state.tmdb_gate.acquire().await.ok()?;
                Some((i, ask(state, tmdb, lang, locale, item).await))
            }
        })
        .buffer_unordered(PARALLEL)
        .filter_map(|x| async move { x })
        .collect()
        .await;
    for (i, answer) in fetched {
        answers[i] = answer;
    }
    Ok(answers)
}

fn answer_key(locale: &str, kind: &str, id: u64) -> Option<String> {
    Some(format!("tmdb|{locale}|{}|{id}", tmdb::media(kind)?))
}

fn id_key(item: &LocalizeItem) -> String {
    format!("tmdbid|{}|{}", item.kind, item.id)
}

fn cached_answer(store: &Store, locale: &str, kind: &str, id: u64) -> Option<Localized> {
    let (json, age) = store.cache_get(&answer_key(locale, kind, id)?).ok()??;
    (age <= MAX_AGE).then(|| serde_json::from_str(&json).ok())?
}

/// TMDB's id for an item without asking the network: sent along, `tmdb:123`, or found before
/// (kept, it never changes; `0` remembers for a while that TMDB doesn't know the title).
/// `Some(None)`: no TMDB title; `None`: needs a lookup. An id of 0 is no id (TMDB starts at 1).
fn known_id(store: &Store, item: &LocalizeItem) -> Option<Option<u64>> {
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
fn id_from_cache(value: &str, age: i64) -> Option<Option<u64>> {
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
fn tally<T: Default>(state: &AppState, r: tutio_core::Result<T>) -> Option<T> {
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

async fn ask(
    state: &AppState,
    tmdb: &Tmdb,
    lang: &Lang,
    locale: &str,
    item: &LocalizeItem,
) -> Option<Localized> {
    if !state.tmdb_breaker.lock().unwrap().allows(Instant::now()) {
        return None;
    }
    let id = resolve_id(state, tmdb, item).await?;
    // Unknown to TMDB: nothing to change.
    let Some(id) = id else {
        return Some(Localized::default());
    };
    // Another batch may have fetched it meanwhile.
    if let Some(answer) = cached_answer(&state.store.lock().unwrap(), locale, &item.kind, id) {
        return Some(answer);
    }
    let answer = tally(state, tmdb.localize(&item.kind, id, lang).await)?;
    if let (Some(key), Ok(json)) = (
        answer_key(locale, &item.kind, id),
        serde_json::to_string(&answer),
    ) {
        let _ = state.store.lock().unwrap().cache_put(&key, &json);
    }
    Some(answer)
}

/// TMDB's id for an item: known here, or looked up (and remembered). `None`: TMDB couldn't be
/// asked; `Some(None)`: TMDB doesn't know the title.
async fn resolve_id(state: &AppState, tmdb: &Tmdb, item: &LocalizeItem) -> Option<Option<u64>> {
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

fn trailers_key(locale: &str, kind: &str, id: u64) -> Option<String> {
    Some(format!("trailers|{locale}|{}|{id}", tmdb::media(kind)?))
}

/// A title's trailers from TMDB: in `locale`'s language (dubbed or subtitled) and in English.
/// Asked once per title page (kept a week), whatever the localized-art setting says: a trailer
/// in the app's language is worth having either way. `None` when TMDB can't be asked (no
/// token, offline, resting): the page keeps the add-on's own trailers.
#[tauri::command]
pub async fn trailers(
    state: Shared<'_>,
    item: LocalizeItem,
    locale: String,
) -> CmdResult<Option<Trailers>> {
    let Some(tmdb) = state.tmdb.clone() else {
        return Ok(None);
    };
    if tmdb::media(&item.kind).is_none() {
        return Ok(Some(Trailers::default()));
    }
    let state = &*state;
    let _turn = state.tmdb_gate.acquire().await.ok();
    if !state.tmdb_breaker.lock().unwrap().allows(Instant::now()) {
        return Ok(None);
    }
    let Some(id) = resolve_id(state, &tmdb, &item).await else {
        return Ok(None);
    };
    let Some(id) = id else {
        return Ok(Some(Trailers::default()));
    };
    let Some(key) = trailers_key(&locale, &item.kind, id) else {
        return Ok(Some(Trailers::default()));
    };
    let cached = state.store.lock().unwrap().cache_get(&key).ok().flatten();
    if let Some((json, age)) = cached
        && age <= TRAILERS_MAX_AGE
        && let Ok(found) = serde_json::from_str(&json)
    {
        return Ok(Some(found));
    }
    let lang = Lang::from_locale(&locale);
    let Some(found) = tally(state, tmdb.trailers(&item.kind, id, lang.as_ref()).await) else {
        return Ok(None);
    };
    if let Ok(json) = serde_json::to_string(&found) {
        let _ = state.store.lock().unwrap().cache_put(&key, &json);
    }
    Ok(Some(found))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(kind: &str, id: &str, tmdb_id: Option<&str>) -> LocalizeItem {
        LocalizeItem {
            kind: kind.into(),
            id: id.into(),
            tmdb_id: tmdb_id.map(Into::into),
        }
    }

    /// Where TMDB's id comes from without asking the network, in order: what the add-on
    /// sent, a `tmdb:` id, then an earlier lookup (`0` = TMDB doesn't know the title).
    #[test]
    fn the_tmdb_id_is_found_without_the_network_when_possible() {
        let s = Store::open_in_memory().unwrap();
        // Not a movie or a series: nothing to look up.
        assert_eq!(known_id(&s, &item("channel", "tt1", Some("5"))), Some(None));
        assert_eq!(
            known_id(&s, &item("movie", "tt1", Some(" 603 "))),
            Some(Some(603))
        );
        assert_eq!(
            known_id(&s, &item("tv", "tt1", Some("1399"))),
            Some(Some(1399))
        );
        // An id the add-on sent that isn't a number is ignored.
        assert_eq!(known_id(&s, &item("movie", "tt1", Some("abc"))), None);
        assert_eq!(
            known_id(&s, &item("series", "tmdb:1399:1:2", None)),
            Some(Some(1399))
        );
        assert_eq!(known_id(&s, &item("movie", "tmdb:oops", None)), Some(None));
        // Never looked up: needs the network.
        assert_eq!(known_id(&s, &item("movie", "tt2", None)), None);
        s.cache_put("tmdbid|movie|tt2", "550").unwrap();
        assert_eq!(known_id(&s, &item("movie", "tt2", None)), Some(Some(550)));
        s.cache_put("tmdbid|movie|tt3", "0").unwrap();
        assert_eq!(known_id(&s, &item("movie", "tt3", None)), Some(None));
        s.cache_put("tmdbid|movie|tt4", "junk").unwrap();
        assert_eq!(
            known_id(&s, &item("movie", "tt4", None)),
            None,
            "asked again"
        );
        // The lookup is remembered per type: the same id as a series is another title.
        assert_eq!(known_id(&s, &item("series", "tt2", None)), None);
    }

    /// Answers are cached by TMDB's own id and the language, never by the add-on's id.
    #[test]
    fn answers_are_keyed_by_tmdb_id_and_language() {
        assert_eq!(
            answer_key("pt-BR", "movie", 603).as_deref(),
            Some("tmdb|pt-BR|movie|603")
        );
        assert_eq!(
            answer_key("de", "series", 1399).as_deref(),
            Some("tmdb|de|tv|1399")
        );
        assert_eq!(
            answer_key("de", "tv", 1399),
            answer_key("de", "series", 1399)
        );
        assert_eq!(answer_key("de", "channel", 1), None);
        assert_eq!(id_key(&item("movie", "tt1", None)), "tmdbid|movie|tt1");

        let s = Store::open_in_memory().unwrap();
        assert_eq!(cached_answer(&s, "pt-BR", "movie", 603), None);
        s.cache_put("tmdb|pt-BR|movie|603", "not json").unwrap();
        assert_eq!(
            cached_answer(&s, "pt-BR", "movie", 603),
            None,
            "unreadable: ask again"
        );
        let answer = Localized::default();
        s.cache_put(
            "tmdb|pt-BR|movie|603",
            &serde_json::to_string(&answer).unwrap(),
        )
        .unwrap();
        assert_eq!(cached_answer(&s, "pt-BR", "movie", 603), Some(answer));
        assert_eq!(cached_answer(&s, "es", "movie", 603), None, "per language");
    }

    /// Only the service failing counts towards giving up (network, refused token, server
    /// errors); an id TMDB doesn't have (404, 422) is that title's answer, and a success
    /// starts the count again.
    #[test]
    fn only_service_failures_count_towards_giving_up() {
        use tutio_core::Error;
        let state = AppState::for_tests(Store::open_in_memory().unwrap());
        let count = || state.tmdb_breaker.lock().unwrap().failures;
        let down = || Error::Status("https://api.themoviedb.org/3/x".into(), 503);
        assert_eq!(tally::<u32>(&state, Err(down())), None);
        assert_eq!(
            tally::<u32>(&state, Err(Error::Invalid("offline".into()))),
            None
        );
        assert_eq!(count(), 2);
        for missing in [404, 422] {
            let e = Error::Status("https://api.themoviedb.org/3/x".into(), missing);
            assert_eq!(tally::<u32>(&state, Err(e)), Some(0), "{missing}");
        }
        assert_eq!(count(), 2, "a missing title isn't the service failing");
        assert_eq!(tally(&state, Ok(7u32)), Some(7));
        assert_eq!(count(), 0);
        for _ in 0..GIVE_UP_AFTER {
            tally::<u32>(&state, Err(down()));
        }
        assert!(!state.tmdb_breaker.lock().unwrap().allows(Instant::now()));
    }

    /// An add-on sending `moviedb_id: 0` hasn't told us anything: the IMDb id is looked up as
    /// if it had sent nothing, instead of every such title sharing id 0's empty answer.
    #[test]
    fn a_tmdb_id_of_zero_is_no_id() {
        let s = Store::open_in_memory().unwrap();
        assert_eq!(known_id(&s, &item("movie", "tt1", Some("0"))), None);
        assert_eq!(known_id(&s, &item("movie", "tt1", Some(" 0 "))), None);
        assert_eq!(known_id(&s, &item("series", "tmdb:0", None)), Some(None));
    }

    /// "TMDB doesn't know this IMDb id" is remembered a while, not for the cache's month: new
    /// releases get their IMDb link on TMDB days after they show up in the catalogs.
    #[test]
    fn a_title_tmdb_did_not_know_is_looked_up_again_later() {
        assert_eq!(
            id_from_cache("550", MAX_AGE),
            Some(Some(550)),
            "ids never change"
        );
        assert_eq!(id_from_cache("0", 60), Some(None));
        assert_eq!(id_from_cache("0", UNKNOWN_MAX_AGE), Some(None));
        assert_eq!(id_from_cache("0", UNKNOWN_MAX_AGE + 1), None, "asked again");
        assert_eq!(id_from_cache("junk", 0), None);
    }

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
