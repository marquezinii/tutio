//! The player preferences saved by the settings screen, and applying them to the player.

use super::subtitles::subs_choice;
use crate::state::AppState;
use tutio_core::keys;
use tutio_core::player_prefs::PlayerPrefs;
use tutio_core::sound::SoundMode;
use tutio_core::subtitles::{self, default_langs};

pub(crate) fn player_prefs(state: &AppState) -> PlayerPrefs {
    let active = state.profile();
    PlayerPrefs::read(&state.store.lock().unwrap(), active)
}

/// Puts a sound mode in force, for what plays now and everything after it. The players get its
/// numbers, not its name: what a mode is stays in `tutio_core::sound`.
pub(super) fn set_sound(
    player: &crate::player::SharedPlayer,
    mode: SoundMode,
) -> anyhow::Result<()> {
    player.set_property("sound", &serde_json::to_string(&mode.shape())?)
}

/// `file_name`: the file (or the add-on's name for the link), used to tell a local dub apart.
pub(super) fn apply_player_prefs(
    state: &AppState,
    player: &crate::player::SharedPlayer,
    file_name: Option<&str>,
) {
    let prefs = player_prefs(state);
    let sound = prefs.sound();
    let language = state.language();
    let set = |k: &str, v: &str| {
        if let Err(e) = player.set_property(k, v) {
            tracing::warn!(property = k, error = %e, "could not apply player preference");
        }
    };
    let audio = prefs
        .audio_langs
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| default_langs(&language));
    set("alang", audio);
    let choice = subs_choice(state);
    set(
        "slang",
        &subtitles::sub_langs_for(prefs.sub_langs.as_deref(), &choice, &language),
    );
    // Explicit "auto" undoes a previous title's "subtitles off" (`subtitles::starts_off`). A
    // dub in the subtitle language must start off: otherwise mpv switches on the file's own
    // subtitles in that language.
    let dub = subtitles::dubbed_hint(file_name, &language);
    let off = subtitles::starts_off(
        &choice,
        prefs.subs_off == Some(true),
        dub.as_deref(),
        &language,
    );
    set("sid", if off { "no" } else { "auto" });
    // mpv's default turns on subtitles even when they match the audio (English subtitles on
    // an English film, Portuguese ones on a dub). Like Netflix, only forced ones (signs,
    // foreign-language lines) show in that case.
    #[cfg(not(target_os = "android"))]
    set("subs-with-matching-audio", "forced");
    // A track picked by hand in the last title must not carry over (it may not even exist here).
    set("aid", "auto");
    set(
        "sub-scale",
        &format!("{:.2}", prefs.sub_scale.unwrap_or(1.0).clamp(0.5, 2.5)),
    );
    let color = prefs
        .sub_color
        .filter(|c| {
            c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|h| h.is_ascii_hexdigit())
        })
        .unwrap_or_else(|| "#FFFFFF".into());
    set("sub-color", &color);
    set(
        "sub-bold",
        if prefs.sub_bold == Some(true) {
            "yes"
        } else {
            "no"
        },
    );
    set(
        "sub-pos",
        &prefs.sub_pos.unwrap_or(100).clamp(50, 100).to_string(),
    );
    match prefs.sub_style.as_deref() {
        // Every branch sets every property, so one style never leaks into the next.
        Some("box") => {
            set("sub-border-style", "background-box");
            set("sub-back-color", "#B0000000");
            set("sub-border-size", "3");
            set("sub-shadow-offset", "0");
            set("sub-shadow-color", "#00000000");
        }
        Some("shadow") => {
            set("sub-border-style", "outline-and-shadow");
            set("sub-back-color", "#00000000");
            set("sub-border-size", "0");
            set("sub-shadow-offset", "3");
            set("sub-shadow-color", "#C0000000");
        }
        _ => {
            set("sub-border-style", "outline-and-shadow");
            set("sub-back-color", "#00000000");
            set("sub-border-size", "3");
            set("sub-shadow-offset", "1");
            set("sub-shadow-color", "#80000000");
        }
    }
    // Windows: how this computer best decodes each kind of film, and whether the graphics card may.
    set("decoder", &state.setting(keys::DECODER).unwrap_or_default());
    set(
        "hwdec",
        if prefs.hwdec == Some(false) {
            "no"
        } else {
            "auto-safe"
        },
    );
    // Windows: whether Smart HDR may turn the screen's HDR on for a film in HDR.
    set(
        "smart-hdr",
        match prefs.smart_hdr {
            Some(true) => "yes",
            Some(false) => "no",
            None => "ask",
        },
    );
    // Windows: whether the screen may go to the film's own rate, in full screen.
    set(
        "match-rate",
        if prefs.match_rate == Some(true) {
            "yes"
        } else {
            "no"
        },
    );
    // The starting volume is for the first title a player gets; after that the volume the person
    // set in the player carries on to the next episode and to source switches. Counted here and
    // not where players are built: the page builds one (subtitle margin) before the first play.
    if let Some(v) = prefs.volume
        && state.first_title_on(player)
    {
        set("volume", &v.min(130).to_string());
    }
    if let Err(e) = set_sound(player, sound) {
        tracing::warn!(error = %e, "could not apply the sound mode");
    }
    // Windows only: the Android player and the browser have no such property.
    set(
        "passthrough",
        if prefs.passthrough == Some(true) {
            "yes"
        } else {
            "no"
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::{BoxFuture, Player, SharedPlayer};
    use std::sync::{Arc, Mutex};
    use tutio_core::Store;

    /// A player that only remembers what it was told, in order.
    #[derive(Default)]
    struct Told(Mutex<Vec<(String, String)>>);

    impl Told {
        fn last(&self, name: &str) -> Option<String> {
            let told = self.0.lock().unwrap();
            told.iter()
                .rev()
                .find(|(n, _)| n == name)
                .map(|(_, v)| v.clone())
        }
    }

    impl Player for Told {
        fn set_property(&self, name: &str, value: &str) -> anyhow::Result<()> {
            self.0.lock().unwrap().push((name.into(), value.into()));
            Ok(())
        }
        fn command(&self, _: &[&str]) -> anyhow::Result<()> {
            Ok(())
        }
        fn load(&self, _: &str, _: Option<f64>) -> anyhow::Result<()> {
            Ok(())
        }
        fn get<'a>(&'a self, _: &'a str) -> BoxFuture<'a, anyhow::Result<Option<String>>> {
            Box::pin(async { Ok(None) })
        }
    }

    fn state(prefs: &str) -> AppState {
        let store = Store::open_in_memory().unwrap();
        store.set_setting(keys::PLAYER, prefs).unwrap();
        AppState::for_tests(store)
    }

    /// A title starts on a player: what that player was told in all its life.
    fn play(state: &AppState, player: &Arc<Told>) {
        let shared: SharedPlayer = player.clone();
        apply_player_prefs(state, &shared, None);
    }

    /// Closing the window lets go of the player, and Tutio opened again before the process ends
    /// builds another (`crate::closing`): that one knows nothing yet.
    #[test]
    fn a_player_built_later_in_the_same_process_starts_with_every_sound_preference() {
        let state = state(r#"{"volume":40,"soundMode":"night","passthrough":true}"#);
        for player in [Arc::new(Told::default()), Arc::new(Told::default())] {
            play(&state, &player);
            assert_eq!(player.last("volume").as_deref(), Some("40"));
            assert_eq!(player.last("passthrough").as_deref(), Some("yes"));
            let night = serde_json::to_string(&SoundMode::Night.shape()).unwrap();
            assert_eq!(player.last("sound"), Some(night));
        }
    }

    #[test]
    fn the_starting_volume_is_for_a_players_first_title_only() {
        let state = state(r#"{"volume":40}"#);
        let player = Arc::new(Told::default());
        play(&state, &player);
        // Turned up while watching: the next episode keeps it.
        player.set_property("volume", "90").unwrap();
        play(&state, &player);
        assert_eq!(player.last("volume").as_deref(), Some("90"));
    }

    /// `normalize` is what the settings held before the sound modes, on every player alike.
    #[test]
    fn the_old_switch_still_shapes_the_sound() {
        let state = state(r#"{"normalize":true}"#);
        let player = Arc::new(Told::default());
        play(&state, &player);
        let night = serde_json::to_string(&SoundMode::Night.shape()).unwrap();
        assert_eq!(player.last("sound"), Some(night));
        assert_eq!(player.last("passthrough").as_deref(), Some("no"));
        assert_eq!(player.last("af"), None, "the filters are the player's own");
    }
}
