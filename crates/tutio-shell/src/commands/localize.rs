//! Titles, synopses, posters and logos in the app's language (TMDB), for what is on screen.
//!
//! The UI asks in batches for the cards it shows and lays the answers over the add-on's data
//! when drawing: what is stored and synced (library, progress, seen marks) keeps the add-on's
//! own names, so another device in another language never gets these.
//!
//! Answers are cached by TMDB's own id (`tmdb|pt-BR|movie|771`), never by the add-on's: an
//! add-on that sends a wrong TMDB id for an IMDb id only mislabels its own card, it can't
//! change what another add-on's card for that IMDb id shows.

use std::sync::atomic::Ordering;

use futures::StreamExt;
use serde::Deserialize;
use tutio_core::Store;
use tutio_core::tmdb::{self, Lang, Localized, Tmdb};

use super::CmdResult;
use crate::state::{AppState, Shared};

/// Answers are kept a month (the cache's own limit): official titles and art rarely change.
const MAX_AGE: i64 = 30 * 24 * 3600;
/// Requests to TMDB at once, across every batch.
pub const PARALLEL: usize = 6;
/// Failures in a row after which TMDB isn't asked again until the app restarts (offline, the
/// token revoked): every card would otherwise wait on its own timeout.
const GIVE_UP_AFTER: u32 = 4;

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
/// (kept, it never changes; `0` remembers that TMDB doesn't know the title). `Some(None)`: no
/// TMDB title; `None`: needs a lookup.
fn known_id(store: &Store, item: &LocalizeItem) -> Option<Option<u64>> {
    if tmdb::media(&item.kind).is_none() {
        return Some(None);
    }
    if let Some(id) = item.tmdb_id.as_deref().and_then(|s| s.trim().parse().ok()) {
        return Some(Some(id));
    }
    if let Some(rest) = item.id.strip_prefix("tmdb:") {
        return Some(rest.split(':').next().and_then(|n| n.parse().ok()));
    }
    let (v, _) = store.cache_get(&id_key(item)).ok()??;
    let id = v.parse::<u64>().ok()?;
    Some((id != 0).then_some(id))
}

/// Counts a TMDB answer: failures in a row stop the asking for this run. Only the service
/// failing counts (network, refused token, rate limit, server errors). An id TMDB doesn't have
/// (404, 422: an add-on may send a wrong one) is that title's answer, "nothing in this
/// language", so one add-on can't switch the feature off for everybody's cards.
fn tally<T: Default>(state: &AppState, r: tutio_core::Result<T>) -> Option<T> {
    match r {
        Ok(v) => {
            state.tmdb_failures.store(0, Ordering::Relaxed);
            Some(v)
        }
        Err(tutio_core::Error::Status(_, 404 | 422)) => Some(T::default()),
        Err(e) => {
            let n = state.tmdb_failures.fetch_add(1, Ordering::Relaxed) + 1;
            if n == GIVE_UP_AFTER {
                tracing::warn!(error = %e, "TMDB keeps failing: titles stay as the add-ons send them");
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
    if state.tmdb_failures.load(Ordering::Relaxed) >= GIVE_UP_AFTER {
        return None;
    }
    let known = known_id(&state.store.lock().unwrap(), item);
    let id = match known {
        Some(id) => id,
        None => {
            let found = tally(state, tmdb.find(&item.kind, &item.id).await)?;
            let _ = state
                .store
                .lock()
                .unwrap()
                .cache_put(&id_key(item), &found.unwrap_or(0).to_string());
            found
        }
    };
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
        let count = || state.tmdb_failures.load(Ordering::Relaxed);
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
        for _ in 0..GIVE_UP_AFTER + 2 {
            tally::<u32>(&state, Err(down()));
        }
        assert_eq!(count(), GIVE_UP_AFTER + 2);
    }
}
