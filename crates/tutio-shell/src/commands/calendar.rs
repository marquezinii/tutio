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
use crate::tmdb_gate::TitleRef;

/// Add-on requests at once: the calendar must never crowd out the page's own.
const PARALLEL: usize = 3;
/// A cached title page younger than this is used as it is: at most one request per series
/// every twelve hours, whichever screen asks.
const FRESH_SECS: i64 = 12 * 3600;
/// After an ask (answered or not), the same series isn't asked again for this long: an add-on
/// that is asleep, or a device offline, isn't asked again on every visit to Home.
const RETRY_SECS: i64 = 3600;

/// Whether to ask the add-ons for a series' title page: none cached or older than
/// [`FRESH_SECS`], and the last ask (if any) older than [`RETRY_SECS`]. Ages in seconds.
fn should_ask(page_age: Option<i64>, last_ask_age: Option<i64>) -> bool {
    page_age.is_none_or(|age| age > FRESH_SECS) && last_ask_age.is_none_or(|age| age > RETRY_SECS)
}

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
/// title page too), at most once an hour; an old copy when the add-ons can't answer now or
/// were asked a moment ago; `None` without either.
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
    if !should_ask(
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A fresh page is used as it is; an old or missing one is asked for, but not again within
    /// the hour after an ask, answered or not (an add-on asleep isn't asked on every visit).
    #[test]
    fn a_series_is_asked_for_at_most_once_an_hour() {
        assert!(!should_ask(Some(60), None));
        assert!(!should_ask(Some(FRESH_SECS), Some(10 * RETRY_SECS)));
        assert!(should_ask(Some(FRESH_SECS + 1), None));
        assert!(should_ask(None, None));
        assert!(should_ask(None, Some(RETRY_SECS + 1)));
        assert!(!should_ask(None, Some(60)), "asked a minute ago and failed");
        assert!(!should_ask(Some(FRESH_SECS + 1), Some(RETRY_SECS)));
    }
}
