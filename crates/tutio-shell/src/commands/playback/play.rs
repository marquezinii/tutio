//! Starting and stopping a title (torrent or web link) and the player controls the page uses.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};
use tutio_core::autopick::{episode_in_pack, opens_ahead};
use tutio_core::subtitle_files::ASK_AGAIN_AFTER;
use tutio_core::subtitles::MAX_ADDON_SUBTITLES;
use tutio_core::types::{Stream, StreamSource};
use tutio_stream::{FileHint, TorrentSource};

use super::guards::{allowed_command, allowed_property, sound_mode, web_url};
use super::prefs::{apply_player_prefs, set_sound};
use super::subfiles::{SubFile, fresh_dir, headers_for_sub, put_on};
use super::subtitles::{addon_subtitles, stream_subtitles, wait_until_loaded};
use crate::commands::sync::spawn_sync;
use crate::commands::{CmdResult, err};
use crate::player::SharedPlayer;
use crate::state::{AppState, Shared};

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
async fn close_torrent(state: &AppState, hash: Option<String>) {
    if let (Some(hash), Some(engine)) = (hash, state.running_engine())
        && let Err(e) = engine.close(&hash).await
    {
        tracing::warn!(error = %e, "closing torrent failed");
    }
}

/// [`close_torrent`] for the one opened ahead, which also stops coming when the film plays from the
/// same season pack.
async fn close_ahead(state: &AppState, hash: Option<String>) {
    if let (Some(hash), Some(engine)) = (hash, state.running_engine())
        && let Err(e) = engine.close_next(&hash).await
    {
        tracing::warn!(error = %e, "closing torrent failed");
    }
}

/// A new attempt's turn, and what was opened ahead, its own from here on. Both at once: a source
/// still opening ahead would else be put behind this one.
fn take_turn(state: &AppState) -> (u64, Option<String>) {
    let _turn = state.play_lock.lock().unwrap();
    let generation = state.play_gen.fetch_add(1, Ordering::SeqCst) + 1;
    (generation, state.next_torrent.lock().unwrap().take())
}

/// [`open_torrent`], and once more without the torrent held so far when the new one doesn't fit
/// on the disk beside it.
async fn open_making_room(
    state: &Shared<'_>,
    player: &SharedPlayer,
    generation: u64,
    source: &TorrentSource,
    hint: &FileHint,
) -> CmdResult<(String, Option<String>, Option<String>)> {
    match open_torrent(state, source, hint).await {
        Err(e)
            if e == "no_space"
                && make_room(state, player, generation, source.info_hash().as_deref()).await =>
        {
            open_torrent(state, source, hint).await
        }
        opened => opened,
    }
}

/// Lets go of the torrent still held when it is another one than `wanted`: the episode just
/// watched, as the next one opens before it is closed. Answers whether there was one. A season
/// pack is the same torrent and makes its own room (`StreamEngine::open`).
async fn make_room(
    state: &AppState,
    player: &SharedPlayer,
    generation: u64,
    wanted: Option<&str>,
) -> bool {
    let held = {
        let _turn = state.play_lock.lock().unwrap();
        let held = {
            // Checked and taken under one lock, as `play` swaps it: an attempt the player has
            // moved on from never takes a newer title's torrent.
            let mut active = state.active_torrent.lock().unwrap();
            let other = wanted.is_some() && active.as_deref() != wanted;
            if !other || state.play_gen.load(Ordering::SeqCst) != generation {
                return false;
            }
            active.take()
        };
        if held.is_none() {
            return false;
        }
        // The player lets go of the file first: Windows frees it only once nothing reads it.
        let _ = player.command(&["stop"]);
        held
    };
    close_torrent(state, held).await;
    true
}

async fn release_torrents(state: &AppState) {
    let previous = state.active_torrent.lock().unwrap().take();
    close_torrent(state, previous).await;
    let next = state.next_torrent.lock().unwrap().take();
    close_ahead(state, next).await;
}

/// The torrent a stream plays from, and how to tell its file: in a season pack, which one is the
/// episode `video_id`. `None`: it plays from the web, or not at all.
fn torrent_of(stream: &Stream, video_id: Option<&str>) -> Option<(TorrentSource, FileHint)> {
    let source = match stream.source() {
        StreamSource::Torrent {
            info_hash,
            file_idx,
        } => TorrentSource::InfoHash {
            info_hash: info_hash.to_owned(),
            file_idx,
            sources: stream.sources.clone(),
        },
        StreamSource::Magnet(magnet) => TorrentSource::Magnet(magnet.to_owned()),
        _ => return None,
    };
    let hint = FileHint {
        name: stream.behavior_hints.filename.clone(),
        episode: video_id.and_then(episode_in_pack),
    };
    Some((source, hint))
}

/// The add-on's request headers for this stream (`behaviorHints.proxyHeaders.request`), without
/// those that are no header ([`header`]).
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
                .filter_map(|(k, v)| header(k, v.as_str()?))
                .collect()
        })
        .unwrap_or_default()
}

/// One header as HTTP allows it, or none. mpv sends them as they are written: a line break in one
/// would end the request and start whatever the add-on wrote after it, to any address on the home
/// network.
fn header(name: &str, value: &str) -> Option<(String, String)> {
    let value = value.trim();
    let named = !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "!#$%&'*+-.^_`|~".contains(c));
    let one_line = !value.chars().any(|c| c.is_control() && c != '\t');
    (named && one_line).then(|| (name.to_owned(), value.to_owned()))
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
    let (generation, mut ahead) = take_turn(&state);
    let stream = &request.stream;
    let video_headers = request_headers(stream);
    // What was opened ahead is kept until this one is: most often it is the same torrent. Another
    // one leaves first, with its place on the disk.
    let torrent = torrent_of(stream, request.video_id.as_deref());
    let wanted = torrent.as_ref().and_then(|(source, _)| source.info_hash());
    if ahead != wanted {
        close_ahead(&state, ahead.take()).await;
    }
    let opened = match (stream.source(), &torrent) {
        // The torrent playing now stays open until the new one is ready, so the next episode of
        // the same pack carries on with the same torrent.
        (_, Some((source, hint))) => {
            open_making_room(&state, &player, generation, source, hint).await
        }
        (StreamSource::Http(url), _) if web_url(url) => {
            Ok((url.to_owned(), None, stream.behavior_hints.filename.clone()))
        }
        (StreamSource::YouTube(_), _) => Err("youtube_unsupported".into()),
        // A page to open in a browser, an address that is none, or nothing at all.
        _ => Err("no_playable_source".into()),
    };
    close_ahead(&state, ahead).await;
    let (url, info_hash, file_name) = opened?;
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

    // Tells a local dub apart.
    let name = file_name.clone().or_else(|| stream.label());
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
    let own_subs = stream.subtitles.clone();
    let addon_query = request.kind.zip(request.video_id);
    let has_headers = !video_headers.is_empty();
    if has_headers || !own_subs.is_empty() || addon_query.is_some() {
        let handle = app.clone();
        let loaded_url = url.clone();
        // A pick in the subtitle menu from here on stands over whatever arrives.
        let picks = state.sub_picks.load(Ordering::SeqCst);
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
            if !loaded || (own_subs.is_empty() && addon_query.is_none()) {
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
            let name = name.as_deref();
            // The stream's own right away: they are there for this very file, and in the menu
            // while the add-ons answer.
            let own = stream_subtitles(&state, &player, own_subs, name)
                .await
                .into_iter()
                .map(|s| {
                    let headers = headers_for_sub(&loaded_url, &s.subtitle.url, &video_headers);
                    SubFile::new(s, headers)
                })
                .collect();
            let mut one_is_on = put_on(&state, &player, generation, &dir, "s", own, picks).await;
            let Some((kind, video_id)) = &addon_query else {
                return;
            };
            let mut addons = state.enabled_addons().await;
            let mut room = MAX_ADDON_SUBTITLES;
            // Those that gave no answer are asked once more, a while later.
            for (prefix, wait) in [("a", Duration::ZERO), ("b", ASK_AGAIN_AFTER)] {
                tokio::time::sleep(wait).await;
                if addons.is_empty() || state.play_gen.load(Ordering::SeqCst) != generation {
                    return;
                }
                let query = (kind.as_str(), video_id.as_str());
                let (mut others, silent) =
                    addon_subtitles(&state, &player, generation, &addons, query, name).await;
                others.truncate(room);
                room -= others.len();
                let others = others
                    .into_iter()
                    .map(|mut s| {
                        s.select &= !one_is_on;
                        // Other add-ons' servers never get the video's headers.
                        SubFile::new(s, Vec::new())
                    })
                    .collect();
                one_is_on |= put_on(&state, &player, generation, &dir, prefix, others, picks).await;
                addons = silent;
            }
        });
    }
    Ok(PlaybackInfo {
        url,
        info_hash,
        file_name,
    })
}

/// Predictive Preloading (`docs/predictive-preloading.md`): opens the next episode's source behind
/// the one playing, for the [`play`] that comes to start at once; with no `stream`, lets go of the one
/// opened. `beside`: the source playing, while it still needs the network. Answers whether it was
/// opened; an error says why this source won't play.
#[tauri::command]
pub async fn preload(
    state: Shared<'_>,
    stream: Option<Stream>,
    video_id: String,
    beside: Option<Stream>,
) -> CmdResult<bool> {
    let player = state.player.lock().unwrap().clone();
    match (player, stream) {
        (Some(player), Some(stream)) => {
            open_ahead(&state, &player, &stream, &video_id, beside.as_ref()).await
        }
        (Some(player), None) => {
            let left = call_off(&state, &player);
            close_ahead(&state, left).await;
            Ok(false)
        }
        (None, _) => Ok(false),
    }
}

async fn open_ahead(
    state: &AppState,
    player: &SharedPlayer,
    stream: &Stream,
    video_id: &str,
    beside: Option<&Stream>,
) -> CmdResult<bool> {
    if !opens_ahead(stream, beside) {
        return Ok(false);
    }
    let generation = state.play_gen.load(Ordering::SeqCst);
    let turn = state.preload_turn.fetch_add(1, Ordering::SeqCst) + 1;
    let (url, torrent) = match (stream.source(), torrent_of(stream, Some(video_id))) {
        (_, Some((source, hint))) => {
            let engine = state.engine().await.map_err(engine_unavailable)?;
            let opened = engine.open_next(&source, &hint).await.map_err(err)?;
            (opened.url, Some(opened.info_hash))
        }
        (StreamSource::Http(url), _) if web_url(url) => (url.to_owned(), None),
        _ => return Ok(false),
    };
    let (loads, left) = put_behind(state, player, (generation, turn), &url, torrent);
    close_ahead(state, left).await;
    loads
}

/// Gives the player what was opened ahead, unless a play, a stop or another preload came since
/// `asked`: they knew nothing of this one. Answers too which torrent is to be closed: this one then,
/// else the one it takes the place of.
fn put_behind(
    state: &AppState,
    player: &SharedPlayer,
    asked: (u64, u64),
    url: &str,
    torrent: Option<String>,
) -> (CmdResult<bool>, Option<String>) {
    let _turn = state.play_lock.lock().unwrap();
    let now = (&state.play_gen, &state.preload_turn);
    if (now.0.load(Ordering::SeqCst), now.1.load(Ordering::SeqCst)) != asked {
        return (Ok(false), torrent);
    }
    // A torrent comes by itself, whether the player reads it yet or not.
    let loads = player.load_next(url).map_err(err);
    let loads = loads.map(|reads| reads || torrent.is_some());
    let mut next = state.next_torrent.lock().unwrap();
    (loads, std::mem::replace(&mut *next, torrent))
}

/// Nothing is to play next, also nothing that is still opening. Answers which torrent is to be closed.
fn call_off(state: &AppState, player: &SharedPlayer) -> Option<String> {
    let _turn = state.play_lock.lock().unwrap();
    state.preload_turn.fetch_add(1, Ordering::SeqCst);
    if let Err(e) = player.drop_next() {
        tracing::warn!(error = %e, "the player kept what it had opened ahead");
    }
    state.next_torrent.lock().unwrap().take()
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
    release_torrents(&state).await;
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
    let (engine, hash) = playing_torrent(&state)?;
    engine.stats(&hash)
}

fn playing_torrent(state: &AppState) -> Option<(Arc<tutio_stream::StreamEngine>, String)> {
    let hash = state.active_torrent.lock().unwrap().clone()?;
    Some((state.running_engine()?, hash))
}

/// How long the player screen may be out of sight before its torrent stops: a glance at a
/// message costs it nothing, a film left paused in a pocket doesn't use up the data plan.
const REST_AFTER: Duration = Duration::from_secs(30);

/// The player screen went out of sight with the film paused (Android): its torrent stops, both
/// ways, unless the person is back within [`REST_AFTER`]. Answers once that time is over.
#[tauri::command]
pub async fn torrent_rest(state: Shared<'_>) -> CmdResult<()> {
    let Some(_turn) = still_gone_after(&state, REST_AFTER).await else {
        return Ok(());
    };
    match playing_torrent(&state) {
        Some((engine, hash)) => engine.rest(&hash).await.map_err(err),
        None => Ok(()),
    }
}

/// The player screen is back, or this device's network is: the torrent goes on, looking for
/// peers anew when it has none.
#[tauri::command]
pub async fn torrent_resume(state: Shared<'_>) -> CmdResult<()> {
    let mut turn = state.torrent_turn.lock().await;
    *turn += 1;
    match playing_torrent(&state) {
        Some((engine, hash)) => engine.resume(&hash).await.map_err(err),
        None => Ok(()),
    }
}

/// Waits this long; then the turn, when nobody came back, left again or played anything else
/// meanwhile.
async fn still_gone_after(
    state: &AppState,
    wait: std::time::Duration,
) -> Option<tokio::sync::MutexGuard<'_, u64>> {
    let playing = state.play_gen.load(Ordering::SeqCst);
    let mine = {
        let mut turn = state.torrent_turn.lock().await;
        *turn += 1;
        *turn
    };
    tokio::time::sleep(wait).await;
    let turn = state.torrent_turn.lock().await;
    (*turn == mine && state.play_gen.load(Ordering::SeqCst) == playing).then_some(turn)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::Ordering;
    use std::time::Duration;

    use tutio_core::Store;
    use tutio_core::types::Stream;

    use super::{
        call_off, header_fields, make_room, open_ahead, put_behind, release_torrents,
        request_headers, still_gone_after, take_turn,
    };
    use crate::player::{FakePlayer, SharedPlayer};
    use crate::state::AppState;

    #[test]
    fn a_torrent_that_does_not_fit_gets_the_finished_ones_room() {
        let state = AppState::for_tests(Store::open_in_memory().unwrap());
        let fake = Arc::new(FakePlayer::default());
        let player: SharedPlayer = fake.clone();
        let (old, new) = ("aa".repeat(20), "bb".repeat(20));
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let try_room = |held: Option<&str>, generation: u64, wanted: Option<&str>| {
            *state.active_torrent.lock().unwrap() = held.map(str::to_owned);
            let made = runtime.block_on(make_room(&state, &player, generation, wanted));
            let left = state.active_torrent.lock().unwrap().clone();
            (made, left, std::mem::take(&mut *fake.0.lock().unwrap()))
        };
        state.play_gen.store(5, Ordering::SeqCst);

        // The player lets go of the file, and the torrent goes: the open is tried again.
        let stopped = vec![vec!["stop".to_owned()]];
        assert_eq!(try_room(Some(&old), 5, Some(&new)), (true, None, stopped));
        // The same torrent (a season pack) makes its own room.
        let kept = |held: &str| (false, Some(held.to_owned()), Vec::new());
        assert_eq!(try_room(Some(&old), 5, Some(&old)), kept(&old));
        // An attempt the player moved on from never takes the newer title's torrent.
        assert_eq!(try_room(Some(&old), 4, Some(&new)), kept(&old));
        // Nothing held, or no telling whether it is another one: there is nothing to let go.
        assert_eq!(try_room(None, 5, Some(&new)), (false, None, Vec::new()));
        assert_eq!(try_room(Some(&old), 5, None), kept(&old));
    }

    /// The next episode's source goes to the player behind this one; not one the core's rule keeps
    /// for its turn.
    #[tokio::test]
    async fn the_next_episode_is_opened_behind_the_one_playing() {
        let state = AppState::for_tests(Store::open_in_memory().unwrap());
        let fake = Arc::new(FakePlayer::default());
        let player: SharedPlayer = fake.clone();
        let source = |json| serde_json::from_value::<Stream>(json).unwrap();
        let web = source(serde_json::json!({"url": "https://site.example/e2.mkv"}));
        let later = source(
            serde_json::json!({"name": "[RD download] A", "url": "https://a.example/e2.mkv"}),
        );
        let asked = || std::mem::take(&mut *fake.0.lock().unwrap());

        let open = async |source, beside| {
            let opened = open_ahead(&state, &player, source, "tt1:1:2", beside).await;
            (opened, asked())
        };
        let loaded = || vec![vec!["load-next".to_owned(), web.url.clone().unwrap()]];
        assert_eq!(open(&web, None).await, (Ok(true), loaded()));
        assert_eq!(open(&later, None).await, (Ok(false), Vec::new()));
        // The film still needs that very server.
        assert_eq!(open(&web, Some(&web)).await, (Ok(false), Vec::new()));
    }

    /// Opening takes its time: what the person did meanwhile counts, and no torrent is left behind.
    #[tokio::test]
    async fn what_opens_ahead_gives_way_to_what_came_meanwhile() {
        let state = AppState::for_tests(Store::open_in_memory().unwrap());
        let fake = Arc::new(FakePlayer::default());
        let player: SharedPlayer = fake.clone();
        let asked = || std::mem::take(&mut *fake.0.lock().unwrap());
        let now = || {
            (
                state.play_gen.load(Ordering::SeqCst),
                state.preload_turn.load(Ordering::SeqCst),
            )
        };
        let next = || state.next_torrent.lock().unwrap().clone();
        let put = |at, hash: &str| put_behind(&state, &player, at, "url", Some(hash.to_owned()));
        let some = |hash: &str| Some(hash.to_owned());

        assert_eq!(put(now(), "a"), (Ok(true), None));
        assert_eq!(put(now(), "b"), (Ok(true), some("a")), "one at a time");
        assert_eq!((next(), asked().len()), (some("b"), 2));

        // The next episode started: what was opened is its own, and what still opens is closed.
        let before = now();
        assert_eq!(take_turn(&state), (before.0 + 1, some("b")));
        assert_eq!(put(before, "c"), (Ok(false), some("c")));
        assert_eq!((next(), asked().len()), (None, 0));

        // Called off, also in the middle of an opening.
        put(now(), "d").0.unwrap();
        let before = now();
        assert_eq!(call_off(&state, &player), some("d"));
        assert_eq!(put(before, "e"), (Ok(false), some("e")));
        assert_eq!(asked(), [vec!["load-next", "url"], vec!["drop-next"]]);

        // The player is left.
        put(now(), "f").0.unwrap();
        *state.active_torrent.lock().unwrap() = some("film");
        release_torrents(&state).await;
        assert_eq!(next(), None);
        assert_eq!(*state.active_torrent.lock().unwrap(), None);
    }

    /// The torrent stops only for whoever is still away when the time is over.
    #[tokio::test]
    async fn coming_back_or_playing_something_calls_the_rest_off() {
        let state = AppState::for_tests(Store::open_in_memory().unwrap());
        let wait = Duration::from_millis(50);
        assert!(still_gone_after(&state, wait).await.is_some());

        let back = async { *state.torrent_turn.lock().await += 1 };
        assert!(
            tokio::join!(still_gone_after(&state, wait), back)
                .0
                .is_none()
        );

        let played = async { state.play_gen.fetch_add(1, Ordering::SeqCst) };
        assert!(
            tokio::join!(still_gone_after(&state, wait), played)
                .0
                .is_none()
        );

        // Left, back and left again: one rest, not two.
        let left = || async { still_gone_after(&state, wait).await.is_some() };
        assert_eq!(tokio::join!(left(), left()), (false, true));
    }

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

    /// mpv puts these on the wire as they are: a line break would end the request and start
    /// another, to any address on the home network a source may name.
    #[test]
    fn headers_that_could_carry_another_request_are_dropped() {
        let kept = |name: &str, value: &str| {
            let stream = serde_json::from_value(serde_json::json!({
                "url": "https://a.example/f.mkv",
                "behaviorHints": {"proxyHeaders": {"request": {name: value}}}
            }))
            .unwrap();
            request_headers(&stream).pop().map(|(_, v)| v)
        };
        let same = |name, value: &str| assert_eq!(kept(name, value).as_deref(), Some(value));
        same("Referer", "https://a.example/?x=1,2");
        same("Authorization", "Bearer k:\t\"é\"");
        same("X-Empty", "");
        // A line break after a value is only sloppy.
        assert_eq!(
            kept("Referer", " https://a \r\n").as_deref(),
            Some("https://a")
        );
        assert_eq!(
            kept("X", "a\r\n\r\nPOST /set HTTP/1.1\r\nHost: 192.168.1.1"),
            None
        );
        assert_eq!(kept("X", "a\nY: b"), None);
        assert_eq!(kept("X", "a\0b"), None);
        for name in ["", "X: a\r\nY", "X Y", "X,Y", "X:", "Ç"] {
            assert_eq!(kept(name, "a"), None, "{name:?}");
        }
    }
}
