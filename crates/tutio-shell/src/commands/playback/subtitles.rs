//! Subtitles: the profile's last choice, and the stream's and the subtitle add-ons'. Which languages,
//! which order and which one goes on are `tutio_core::subtitles`'; this reads the settings and
//! the player and hands the answers over.

use std::sync::atomic::Ordering;

use tutio_core::Addon;
use tutio_core::keys;
use tutio_core::subtitles::{self, AddonSubtitle, SubsChoice};
use tutio_core::types::Subtitle;

use super::prefs::player_prefs;
use crate::commands::{CmdResult, err};
use crate::player::SharedPlayer;
use crate::state::{AppState, Shared};

/// What the active profile last did in the player's subtitle menu.
pub(super) fn subs_choice(state: &AppState) -> SubsChoice {
    SubsChoice::from_setting(
        state
            .setting(&keys::subs_choice(state.profile()))
            .as_deref(),
    )
}

/// Remembers the subtitle choice made in the player for the active profile (`None` = off).
#[tauri::command]
pub fn subs_remember(state: Shared<'_>, lang: Option<String>) -> CmdResult<()> {
    remember_pick(&state, lang.as_deref())
}

/// A choice made in the menu: kept for the next titles, and counted for the one playing.
pub(super) fn remember_pick(state: &AppState, lang: Option<&str>) -> CmdResult<()> {
    state.sub_picks.fetch_add(1, Ordering::SeqCst);
    let value = SubsChoice::setting_value(lang);
    state
        .store
        .lock()
        .unwrap()
        .set_setting(&keys::subs_choice(state.profile()), &value)
        .map_err(err)
}

/// Wait (up to a minute: torrents can take a while) until the player has `url` loaded, for
/// this attempt. Right after `loadfile` the player still reports the previous file, so its
/// duration alone would say "loaded" too early.
pub(super) async fn wait_until_loaded(
    state: &AppState,
    player: &SharedPlayer,
    generation: u64,
    url: &str,
) -> bool {
    for _ in 0..120 {
        if state.play_gen.load(Ordering::SeqCst) != generation {
            return false;
        }
        // Players that don't report the path (Android) open files synchronously.
        let path = player.get("path").await.ok().flatten();
        if path.as_deref().is_none_or(|p| p == url)
            && player.get("duration").await.ok().flatten().is_some()
        {
            return true;
        }
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }
    false
}

/// The stream's own subtitles, made for the file playing, as [`choose`] leaves them.
pub(super) async fn stream_subtitles(
    state: &AppState,
    player: &SharedPlayer,
    own: Vec<Subtitle>,
    file_name: Option<&str>,
) -> Vec<AddonSubtitle> {
    if own.is_empty() {
        return Vec::new();
    }
    let on = player.get("sid").await.ok().flatten();
    choose(state, player, vec![(String::new(), own)], file_name, on).await
}

/// Subtitles from subtitle addons (OpenSubtitles and others), looked up once the video plays
/// so a slow addon never delays the picture, as [`choose`] leaves them. Empty when there are none
/// or a newer title started.
pub(super) async fn addon_subtitles(
    state: &AppState,
    player: &SharedPlayer,
    generation: u64,
    kind: String,
    video_id: String,
    file_name: Option<&str>,
) -> Vec<AddonSubtitle> {
    let addons: Vec<Addon> = state.enabled_addons().await;
    let on = player.get("sid").await.ok().flatten();
    let answers = tutio_core::subtitle_files::from_addons(
        &state.client,
        &addons,
        &kind,
        &video_id,
        file_name,
    )
    .await;
    if answers.is_empty() || state.play_gen.load(Ordering::SeqCst) != generation {
        return Vec::new();
    }
    choose(state, player, answers, file_name, on).await
}

/// These answers as the menu gets them: the person's subtitle languages first, and one of those
/// marked to go on when the video has no subtitle selected. `on`: the subtitle the player had on
/// (one of the video's own) before they were asked for. If that changed while they came, the
/// person picked something in the menu and their choice stands.
async fn choose(
    state: &AppState,
    player: &SharedPlayer,
    answers: Vec<(String, Vec<Subtitle>)>,
    file_name: Option<&str>,
    on: Option<String>,
) -> Vec<AddonSubtitle> {
    let prefs = player_prefs(state);
    let language = state.language();
    let choice = subs_choice(state);
    let wanted = subtitles::wanted_langs(&subtitles::sub_langs_for(
        prefs.sub_langs.as_deref(),
        &choice,
        &language,
    ));
    let mut subs = subtitles::rank_addon_subtitles(answers, &wanted);
    let on_now = player.get("sid").await.ok().flatten();
    let untouched = on_now == on;
    let none_selected = matches!(on_now.as_deref(), None | Some("no") | Some("auto"));
    // No subtitles needed when the audio is already in that language (English film, English
    // speaker).
    let reported = player.get("current-tracks/audio/lang").await.ok().flatten();
    let audio = subtitles::audio_lang(reported.as_deref(), file_name, &language);
    let may_select =
        subtitles::wants_subs(&choice, prefs.subs_off == Some(true)) && untouched && none_selected;
    subtitles::switch_one_on(&mut subs, &wanted, may_select, &audio);
    subs
}
