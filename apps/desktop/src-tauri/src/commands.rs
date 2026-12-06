//! Tauri commands exposed to the UI. Errors cross the IPC boundary as strings.

use std::fmt::Display;

use futures_lite::StreamExt;
use serde::{Deserialize, Serialize};
use tauri::AppHandle;
use tauri::ipc::Channel;
use tutio_core::Addon;
use tutio_core::aggregate::{self, AddonResult, CatalogRef};
use tutio_core::store::{LibraryItem, Progress};
use tutio_core::types::{Meta, MetaPreview, Stream, StreamSource};
use tutio_stream::TorrentSource;

use crate::state::Shared;

type CmdResult<T> = Result<T, String>;

fn err(e: impl Display) -> String {
    format!("{e:#}")
}

// ---- addons -----------------------------------------------------------------

#[tauri::command]
pub async fn addons_list(state: Shared<'_>) -> CmdResult<Vec<Addon>> {
    Ok(state.addons.read().await.clone())
}

#[tauri::command]
pub async fn addon_install(state: Shared<'_>, url: String) -> CmdResult<Addon> {
    state.install_addon(&url).await.map_err(err)
}

#[tauri::command]
pub async fn addon_remove(state: Shared<'_>, transport_url: String) -> CmdResult<()> {
    state
        .store
        .lock()
        .unwrap()
        .remove_addon(&transport_url)
        .map_err(err)?;
    state
        .addons
        .write()
        .await
        .retain(|a| a.transport_url != transport_url);
    Ok(())
}

// ---- browsing -----------------------------------------------------------------

#[tauri::command]
pub async fn board(state: Shared<'_>) -> CmdResult<Vec<CatalogRef>> {
    Ok(aggregate::board_catalogs(&state.addons.read().await))
}

#[tauri::command]
pub async fn catalog(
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
    let skip = skip.filter(|s| *s > 0).map(|s| s.to_string());
    let mut extra: Vec<(&str, &str)> = Vec::new();
    if let Some(g) = genre.as_deref() {
        extra.push(("genre", g));
    }
    if let Some(s) = skip.as_deref() {
        extra.push(("skip", s));
    }
    state
        .client
        .catalog(&addon, &kind, &id, &extra)
        .await
        .map_err(err)
}

#[tauri::command]
pub async fn meta(state: Shared<'_>, kind: String, id: String) -> CmdResult<Meta> {
    let addons = state.addons.read().await.clone();
    aggregate::first_meta(&state.client, &addons, &kind, &id)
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
    let addons = state.addons.read().await.clone();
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
    let addons = state.addons.read().await.clone();
    Ok(aggregate::search(&state.client, &addons, query)
        .await
        .into_iter()
        .map(|(catalog, result)| SearchRow { catalog, result })
        .collect())
}

// ---- library & progress -------------------------------------------------------

#[tauri::command]
pub fn continue_watching(state: Shared<'_>) -> CmdResult<Vec<Progress>> {
    state
        .store
        .lock()
        .unwrap()
        .continue_watching(20)
        .map_err(err)
}

#[tauri::command]
pub fn progress_get(state: Shared<'_>, video_id: String) -> CmdResult<Option<Progress>> {
    state.store.lock().unwrap().progress(&video_id).map_err(err)
}

#[tauri::command]
pub fn progress_save(state: Shared<'_>, progress: Progress) -> CmdResult<()> {
    state
        .store
        .lock()
        .unwrap()
        .save_progress(&progress)
        .map_err(err)
}

#[tauri::command]
pub fn library_list(state: Shared<'_>) -> CmdResult<Vec<LibraryItem>> {
    state.store.lock().unwrap().library().map_err(err)
}

#[tauri::command]
pub fn library_add(
    state: Shared<'_>,
    meta_id: String,
    meta_type: String,
    name: String,
    poster: Option<String>,
) -> CmdResult<()> {
    state
        .store
        .lock()
        .unwrap()
        .add_to_library(&meta_id, &meta_type, &name, poster.as_deref())
        .map_err(err)
}

#[tauri::command]
pub fn library_remove(state: Shared<'_>, meta_id: String) -> CmdResult<()> {
    state
        .store
        .lock()
        .unwrap()
        .remove_from_library(&meta_id)
        .map_err(err)
}

// ---- playback -----------------------------------------------------------------

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayRequest {
    stream: Stream,
    resume_at: Option<f64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaybackInfo {
    url: String,
    info_hash: Option<String>,
    file_name: Option<String>,
}

async fn release_torrent(state: &Shared<'_>) {
    let previous = state.active_torrent.lock().unwrap().take();
    if let (Some(hash), Some(engine)) = (previous, state.engine.get())
        && let Err(e) = engine.close(&hash).await
    {
        tracing::warn!(error = %e, "closing torrent failed");
    }
}

/// mpv expects `Key: Value` pairs, comma separated.
fn header_fields(stream: &Stream) -> String {
    stream
        .behavior_hints
        .proxy_headers
        .as_ref()
        .and_then(|h| h.get("request"))
        .and_then(|r| r.as_object())
        .map(|headers| {
            headers
                .iter()
                .filter_map(|(k, v)| {
                    v.as_str()
                        .map(|v| format!("{k}: {}", v.replace(',', "\\,")))
                })
                .collect::<Vec<_>>()
                .join(",")
        })
        .unwrap_or_default()
}

#[tauri::command]
pub async fn play(
    app: AppHandle,
    state: Shared<'_>,
    request: PlayRequest,
) -> CmdResult<PlaybackInfo> {
    release_torrent(&state).await;
    let stream = &request.stream;

    let (url, info_hash, file_name) = match stream.source() {
        StreamSource::Http(url) => (url.to_owned(), None, stream.behavior_hints.filename.clone()),
        StreamSource::Torrent {
            info_hash,
            file_idx,
        } => {
            let source = TorrentSource::InfoHash {
                info_hash: info_hash.to_owned(),
                file_idx,
                sources: stream.sources.clone(),
            };
            let opened = state
                .engine()
                .await
                .map_err(err)?
                .open(&source)
                .await
                .map_err(err)?;
            (opened.url, Some(opened.info_hash), Some(opened.file_name))
        }
        StreamSource::Magnet(magnet) => {
            let source = TorrentSource::Magnet(magnet.to_owned());
            let opened = state
                .engine()
                .await
                .map_err(err)?
                .open(&source)
                .await
                .map_err(err)?;
            (opened.url, Some(opened.info_hash), Some(opened.file_name))
        }
        StreamSource::YouTube(_) => return Err("YouTube streams are not supported yet".into()),
        StreamSource::External(url) => return Err(format!("external link: {url}")),
        StreamSource::Unsupported => return Err("this stream has no playable source".into()),
    };
    *state.active_torrent.lock().unwrap() = info_hash.clone();

    let player = state.player(&app).map_err(err)?;
    player
        .set_property("http-header-fields", &header_fields(stream))
        .map_err(err)?;
    player.load(&url, request.resume_at).map_err(err)?;
    for sub in &stream.subtitles {
        let _ = player.command(&["sub-add", &sub.url, "auto", &sub.lang, &sub.lang]);
    }
    Ok(PlaybackInfo {
        url,
        info_hash,
        file_name,
    })
}

#[tauri::command]
pub fn player_command(app: AppHandle, state: Shared<'_>, args: Vec<String>) -> CmdResult<()> {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    state.player(&app).map_err(err)?.command(&args).map_err(err)
}

#[tauri::command]
pub fn player_set(app: AppHandle, state: Shared<'_>, name: String, value: String) -> CmdResult<()> {
    state
        .player(&app)
        .map_err(err)?
        .set_property(&name, &value)
        .map_err(err)
}

#[tauri::command]
pub async fn player_stop(state: Shared<'_>) -> CmdResult<()> {
    let player = state.player.lock().unwrap().clone();
    if let Some(player) = player {
        player.command(&["stop"]).map_err(err)?;
    }
    release_torrent(&state).await;
    Ok(())
}

#[tauri::command]
pub fn torrent_stats(state: Shared<'_>) -> Option<serde_json::Value> {
    let hash = state.active_torrent.lock().unwrap().clone()?;
    state.engine.get()?.stats(&hash)
}
