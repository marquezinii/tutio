//! Starting and stopping a title (torrent or web link) and the player controls the page uses.

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};
use tutio_core::types::{Stream, StreamSource};
use tutio_stream::{FileHint, TorrentSource};

use super::guards::{allowed_command, allowed_property, web_url};
use super::prefs::apply_player_prefs;
use super::subtitles::{add_addon_subtitles, wait_until_loaded};
use crate::commands::sync::spawn_sync;
use crate::commands::{CmdResult, err};
use crate::state::Shared;
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayRequest {
    stream: Stream,
    resume_at: Option<f64>,
    /// Content type and video id, so subtitle addons (OpenSubtitles…) can be asked too.
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    video_id: Option<String>,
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
    if let (Some(hash), Some(engine)) = (previous, state.running_engine())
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
    use std::sync::atomic::Ordering;
    let generation = state.play_gen.fetch_add(1, Ordering::SeqCst) + 1;
    let stream = &request.stream;
    // Season packs: which file is this episode. The torrent playing now stays open until the
    // new one is ready, so the next episode of the same pack carries on with the same torrent.
    let hint = FileHint {
        name: stream.behavior_hints.filename.clone(),
        episode: request.video_id.as_deref().and_then(season_episode),
    };

    let (url, info_hash, file_name) = match stream.source() {
        StreamSource::Http(url) if web_url(url) => {
            (url.to_owned(), None, stream.behavior_hints.filename.clone())
        }
        StreamSource::Http(_) => return Err("no_playable_source".into()),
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
                .open(&source, &hint)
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
                .open(&source, &hint)
                .await
                .map_err(err)?;
            (opened.url, Some(opened.info_hash), Some(opened.file_name))
        }
        StreamSource::YouTube(_) => return Err("youtube_unsupported".into()),
        StreamSource::External(url) => return Err(format!("external link: {url}")),
        StreamSource::Unsupported => return Err("no_playable_source".into()),
    };
    // Checked and swapped under one lock, so a stop arriving meanwhile either cancels this
    // attempt or releases what it opened.
    let (to_close, cancelled) = {
        let mut active = state.active_torrent.lock().unwrap();
        if state.play_gen.load(Ordering::SeqCst) != generation {
            // The player moved on while this source was connecting (skipped or stopped).
            (info_hash.clone(), true)
        } else {
            (std::mem::replace(&mut *active, info_hash.clone()), false)
        }
    };
    // Each open is matched by one close; the engine deletes a torrent nobody holds.
    if let (Some(hash), Some(engine)) = (to_close, state.running_engine())
        && let Err(e) = engine.close(&hash).await
    {
        tracing::warn!(error = %e, "closing torrent failed");
    }
    if cancelled {
        return Err("cancelled".into());
    }

    let player = state.player(&app).map_err(err)?;
    // The file's name (or what the add-on calls the link) tells a local dub apart.
    let name = file_name
        .clone()
        .or_else(|| stream.behavior_hints.filename.clone())
        .or_else(|| {
            let parts: Vec<&str> = [stream.name.as_deref(), stream.title.as_deref()]
                .into_iter()
                .flatten()
                .collect();
            (!parts.is_empty()).then(|| parts.join(" "))
        });
    apply_player_prefs(&state, &player, name.as_deref());
    {
        // Still the current attempt? Checked together with the load, under the lock a stop
        // also takes, so a stop can't land in between and leave this video playing after it.
        // (A newer play swaps in its own torrent and releases this one.)
        let _turn = state.play_lock.lock().unwrap();
        if state.play_gen.load(Ordering::SeqCst) != generation {
            return Err("cancelled".into());
        }
        // The add-on's headers (often a debrid key) go with this file only. Set under the
        // lock: other add-ons' subtitles clear them under it too (see add_addon_subtitles).
        player
            .set_property("http-header-fields", &header_fields(stream))
            .map_err(err)?;
        // mpv carries `pause` over from the previous file (and keep-open pauses at the end),
        // so a new title would otherwise open frozen on its first frame.
        let _ = player.set_property("pause", "no");
        player.load(&url, request.resume_at).map_err(err)?;
    }
    // Subtitles go on once the new file is loaded: `loadfile` returns before that, and a
    // `sub-add` sent right away lands on the file being replaced and is lost with it.
    let stream_subs: Vec<(String, String)> = stream
        .subtitles
        .iter()
        .filter(|s| web_url(&s.url))
        .map(|s| (s.url.clone(), s.lang.clone()))
        .collect();
    let addon_query = request.kind.clone().zip(request.video_id.clone());
    if !stream_subs.is_empty() || addon_query.is_some() {
        let handle = app.clone();
        let name = name.clone();
        let loaded_url = url.clone();
        tauri::async_runtime::spawn(async move {
            let state = handle.state::<crate::state::AppState>();
            let Ok(player) = state.player(&handle) else {
                return;
            };
            if !wait_until_loaded(&state, &player, generation, &loaded_url).await {
                return;
            }
            for (url, lang) in &stream_subs {
                let _ = player.command(&["sub-add", url, "auto", lang, lang]);
            }
            if let Some((kind, video_id)) = addon_query {
                add_addon_subtitles(handle.clone(), generation, kind, video_id, name, loaded_url)
                    .await;
            }
        });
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
    if !allowed_command(&args) {
        return Err("player_command_refused".into());
    }
    state.player(&app).map_err(err)?.command(&args).map_err(err)
}

#[tauri::command]
pub fn player_set(app: AppHandle, state: Shared<'_>, name: String, value: String) -> CmdResult<()> {
    if !allowed_property(&name) {
        return Err("player_command_refused".into());
    }
    state
        .player(&app)
        .map_err(err)?
        .set_property(&name, &value)
        .map_err(err)
}

#[tauri::command]
pub async fn player_stop(app: AppHandle, state: Shared<'_>) -> CmdResult<()> {
    // The torrent is let go even if the player refuses to stop.
    let stopped = {
        let _turn = state.play_lock.lock().unwrap();
        state
            .play_gen
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let player = state.player.lock().unwrap().clone();
        player.map(|p| p.command(&["stop"]))
    };
    release_torrent(&state).await;
    if let Some(Err(e)) = stopped {
        return Err(err(e));
    }
    // Leaving the player is when "where I stopped" matters most to other devices.
    if state.sync_session.lock().unwrap().is_some() {
        spawn_sync(&app);
    }
    Ok(())
}

#[tauri::command]
pub fn torrent_stats(state: Shared<'_>) -> Option<serde_json::Value> {
    let hash = state.active_torrent.lock().unwrap().clone()?;
    state.running_engine()?.stats(&hash)
}

/// Season and episode from a Stremio video id (`tt0944947:1:2`).
fn season_episode(video_id: &str) -> Option<(u32, u32)> {
    let mut parts = video_id.rsplitn(3, ':');
    let episode = parts.next()?.parse().ok()?;
    let season = parts.next()?.parse().ok()?;
    parts.next()?;
    Some((season, episode))
}

#[cfg(test)]
mod torrent_tests {
    use super::season_episode;

    #[test]
    fn reads_season_and_episode_from_the_video_id() {
        assert_eq!(season_episode("tt0944947:1:2"), Some((1, 2)));
        assert_eq!(season_episode("kitsu:1376:12"), Some((1376, 12)));
        assert_eq!(season_episode("tt0111161"), None);
        assert_eq!(season_episode("kitsu:12"), None);
    }
}
