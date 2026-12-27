//! The calendar of the series a profile follows (R-DESC-1): reads their title pages, from the
//! cache or the add-ons, for [`episodes`] to pick the episodes from.

use futures::StreamExt;

use crate::addon::{Addon, Resource};
use crate::aggregate;
use crate::episodes::{self, Calendar};
use crate::error::Result;
use crate::for_you::Sources;
use crate::store::FollowedSeries;
use crate::tmdb_service::TitleRef;
use crate::types::Meta;

/// Add-on requests at once: the calendar must never crowd out the page's own.
const PARALLEL: usize = 3;

/// Where a title page is cached. The key includes the add-ons that are asked for it, in order
/// (the same ones as [`aggregate::first_meta`]): reordering them changes which metadata wins.
/// One that only gives sources or subtitles changes nothing. The title page and the calendar
/// read the same entries.
pub fn title_page_key(kind: &str, id: &str, addons: &[Addon]) -> String {
    let order: Vec<&str> = (addons.iter())
        .filter(|a| a.supports(Resource::Meta, kind, id))
        .map(|a| a.transport_url.as_str())
        .collect();
    format!("meta|{kind}|{id}|{}", order.join(","))
}

/// The title a key of [`title_page_key`] is about, as the page was asked for.
pub fn title_of_page_key(key: &str) -> Option<&str> {
    key.strip_prefix("meta|")?.split('|').nth(1)
}

/// The followed series' episodes of the last week and the next month. With `retry` (the person
/// asked again), a series that couldn't be loaded a moment ago is asked for once more.
pub async fn calendar(from: Sources<'_>, profile: i64, retry: bool) -> Result<Calendar> {
    let followed = from
        .store
        .lock()
        .unwrap()
        .followed_series(profile, episodes::MAX_FOLLOWED)?;
    // A kids profile follows only titles rated for children (R-PROF-10): one saved before the
    // mark, or from another device, stays out like everywhere else.
    let followed = from
        .tmdb
        .kids_keep(from.store, profile, followed, |s| {
            TitleRef::new(&s.meta_type, &s.meta_id, None)
        })
        .await;
    let total = followed.len();
    // One no add-on describes (its own was removed) has no page to load: it isn't a failure.
    let described: Vec<FollowedSeries> = followed
        .into_iter()
        .filter(|s| from.describes(&s.meta_type, &s.meta_id))
        .collect();
    let asked = described.len();
    let pages: Vec<(FollowedSeries, Meta)> = futures::stream::iter(described)
        .map(|series| async move {
            let meta = title_page(from, &series, retry).await?;
            Some((series, meta))
        })
        .buffer_unordered(PARALLEL)
        .filter_map(|x| async move { x })
        .collect()
        .await;
    Ok(Calendar {
        followed: total,
        missing: asked - pages.len(),
        ..episodes::calendar(&pages)
    })
}

/// A series' title page: the cached one while fresh, else asked again (and cached for the title
/// page too), not at every visit when it fails (`episodes::should_ask_title_page`); an old copy
/// when the add-ons can't answer now or failed a moment ago; `None` without either.
async fn title_page(from: Sources<'_>, series: &FollowedSeries, retry: bool) -> Option<Meta> {
    let (kind, id) = (&series.meta_type, &series.meta_id);
    let key = title_page_key(kind, id, from.addons);
    let failed_key = format!("metaasked|{key}");
    let (cached, failed) = {
        let store = from.store.lock().unwrap();
        let cached = store.cache_get(&key).ok().flatten();
        (cached, store.cache_get(&failed_key).ok().flatten())
    };
    let cached =
        cached.and_then(|(json, age)| Some((serde_json::from_str::<Meta>(&json).ok()?, age)));
    if !episodes::should_ask_title_page(
        cached.as_ref().map(|(_, age)| *age),
        failed.map(|(_, age)| age),
        retry,
    ) {
        return cached.map(|(meta, _)| meta);
    }
    match aggregate::first_meta(from.client, from.addons, kind, id).await {
        Ok(meta) => {
            if let Ok(json) = serde_json::to_string(&meta) {
                let _ = from.store.lock().unwrap().cache_put(&key, &json);
            }
            Some(meta)
        }
        Err(_) => {
            // Only now, not when asking: a calendar made meanwhile would take a series still
            // on its way for one that failed, and leave it out.
            let _ = from.store.lock().unwrap().cache_put(&failed_key, "1");
            cached.map(|(meta, _)| meta)
        }
    }
}

#[cfg(test)]
mod tests;
