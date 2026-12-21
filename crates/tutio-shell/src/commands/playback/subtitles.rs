//! Subtitles: the profile's last choice, and subtitles from subtitle add-ons. Which languages,
//! which order and which one goes on are `tutio_core::subtitles`'; this reads the settings and
//! the player and hands the answers over.

use tauri::{AppHandle, Manager};
use tutio_core::Addon;
use tutio_core::keys;
use tutio_core::subtitles::{self, SubsChoice};

use super::prefs::player_prefs;
use super::subfiles::SubFile;
use crate::commands::{CmdResult, err};
use crate::state::Shared;

/// What the active profile last did in the player's subtitle menu.
pub(super) fn subs_choice(state: &Shared<'_>) -> SubsChoice {
    SubsChoice::from_setting(
        state
            .setting(&keys::subs_choice(state.profile()))
            .as_deref(),
    )
}

/// Remembers the subtitle choice made in the player for the active profile (`None` = off).
#[tauri::command]
pub fn subs_remember(state: Shared<'_>, lang: Option<String>) -> CmdResult<()> {
    let value = SubsChoice::setting_value(lang.as_deref());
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
    state: &crate::state::AppState,
    player: &crate::player::SharedPlayer,
    generation: u64,
    url: &str,
) -> bool {
    use std::sync::atomic::Ordering;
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

/// Subtitles from subtitle addons (OpenSubtitles and others), looked up once the video plays
/// so a slow addon never delays the picture. The person's subtitle languages come first; one
/// of those may be switched on when the video has no subtitle selected. Empty when there are
/// none or a newer title started.
pub(super) async fn addon_subtitles(
    app: &AppHandle,
    player: &crate::player::SharedPlayer,
    generation: u64,
    kind: String,
    video_id: String,
    file_name: Option<String>,
) -> Vec<SubFile> {
    use std::sync::atomic::Ordering;
    use std::time::Duration;
    use tutio_core::Resource;

    let state = app.state::<crate::state::AppState>();
    let addons: Vec<Addon> = state
        .enabled_addons()
        .await
        .into_iter()
        .filter(|a| a.supports(Resource::Subtitles, &kind, &video_id))
        .collect();
    if addons.is_empty() {
        return Vec::new();
    }
    let prefs = player_prefs(&state);
    let language = state.setting(keys::LANGUAGE).unwrap_or_default();
    let choice = subs_choice(&state);
    let wanted = subtitles::wanted_langs(&subtitles::sub_langs_for(
        prefs.sub_langs.as_deref(),
        &choice,
        &language,
    ));

    // What mpv chose on its own (embedded tracks). If this changes while the addons answer,
    // the person picked something in the menu and their choice stands.
    let sid_at_load = player.get("sid").await.ok().flatten();

    let client = state.client.clone();
    let extra: Vec<(&str, &str)> = file_name
        .as_deref()
        .map(|f| vec![("filename", f)])
        .unwrap_or_default();
    let answers = futures::future::join_all(addons.iter().map(|a| {
        tokio::time::timeout(
            Duration::from_secs(10),
            client.subtitles(a, &kind, &video_id, &extra),
        )
    }))
    .await;
    // Each subtitle keeps the name of the add-on it came from, shown in the player menu.
    let answers: Vec<(String, Vec<tutio_core::types::Subtitle>)> = answers
        .into_iter()
        .zip(addons.iter())
        .filter_map(|(r, a)| Some((a.manifest.name.clone(), r.ok()?.ok()?)))
        .collect();
    let mut subs = subtitles::rank_addon_subtitles(answers, &wanted);
    if subs.is_empty() || state.play_gen.load(Ordering::SeqCst) != generation {
        return Vec::new();
    }

    let sid_now = player.get("sid").await.ok().flatten();
    let untouched = sid_now == sid_at_load;
    let none_selected = matches!(sid_now.as_deref(), None | Some("no") | Some("auto"));
    // No subtitles needed when the audio is already in that language (English film, English
    // speaker).
    let reported = player.get("current-tracks/audio/lang").await.ok().flatten();
    let audio = subtitles::audio_lang(reported.as_deref(), file_name.as_deref(), &language);
    let may_select =
        subtitles::wants_subs(&choice, prefs.subs_off == Some(true)) && untouched && none_selected;
    subtitles::switch_one_on(&mut subs, &wanted, may_select, &audio);
    subs.into_iter()
        .map(|s| SubFile {
            select: s.select,
            title: s.addon_name,
            lang: s.subtitle.lang,
            url: s.subtitle.url,
            // Other add-ons' servers never get the video's headers.
            headers: Vec::new(),
        })
        .collect()
}
