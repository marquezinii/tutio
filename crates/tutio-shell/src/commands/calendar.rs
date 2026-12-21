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
use tutio_core::tmdb_service::TitleRef;

/// Add-on requests at once: the calendar must never crowd out the page's own.
const PARALLEL: usize = 3;
#[tauri::command]
pub async fn calendar(state: Shared<'_>) -> CmdResult<Calendar> {
    let profile = state.profile();
    let followed = state
        .store
        .lock()
        .unwrap()
        .followed_series(profile, episodes::MAX_FOLLOWED)
        .map_err(err)?;
    // A kids profile follows only titles rated for children (R-PROF-10): one saved before the
    // mark, or from another device, stays out like everywhere else.
    let followed = state
        .kids_keep(followed, |s| TitleRef {
            kind: s.meta_type.clone(),
            id: s.meta_id.clone(),
            tmdb_id: None,
        })
        .await;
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
/// title page too), at most once an hour (`episodes::should_ask_title_page`); an old copy
/// when the add-ons can't answer now or were asked a moment ago; `None` without either.
async fn title_page(state: &AppState, addons: &[Addon], series: &FollowedSeries) -> Option<Meta> {
    let key = meta_key(&series.meta_type, &series.meta_id, addons);
    let asked_key = format!("metaasked|{key}");
    let (cached, asked) = {
        let store = state.store.lock().unwrap();
        let cached = store.cache_get(&key).ok().flatten();
        (cached, store.cache_get(&asked_key).ok().flatten())
    };
    let cached =
        cached.and_then(|(json, age)| Some((serde_json::from_str::<Meta>(&json).ok()?, age)));
    if !episodes::should_ask_title_page(
        cached.as_ref().map(|(_, age)| *age),
        asked.map(|(_, age)| age),
    ) {
        return cached.map(|(meta, _)| meta);
    }
    let _ = state.store.lock().unwrap().cache_put(&asked_key, "1");
    match aggregate::first_meta(&state.client, addons, &series.meta_type, &series.meta_id).await {
        Ok(meta) => {
            if let Ok(json) = serde_json::to_string(&meta) {
                let _ = state.store.lock().unwrap().cache_put(&key, &json);
            }
            Some(meta)
        }
        Err(_) => cached.map(|(meta, _)| meta),
    }
}
