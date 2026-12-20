//! The calendar of the followed series' episodes (R-DESC-1): the core picks the episodes, this
//! reads the title pages they come from.

use futures::StreamExt;
use tutio_core::episodes::{self, Calendar};
use tutio_core::store::FollowedSeries;
use tutio_core::types::Meta;
use tutio_core::{Addon, aggregate};

use super::browse::meta_key;
use super::{CmdResult, err};
use crate::state::{AppState, Shared};

/// Add-on requests at once: the calendar must never crowd out the page's own.
const PARALLEL: usize = 3;
/// A cached title page younger than this is used as it is: at most one request per series
/// every twelve hours, whichever screen asks.
const FRESH_SECS: i64 = 12 * 3600;

#[tauri::command]
pub async fn calendar(state: Shared<'_>) -> CmdResult<Calendar> {
    let profile = state.profile();
    let followed = state
        .store
        .lock()
        .unwrap()
        .followed_series(profile, episodes::MAX_FOLLOWED)
        .map_err(err)?;
    let addons = state.enabled_addons().await;
    let (state, addons) = (&*state, &addons);
    let pages: Vec<(FollowedSeries, Meta)> = futures::stream::iter(followed)
        .map(|series| async move {
            let meta = title_page(state, addons, &series).await?;
            Some((series, meta))
        })
        .buffer_unordered(PARALLEL)
        .filter_map(|x| async move { x })
        .collect()
        .await;
    Ok(episodes::calendar(&pages))
}

/// A series' title page: the cached one while fresh, else asked again (and cached for the
/// title page too); an old copy when the add-ons can't answer now; `None` without either.
async fn title_page(state: &AppState, addons: &[Addon], series: &FollowedSeries) -> Option<Meta> {
    let key = meta_key(&series.meta_type, &series.meta_id, addons);
    let cached = state.store.lock().unwrap().cache_get(&key).ok().flatten();
    let cached =
        cached.and_then(|(json, age)| Some((serde_json::from_str::<Meta>(&json).ok()?, age)));
    let stale = match cached {
        Some((meta, age)) if age <= FRESH_SECS => return Some(meta),
        other => other.map(|(meta, _)| meta),
    };
    match aggregate::first_meta(&state.client, addons, &series.meta_type, &series.meta_id).await {
        Ok(meta) => {
            if let Ok(json) = serde_json::to_string(&meta) {
                let _ = state.store.lock().unwrap().cache_put(&key, &json);
            }
            Some(meta)
        }
        Err(_) => stale,
    }
}
