//! Subtitles: the profile's last choice, and the stream's and the subtitle add-ons'. Which languages,
//! which order and which one goes on are `tutio_core::subtitles`'; this reads the settings and
//! the player and hands the answers over.

use std::sync::atomic::Ordering;

use tutio_core::Addon;
use tutio_core::keys;
use tutio_core::subtitle_files::{self, Answers};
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

/// Subtitles from these subtitle addons (OpenSubtitles and others), looked up once the video plays
/// so a slow addon never delays the picture, as [`choose`] leaves them, and the addons that gave
/// no answer. Neither when a newer title started.
pub(super) async fn addon_subtitles(
    state: &AppState,
    player: &SharedPlayer,
    generation: u64,
    addons: &[Addon],
    (kind, video_id): (&str, &str),
    file_name: Option<&str>,
) -> (Vec<AddonSubtitle>, Vec<Addon>) {
    let on = player.get("sid").await.ok().flatten();
    let Answers { given, silent } =
        subtitle_files::from_addons(&state.client, addons, kind, video_id, file_name).await;
    if state.play_gen.load(Ordering::SeqCst) != generation {
        return Default::default();
    }
    if given.is_empty() {
        return (Vec::new(), silent);
    }
    let subs = choose(state, player, given, file_name, on).await;
    (subs, silent)
}

/// These answers as the menu gets them: the person's subtitle languages first, and one of those
/// marked to go on when the video has no subtitle selected, or one the player fell back to in
/// another language (`subtitles::gives_way`). `on`: the subtitle the player had on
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
    let lang_on = player.get("current-tracks/sub/lang").await.ok().flatten();
    let room = none_selected || subtitles::gives_way(lang_on.as_deref(), &wanted);
    // No subtitles needed when the audio is already in that language (English film, English
    // speaker).
    let reported = player.get("current-tracks/audio/lang").await.ok().flatten();
    let audio = subtitles::audio_lang(reported.as_deref(), file_name, &language);
    let may_select =
        subtitles::wants_subs(&choice, prefs.subs_off == Some(true)) && untouched && room;
    subtitles::switch_one_on(&mut subs, &wanted, may_select, &audio);
    subs
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::player::{BoxFuture, Player};

    /// A player that answers these properties.
    struct Playing(&'static [(&'static str, &'static str)]);

    impl Player for Playing {
        fn set_property(&self, _: &str, _: &str) -> anyhow::Result<()> {
            Ok(())
        }
        fn command(&self, _: &[&str]) -> anyhow::Result<()> {
            Ok(())
        }
        fn load(&self, _: &str, _: Option<f64>) -> anyhow::Result<()> {
            Ok(())
        }
        fn get<'a>(&'a self, name: &'a str) -> BoxFuture<'a, anyhow::Result<Option<String>>> {
            let value = self.0.iter().find(|(n, _)| *n == name);
            Box::pin(async move { Ok(value.map(|(_, v)| (*v).to_owned())) })
        }
    }

    /// Whether a Portuguese subtitle from an add-on goes on in this player, for someone using
    /// Tutio in Portuguese. `before`: the subtitle on when it was asked for.
    fn goes_on(state: &AppState, player: Playing, before: &str) -> bool {
        let player: SharedPlayer = Arc::new(player);
        let subtitle = Subtitle {
            id: None,
            url: "https://s.example/1.srt".into(),
            lang: "pob".into(),
        };
        let answers = vec![("Subs".to_owned(), vec![subtitle])];
        let on = Some(before.to_owned());
        let subs = futures::executor::block_on(choose(state, &player, answers, None, on));
        subs[0].select
    }

    #[test]
    fn the_persons_language_takes_over_the_files_english() {
        let store = tutio_core::Store::open_in_memory().unwrap();
        store.set_setting(keys::LANGUAGE, "pt-BR").unwrap();
        let state = AppState::for_tests(store);
        const ANIME: &[(&str, &str)] = &[
            ("sid", "1"),
            ("current-tracks/sub/lang", "eng"),
            ("current-tracks/audio/lang", "jpn"),
        ];
        assert!(goes_on(&state, Playing(ANIME), "1"));
        // Another one was on when it was asked for: the person picked this one.
        assert!(!goes_on(&state, Playing(ANIME), "2"));
        // On, and in Portuguese already, or in no language it says.
        assert!(!goes_on(
            &state,
            Playing(&[("sid", "1"), ("current-tracks/sub/lang", "por")]),
            "1"
        ));
        assert!(!goes_on(&state, Playing(&[("sid", "1")]), "1"));
        // Nothing on, as before.
        assert!(goes_on(&state, Playing(&[("sid", "no")]), "no"));
        // A Portuguese dub with English signs on: no Portuguese on top of Portuguese.
        assert!(!goes_on(
            &state,
            Playing(&[
                ("sid", "1"),
                ("current-tracks/sub/lang", "eng"),
                ("current-tracks/audio/lang", "por")
            ]),
            "1"
        ));
        // English picked by hand in the last title comes first in this one.
        remember_pick(&state, Some("eng")).unwrap();
        assert!(!goes_on(&state, Playing(ANIME), "1"));
    }
}
