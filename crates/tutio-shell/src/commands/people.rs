//! A person's page (cast and directors, R-DESC-3): found by name on the title's TMDB credits,
//! their filmography kept to the titles TMDB knows an IMDb id for (the add-ons' ids).
//!
//! The rules (who matches a name, which titles count, which biography) are the core's
//! (`tutio_core::tmdb::find_person`, `pick_person`); this asks TMDB through the same gate and
//! breaker as the localized titles, and caches each answer.

use std::time::Instant;

use futures::StreamExt;
use tutio_core::tmdb::{self, CreditCandidate, Lang, Person, PersonCredit, Tmdb};

use super::CmdResult;
use super::localize::LocalizeItem;
use crate::state::{AppState, Shared};
use crate::tmdb_gate::PARALLEL;
use crate::tmdb_gate::{TitleRef, UNKNOWN_MAX_AGE, resolve_id, tally};

/// A person's page is kept a week (a new role shows up within that).
const PERSON_MAX_AGE: i64 = 7 * 24 * 3600;
/// Who a name is on a title is kept a month (the cache's own limit).
const NAME_MAX_AGE: i64 = 30 * 24 * 3600;

/// `name`'s page, as credited on `title`, in `locale` (the biography; titles are localized card
/// by card). `None` when TMDB can't be asked now (no token, offline, resting) or doesn't know
/// the person. The interface offers it only with "Titles and posters in your language" on.
#[tauri::command]
pub async fn person(
    state: Shared<'_>,
    name: String,
    title: LocalizeItem,
    locale: String,
) -> CmdResult<Option<Person>> {
    let Some(tmdb) = state.tmdb.clone() else {
        return Ok(None);
    };
    let state = &*state;
    let lang = Lang::from_locale(&locale);
    let Some(id) = person_id(state, &tmdb, &name, &title).await else {
        return Ok(None);
    };
    let tag = if lang.is_some() {
        locale.as_str()
    } else {
        "en"
    };
    let key = format!("person|{id}|{tag}");
    let cached = state.store.lock().unwrap().cache_get(&key).ok().flatten();
    if let Some((json, age)) = cached
        && age <= PERSON_MAX_AGE
        && let Ok(found) = serde_json::from_str(&json)
    {
        return Ok(Some(for_profile(state, found).await));
    }
    let details = {
        let _turn = state.tmdb_gate.acquire().await.ok();
        if !breaker_allows(state) {
            return Ok(None);
        }
        tally(state, tmdb.person(id).await)
    };
    let Some(details) = details else {
        return Ok(None);
    };
    let (mut person, candidates) = tmdb::pick_person(&details, lang.as_ref());
    let looked_up: Vec<Option<Option<PersonCredit>>> = futures::stream::iter(candidates)
        .map(|c| with_imdb(state, &tmdb, c))
        .buffered(PARALLEL)
        .collect()
        .await;
    // A lookup that couldn't be made leaves that title out for now: the page isn't kept, so
    // the next visit asks again.
    let complete = looked_up.iter().all(Option::is_some);
    person.credits = looked_up.into_iter().flatten().flatten().collect();
    if complete && let Ok(json) = serde_json::to_string(&person) {
        let _ = state.store.lock().unwrap().cache_put(&key, &json);
    }
    Ok(Some(for_profile(state, person).await))
}

/// The page as the active profile may see it: a kids profile keeps only the filmography's
/// titles rated for children (R-PROF-10), like every other list of titles. The cache keeps the
/// whole page, so the filter follows whoever is watching.
async fn for_profile(state: &AppState, mut person: Person) -> Person {
    person.credits = state
        .kids_keep(std::mem::take(&mut person.credits), |c| TitleRef {
            kind: c.kind.clone(),
            id: c.id.clone(),
            tmdb_id: Some(c.tmdb_id.to_string()),
        })
        .await;
    person
}

fn breaker_allows(state: &AppState) -> bool {
    state.tmdb_breaker.lock().unwrap().allows(Instant::now())
}

/// TMDB's id for `name`: on the title's credits (its cast, then its crew), else the best known
/// person with exactly that name. Remembered per title and name (0: nobody found).
async fn person_id(state: &AppState, tmdb: &Tmdb, name: &str, title: &LocalizeItem) -> Option<u64> {
    let folded = tmdb::same_name_key(name);
    if folded.is_empty() {
        return None;
    }
    let key = format!("personid|{}|{}|{folded}", title.kind, title.id);
    let cached = state.store.lock().unwrap().cache_get(&key).ok().flatten();
    if let Some((value, age)) = cached
        && let Ok(id) = value.parse::<u64>()
        && (id != 0 && age <= NAME_MAX_AGE || age <= UNKNOWN_MAX_AGE)
    {
        return (id != 0).then_some(id);
    }
    let _turn = state.tmdb_gate.acquire().await.ok();
    if !breaker_allows(state) {
        return None;
    }
    let on_title = match resolve_id(state, tmdb, title).await? {
        Some(tid) => tmdb::find_person(&tally(state, tmdb.credits(&title.kind, tid).await)?, name),
        None => None,
    };
    let found = match on_title {
        Some(id) => Some(id),
        None => tally(state, tmdb.search_person(name).await)?,
    };
    let _ = state
        .store
        .lock()
        .unwrap()
        .cache_put(&key, &found.unwrap_or(0).to_string());
    found
}

/// The candidate with its IMDb id: `Some(None)` when TMDB has none (left out of the page),
/// `None` when TMDB couldn't be asked. Ids are kept (they never change); "none" for a while.
async fn with_imdb(
    state: &AppState,
    tmdb: &Tmdb,
    c: CreditCandidate,
) -> Option<Option<PersonCredit>> {
    let key = format!("imdbid|{}|{}", c.media, c.tmdb_id);
    let cached = state.store.lock().unwrap().cache_get(&key).ok().flatten();
    let known = match cached {
        Some((v, _)) if !v.is_empty() => Some(Some(v)),
        Some((_, age)) if age <= UNKNOWN_MAX_AGE => Some(None),
        _ => None,
    };
    let imdb = match known {
        Some(id) => id,
        None => {
            let _turn = state.tmdb_gate.acquire().await.ok()?;
            if !breaker_allows(state) {
                return None;
            }
            let found = tally(state, tmdb.imdb_of(c.media, c.tmdb_id).await)?;
            let store = state.store.lock().unwrap();
            let _ = store.cache_put(&key, found.as_deref().unwrap_or(""));
            // The localized titles find this card's TMDB id without asking again.
            if let Some(imdb) = &found {
                let kind = if c.media == "tv" { "series" } else { "movie" };
                let _ = store.cache_put(&format!("tmdbid|{kind}|{imdb}"), &c.tmdb_id.to_string());
            }
            found
        }
    };
    Some(imdb.map(|id| c.with_imdb(id)))
}
