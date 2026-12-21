//! Browsing: home rows, catalogs, title pages, search, and the sources of a title.

use std::time::Duration;

use futures_lite::StreamExt;
use serde::Serialize;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager};
use tutio_core::Addon;
use tutio_core::aggregate::{self, AddonResult, CatalogRef};
use tutio_core::types::{Meta, MetaPreview, Stream};

use super::{CmdResult, err};
use crate::state::{AppState, Shared};
use tutio_core::tmdb_service::TitleRef;

/// A title of a list, as the kids filter asks about it.
fn title_ref(m: &MetaPreview) -> TitleRef {
    TitleRef {
        kind: m.kind.clone(),
        id: m.id.clone(),
        tmdb_id: m.moviedb_id.clone(),
    }
}

#[tauri::command]
pub async fn board(state: Shared<'_>) -> CmdResult<Vec<CatalogRef>> {
    Ok(aggregate::board_catalogs(&state.enabled_addons().await))
}

/// Catalogs for the Explore page (genre/year filters, endless scrolling).
#[tauri::command]
pub async fn discover_catalogs(state: Shared<'_>) -> CmdResult<Vec<aggregate::DiscoverCatalog>> {
    Ok(aggregate::discover_catalogs(&state.enabled_addons().await))
}

/// Settings → Data: drop cached catalogs and title pages so they are fetched fresh.
#[tauri::command]
pub fn cache_clear(state: Shared<'_>) -> CmdResult<usize> {
    state.store.lock().unwrap().cache_clear().map_err(err)
}

/// Serve the last good response at once and refresh it in the background when it is
/// older than `max_age` seconds; fetch synchronously only when nothing is cached yet.
/// This is what lets the home screen paint full rows the instant the app opens.
///
/// With a `wait`, an old copy is only served once the refresh took longer than that: a title
/// page opened weeks later shows the episode that came out today, and still opens offline.
async fn cached_json<T, F, Fut>(
    app: &AppHandle,
    key: String,
    max_age: i64,
    wait: Duration,
    fetch: F,
) -> anyhow::Result<T>
where
    T: Serialize + serde::de::DeserializeOwned + Send + 'static,
    F: FnOnce() -> Fut + Send + 'static,
    Fut: std::future::Future<Output = anyhow::Result<T>> + Send + 'static,
{
    let state = app.state::<crate::state::AppState>();
    let hit = state.store.lock().unwrap().cache_get(&key).ok().flatten();
    if let Some((json, age)) = hit
        && let Ok(value) = serde_json::from_str::<T>(&json)
    {
        if age > max_age {
            let app = app.clone();
            // The task saves the answer itself: past the wait it keeps running on its own.
            let refresh = tauri::async_runtime::spawn(async move {
                let fresh = fetch().await.ok()?;
                if let Ok(json) = serde_json::to_string(&fresh) {
                    let state = app.state::<crate::state::AppState>();
                    let _ = state.store.lock().unwrap().cache_put(&key, &json);
                }
                Some(fresh)
            });
            if !wait.is_zero()
                && let Ok(Ok(Some(fresh))) = tokio::time::timeout(wait, refresh).await
            {
                return Ok(fresh);
            }
        }
        return Ok(value);
    }
    let fresh = fetch().await?;
    if let Ok(json) = serde_json::to_string(&fresh) {
        let _ = state.store.lock().unwrap().cache_put(&key, &json);
    }
    Ok(fresh)
}

/// One page of a catalog for Discover: the titles shown, and how many the add-on sent (the next
/// page's `skip` counts those, also the ones a kids profile doesn't see).
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogPage {
    pub items: Vec<MetaPreview>,
    pub sent: usize,
}

#[tauri::command]
pub async fn catalog(
    app: AppHandle,
    state: Shared<'_>,
    transport_url: String,
    kind: String,
    id: String,
    skip: Option<u32>,
    genre: Option<String>,
) -> CmdResult<Vec<MetaPreview>> {
    let list = addon_catalog(&app, &state, transport_url, kind, id, skip, genre).await?;
    // A kids profile sees only what is rated for children (R-PROF-10).
    Ok(state.kids_keep(list, title_ref).await)
}

/// [`catalog`] with the count Discover pages by.
#[tauri::command]
pub async fn catalog_page(
    app: AppHandle,
    state: Shared<'_>,
    transport_url: String,
    kind: String,
    id: String,
    skip: Option<u32>,
    genre: Option<String>,
) -> CmdResult<CatalogPage> {
    let list = addon_catalog(&app, &state, transport_url, kind, id, skip, genre).await?;
    let sent = list.len();
    Ok(CatalogPage {
        items: state.kids_keep(list, title_ref).await,
        sent,
    })
}

/// A catalog page as the add-on sent it (cached a quarter of an hour).
async fn addon_catalog(
    app: &AppHandle,
    state: &AppState,
    transport_url: String,
    kind: String,
    id: String,
    skip: Option<u32>,
    genre: Option<String>,
) -> CmdResult<Vec<MetaPreview>> {
    let addon = state
        .addons
        .read()
        .await
        .iter()
        .find(|a| a.transport_url == transport_url)
        .cloned()
        .ok_or("addon is not installed")?;
    let skip = skip.filter(|s| *s > 0);
    let key = format!(
        "catalog|{transport_url}|{kind}|{id}|{}|{}",
        skip.unwrap_or(0),
        genre.as_deref().unwrap_or("")
    );
    let client = state.client.clone();
    // Rows paint from the cache at once; a slightly old list does no harm.
    cached_json(app, key, 15 * 60, Duration::ZERO, move || async move {
        let skip = skip.map(|s| s.to_string());
        let mut extra: Vec<(&str, &str)> = Vec::new();
        if let Some(g) = genre.as_deref() {
            extra.push(("genre", g));
        }
        if let Some(s) = skip.as_deref() {
            extra.push(("skip", s));
        }
        Ok(client.catalog(&addon, &kind, &id, &extra).await?)
    })
    .await
    .map_err(err)
}

/// Where a title page is cached. The key includes the add-on order, so reordering add-ons
/// changes which metadata wins. The calendar reads the same entries.
pub(super) fn meta_key(kind: &str, id: &str, addons: &[Addon]) -> String {
    let order: Vec<&str> = addons.iter().map(|a| a.transport_url.as_str()).collect();
    format!("meta|{kind}|{id}|{}", order.join(","))
}

#[tauri::command]
pub async fn meta(app: AppHandle, state: Shared<'_>, kind: String, id: String) -> CmdResult<Meta> {
    // A title page opened directly (a link, Continue watching) is checked too.
    state.check_kids_title(&kind, &id).await?;
    let addons = state.enabled_addons().await;
    let key = meta_key(&kind, &id, &addons);
    let client = state.client.clone();
    // An old title page can miss new episodes: give the refresh a moment before falling back.
    let wait = Duration::from_millis(2500);
    cached_json(&app, key, 6 * 3600, wait, move || async move {
        Ok(aggregate::first_meta(&client, &addons, &kind, &id).await?)
    })
    .await
    .map_err(err)
}

/// Streams arrive on `on_result` addon by addon, so fast addons show up immediately.
#[tauri::command]
pub async fn streams(
    state: Shared<'_>,
    kind: String,
    id: String,
    on_result: Channel<AddonResult<Vec<Stream>>>,
) -> CmdResult<usize> {
    state.check_kids_title(&kind, &id).await?;
    let addons = state.enabled_addons().await;
    let mut results = std::pin::pin!(aggregate::streams_from_all(
        &state.client,
        &addons,
        &kind,
        &id
    ));
    let mut count = 0;
    while let Some(result) = results.next().await {
        count += 1;
        on_result.send(result).map_err(err)?;
    }
    Ok(count)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchRow {
    catalog: CatalogRef,
    result: AddonResult<Vec<MetaPreview>>,
}

#[tauri::command]
pub async fn search(state: Shared<'_>, query: String) -> CmdResult<Vec<SearchRow>> {
    let query = query.trim();
    if query.is_empty() {
        return Ok(Vec::new());
    }
    let addons = state.enabled_addons().await;
    let mut rows = Vec::new();
    for (catalog, mut result) in aggregate::search(&state.client, &addons, query).await {
        if let aggregate::Outcome::Ok { data } = &mut result.outcome {
            *data = state.kids_keep(std::mem::take(data), title_ref).await;
        }
        rows.push(SearchRow { catalog, result });
    }
    Ok(rows)
}
