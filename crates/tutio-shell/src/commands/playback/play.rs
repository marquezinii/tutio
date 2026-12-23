//! Starting and stopping a title (torrent or web link) and the player controls the page uses.

use std::sync::atomic::Ordering;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};
use tutio_core::autopick::episode_in_pack;
use tutio_core::types::{Stream, StreamSource};
use tutio_stream::{FileHint, TorrentSource};

use super::guards::{allowed_command, allowed_property, sound_mode, web_url};
use super::prefs::{apply_player_prefs, set_sound};
use super::subfiles::{SubFile, fresh_dir, headers_for_sub, put_on};
use super::subtitles::{addon_subtitles, wait_until_loaded};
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

/// Opens a torrent on the engine (started on the first one) and answers what `play` needs of
/// it: the address it plays from, its hash and the file's name. Each open is matched by one
/// [`close_torrent`].
async fn open_torrent(
    state: &Shared<'_>,
    source: &TorrentSource,
    hint: &FileHint,
) -> CmdResult<(String, Option<String>, Option<String>)> {
    let opened = state
        .engine()
        .await
        .map_err(engine_unavailable)?
        .open(source, hint)
        .await
        .map_err(err)?;
    Ok((opened.url, Some(opened.info_hash), Some(opened.file_name)))
}

/// Lets go of one open of the torrent `hash`, if there is one; the engine deletes a torrent
/// nobody holds.
async fn close_torrent(state: &Shared<'_>, hash: Option<String>) {
    if let (Some(hash), Some(engine)) = (hash, state.running_engine())
        && let Err(e) = engine.close(&hash).await
    {
        tracing::warn!(error = %e, "closing torrent failed");
    }
}

async fn release_torrent(state: &Shared<'_>) {
    let previous = state.active_torrent.lock().unwrap().take();
    close_torrent(state, previous).await;
}

/// The add-on's request headers for this stream (`behaviorHints.proxyHeaders.request`).
fn request_headers(stream: &Stream) -> Vec<(String, String)> {
    stream
        .behavior_hints
        .proxy_headers
        .as_ref()
        .and_then(|h| h.get("request"))
        .and_then(|r| r.as_object())
        .map(|headers| {
            headers
                .iter()
                .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned())))
                .collect()
        })
        .unwrap_or_default()
}

/// mpv expects `Key: Value` pairs, comma separated. A backslash at the end of a value would
/// escape the comma after it and join the next header to this one; the list has no way to
/// write it, so it goes.
fn header_fields(headers: &[(String, String)]) -> String {
    headers
        .iter()
        .map(|(k, v)| {
            let value = v.trim_end_matches('\\').replace(',', "\\,");
            format!("{k}: {value}")
        })
        .collect::<Vec<_>>()
        .join(",")
}

/// The page tells these apart from a broken link: every link would fail the same way, so no
/// add-on is blamed and no other link is tried. The cause goes to the log.
fn player_unavailable(e: anyhow::Error) -> String {
    tracing::error!(error = %format!("{e:#}"), "the player could not start");
    "player_unavailable".into()
}

fn engine_unavailable(e: anyhow::Error) -> String {
    tracing::error!(error = %format!("{e:#}"), "the torrent engine could not start");
    "engine_unavailable".into()
}

#[tauri::command]
pub async fn play(
    app: AppHandle,
    state: Shared<'_>,
    request: PlayRequest,
) -> CmdResult<PlaybackInfo> {
    // First: without a player (libmpv missing or quarantined) no link can play, and a torrent
    // would be opened for nothing.
    let player = state.player(&app).map_err(player_unavailable)?;
    let generation = state.play_gen.fetch_add(1, Ordering::SeqCst) + 1;
    let stream = &request.stream;
    let video_headers = request_headers(stream);
    // Season packs: which file is this episode. The torrent playing now stays open until the
    // new one is ready, so the next episode of the same pack carries on with the same torrent.
    let hint = FileHint {
        name: stream.behavior_hints.filename.clone(),
        episode: request.video_id.as_deref().and_then(episode_in_pack),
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
            open_torrent(&state, &source, &hint).await?
        }
        StreamSource::Magnet(magnet) => {
            let source = TorrentSource::Magnet(magnet.to_owned());
            open_torrent(&state, &source, &hint).await?
        }
        StreamSource::YouTube(_) => return Err("youtube_unsupported".into()),
        // A page to open in a browser, or nothing at all.
        StreamSource::External(_) | StreamSource::Unsupported => {
            return Err("no_playable_source".into());
        }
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
    close_torrent(&state, to_close).await;
    if cancelled {
        return Err("cancelled".into());
    }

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
    let load_result: Result<(), String> = {
        // Still the current attempt? Checked together with prefs and load, under the lock a
        // stop also takes, so neither a stale attempt overwrites a newer title's prefs nor a
        // stop lands in between and leaves this video playing after it.
        // (A newer play swaps in its own torrent and releases this one.)
        let _turn = state.play_lock.lock().unwrap();
        if state.play_gen.load(Ordering::SeqCst) != generation {
            Err("cancelled".into())
        } else {
            apply_player_prefs(&state, &player, name.as_deref());
            // The add-on's headers (often a debrid key) go with this file only. Set under the
            // lock: they are cleared under it too once the file is open (see below).
            player
                .set_property("http-header-fields", &header_fields(&video_headers))
                .map_err(err)
                .and_then(|()| {
                    // Plays from the start, also when the last title was left paused.
                    let loaded = player.load(&url, request.resume_at).map_err(err);
                    if loaded.is_err() && !video_headers.is_empty() {
                        let _ = player.set_property("http-header-fields", "");
                    }
                    loaded
                })
        }
    };
    if let Err(e) = load_result {
        // Release any torrent this failed/cancelled attempt placed in `active_torrent`.
        let to_release = {
            let mut active = state.active_torrent.lock().unwrap();
            if state.play_gen.load(Ordering::SeqCst) == generation && *active == info_hash {
                active.take()
            } else {
                None
            }
        };
        close_torrent(&state, to_release).await;
        return Err(e);
    }
    // Subtitles go on once the new file is loaded: `loadfile` returns before that, and a
    // `sub-add` sent right away lands on the file being replaced and is lost with it.
    let stream_subs: Vec<SubFile> = stream
        .subtitles
        .iter()
        .filter(|s| web_url(&s.url))
        .map(|s| SubFile {
            url: s.url.clone(),
            title: s.lang.clone(),
            lang: s.lang.clone(),
            select: false,
            headers: headers_for_sub(&url, &s.url, &video_headers),
        })
        .collect();
    let addon_query = request.kind.zip(request.video_id);
    let has_headers = !video_headers.is_empty();
    if has_headers || !stream_subs.is_empty() || addon_query.is_some() {
        let handle = app.clone();
        let loaded_url = url.clone();
        tauri::async_runtime::spawn(async move {
            let state = handle.state::<crate::state::AppState>();
            let loaded = wait_until_loaded(&state, &player, generation, &loaded_url).await;
            // The video is open with its headers and keeps them (or timed out trying):
            // nothing else the player fetches from now on may carry them.
            if has_headers {
                let _turn = state.play_lock.lock().unwrap();
                if state.play_gen.load(Ordering::SeqCst) == generation {
                    let _ = player.set_property("http-header-fields", "");
                }
            }
            if !loaded || (stream_subs.is_empty() && addon_query.is_none()) {
                return;
            }
            let dir_handle = handle.clone();
            let Some(dir) =
                tauri::async_runtime::spawn_blocking(move || fresh_dir(&dir_handle, generation))
                    .await
                    .ok()
                    .flatten()
            else {
                return;
            };
            let mut pending = stream_subs;
            // On Android each batch of subtitles rebuilds the video source (the buffer is
            // dropped, a stall): the stream's own then wait for the add-ons' and go on with
            // them. mpv takes them as they come, so they show in the menu right away.
            if !cfg!(target_os = "android") {
                put_on(
                    &state,
                    &player,
                    generation,
                    &dir,
                    "s",
                    std::mem::take(&mut pending),
                )
                .await;
            }
            if let Some((kind, video_id)) = addon_query {
                pending.extend(
                    addon_subtitles(&handle, &player, generation, kind, video_id, name).await,
                );
            }
            put_on(&state, &player, generation, &dir, "a", pending).await;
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
    // A sync command runs on the main thread: never wait there for a build elsewhere.
    state
        .player_now(&app)
        .map_err(err)?
        .command(&args)
        .map_err(err)
}

#[tauri::command]
pub fn player_set(app: AppHandle, state: Shared<'_>, name: String, value: String) -> CmdResult<()> {
    // The page names a sound mode; the filters behind it are never its to choose.
    if name == "sound-mode" {
        let mode = sound_mode(&value).ok_or("player_command_refused")?;
        return set_sound(&state.player_now(&app).map_err(err)?, mode).map_err(err);
    }
    if !allowed_property(&name) {
        return Err("player_command_refused".into());
    }
    state
        .player_now(&app)
        .map_err(err)?
        .set_property(&name, &value)
        .map_err(err)
}

#[tauri::command]
pub async fn player_stop(app: AppHandle, state: Shared<'_>) -> CmdResult<()> {
    // The torrent is let go even if the player refuses to stop.
    let stopped = {
        let _turn = state.play_lock.lock().unwrap();
        state.play_gen.fetch_add(1, Ordering::SeqCst);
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
pub fn torrent_stats(state: Shared<'_>) -> Option<tutio_stream::LiveStats> {
    let hash = state.active_torrent.lock().unwrap().clone()?;
    state.running_engine()?.stats(&hash)
}

#[cfg(test)]
mod tests {
    use super::header_fields;

    #[test]
    fn header_list_for_mpv_escapes_commas() {
        let h = vec![
            ("Authorization".to_owned(), "Bearer k".to_owned()),
            ("Referer".to_owned(), "https://a.b/?x=1,2".to_owned()),
        ];
        assert_eq!(
            header_fields(&h),
            r"Authorization: Bearer k,Referer: https://a.b/?x=1\,2"
        );
        assert_eq!(header_fields(&[]), "");
        let h = vec![
            ("X-A".to_owned(), r"C:\a\".to_owned()),
            ("X-B".to_owned(), "b".to_owned()),
        ];
        assert_eq!(header_fields(&h), r"X-A: C:\a,X-B: b");
    }
}
