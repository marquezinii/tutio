//! Browsing: home rows, catalogs, title pages, search, and the sources of a title.

use futures_lite::StreamExt;
use serde::Serialize;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager};
use tutio_core::aggregate::{self, AddonResult, CatalogRef};
use tutio_core::types::{Meta, MetaPreview, Stream, StreamSource};

use super::playback::prefs::player_prefs;
use super::{CmdResult, err};
use crate::state::Shared;
// ---- browsing -----------------------------------------------------------------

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
async fn cached_json<T, F, Fut>(
    app: &AppHandle,
    key: String,
    max_age: i64,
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
            tauri::async_runtime::spawn(async move {
                if let Ok(fresh) = fetch().await
                    && let Ok(json) = serde_json::to_string(&fresh)
                {
                    let state = app.state::<crate::state::AppState>();
                    let _ = state.store.lock().unwrap().cache_put(&key, &json);
                }
            });
        }
        return Ok(value);
    }
    let fresh = fetch().await?;
    if let Ok(json) = serde_json::to_string(&fresh) {
        let _ = state.store.lock().unwrap().cache_put(&key, &json);
    }
    Ok(fresh)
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
    cached_json(&app, key, 15 * 60, move || async move {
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

#[tauri::command]
pub async fn meta(app: AppHandle, state: Shared<'_>, kind: String, id: String) -> CmdResult<Meta> {
    let addons = state.enabled_addons().await;
    let order: Vec<&str> = addons.iter().map(|a| a.transport_url.as_str()).collect();
    // The key includes the addon order so reordering add-ons changes which metadata wins.
    let key = format!("meta|{kind}|{id}|{}", order.join(","));
    let client = state.client.clone();
    cached_json(&app, key, 6 * 3600, move || async move {
        Ok(aggregate::first_meta(&client, &addons, &kind, &id).await?)
    })
    .await
    .map_err(err)
}

/// Automatic mode: every addon's streams for `id`, ranked best-first for this person and
/// device. Links in `exclude` (already tried) are left out.
#[tauri::command]
pub async fn auto_sources(
    state: Shared<'_>,
    kind: String,
    id: String,
    exclude: Option<Vec<String>>,
) -> CmdResult<Vec<tutio_core::autopick::Candidate>> {
    use std::time::Duration;
    use tutio_core::autopick;
    let addons = state.enabled_addons().await;
    let found = autopick::gather(
        &state.client,
        &addons,
        &kind,
        &id,
        Duration::from_millis(2500),
        Duration::from_secs(12),
    )
    .await;
    let pp = player_prefs(&state);
    let (stats, language) = {
        let st = state.store.lock().unwrap();
        (
            st.source_stats().unwrap_or_default(),
            st.setting("language").ok().flatten().unwrap_or_default(),
        )
    };
    let mut prefs = autopick::Prefs::for_language(pp.quality.unwrap_or_default(), &language);
    prefs.torrents = pp.torrents.unwrap_or_default();
    prefs.max_size_gb = pp.max_size_gb.filter(|g| *g > 0.0);
    prefs.hide_low_quality = pp.hide_cam.unwrap_or(false);
    prefs.exclude_words = pp
        .exclude_words
        .unwrap_or_default()
        .split(',')
        .map(|w| w.trim().to_lowercase())
        .filter(|w| !w.is_empty())
        .collect();
    let exclude = exclude.unwrap_or_default();
    Ok(autopick::rank(&found, &stats, &prefs)
        .into_iter()
        .filter(|c| !exclude.iter().any(|e| stream_key(&c.stream) == *e))
        .take(12)
        .collect())
}

/// Stable identity of a link, so the player can tell the backend which ones it already tried.
fn stream_key(s: &Stream) -> String {
    match s.source() {
        StreamSource::Torrent {
            info_hash,
            file_idx,
        } => format!(
            "{}:{}",
            info_hash.to_lowercase(),
            file_idx.unwrap_or(u32::MAX)
        ),
        StreamSource::Magnet(m) | StreamSource::Http(m) => m.to_owned(),
        _ => String::new(),
    }
}

/// The player reports how each attempt went; this is what makes automatic mode learn.
#[tauri::command]
pub fn source_report(state: Shared<'_>, addon_url: String, ok: bool, ms: u64) -> CmdResult<()> {
    if addon_url.is_empty() {
        return Ok(());
    }
    state
        .store
        .lock()
        .unwrap()
        .record_source(&addon_url, ok, ms)
        .map_err(err)
}

#[tauri::command]
pub fn source_stats_clear(state: Shared<'_>) -> CmdResult<()> {
    state
        .store
        .lock()
        .unwrap()
        .clear_source_stats()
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
    Ok(aggregate::search(&state.client, &addons, query)
        .await
        .into_iter()
        .map(|(catalog, result)| SearchRow { catalog, result })
        .collect())
}
