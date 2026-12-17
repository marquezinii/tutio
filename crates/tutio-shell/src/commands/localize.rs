//! Titles, synopses, posters and logos in the app's language (TMDB), for what is on screen.
//!
//! The UI asks in batches for the cards it shows and lays the answers over the add-on's data
//! when drawing: what is stored and synced (library, progress, seen marks) keeps the add-on's
//! own names, so another device in another language never gets these.

use futures::StreamExt;
use serde::Deserialize;
use tutio_core::tmdb::{Lang, Localized, Tmdb};

use super::CmdResult;
use crate::state::Shared;

/// Answers are kept a month (the cache's own limit): official titles and art rarely change.
const MAX_AGE: i64 = 30 * 24 * 3600;
/// Requests to TMDB at once, across every batch.
pub const PARALLEL: usize = 6;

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
            let hit = store.cache_get(&answer_key(&locale, item)).ok().flatten();
            match hit.and_then(|(json, age)| (age <= MAX_AGE).then_some(json)) {
                Some(json) => answers[i] = serde_json::from_str(&json).ok(),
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
            let (tmdb, lang, item) = (&tmdb, &lang, &items[i]);
            async move {
                let _turn = state.tmdb_gate.acquire().await.ok()?;
                Some((i, ask(state, tmdb, lang, item).await))
            }
        })
        .buffer_unordered(PARALLEL)
        .filter_map(|x| async move { x })
        .collect()
        .await;
    let store = state.store.lock().unwrap();
    for (i, answer) in fetched {
        if let Some(found) = &answer
            && let Ok(json) = serde_json::to_string(found)
        {
            let _ = store.cache_put(&answer_key(&locale, &items[i]), &json);
        }
        answers[i] = answer;
    }
    Ok(answers)
}

fn answer_key(locale: &str, item: &LocalizeItem) -> String {
    format!("tmdb|{locale}|{}|{}", item.kind, item.id)
}

/// TMDB's id for an item: sent along, `tmdb:123`, or looked up from an IMDb id (kept, since
/// it never changes; `0` remembers that TMDB doesn't know the title).
async fn tmdb_id(
    state: &crate::state::AppState,
    tmdb: &Tmdb,
    item: &LocalizeItem,
) -> Option<Option<u64>> {
    if let Some(id) = item.tmdb_id.as_deref().and_then(|s| s.trim().parse().ok()) {
        return Some(Some(id));
    }
    if let Some(id) = item.id.strip_prefix("tmdb:") {
        return Some(id.split(':').next()?.parse().ok());
    }
    let key = format!("tmdbid|{}|{}", item.kind, item.id);
    let cached = state.store.lock().unwrap().cache_get(&key).ok().flatten();
    if let Some((v, _)) = cached
        && let Ok(id) = v.parse::<u64>()
    {
        return Some((id != 0).then_some(id));
    }
    let found = tmdb.find(&item.kind, &item.id).await.ok()?;
    let _ = state
        .store
        .lock()
        .unwrap()
        .cache_put(&key, &found.unwrap_or(0).to_string());
    Some(found)
}

async fn ask(
    state: &crate::state::AppState,
    tmdb: &Tmdb,
    lang: &Lang,
    item: &LocalizeItem,
) -> Option<Localized> {
    match tmdb_id(state, tmdb, item).await? {
        Some(id) => tmdb.localize(&item.kind, id, lang).await.ok(),
        // Unknown to TMDB: nothing to change, and nothing to ask again for a month.
        None => Some(Localized::default()),
    }
}
