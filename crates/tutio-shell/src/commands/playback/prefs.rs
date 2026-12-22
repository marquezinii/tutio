//! The player preferences saved by the settings screen, and applying them to the player.

use super::subtitles::subs_choice;
use crate::state::Shared;
use tutio_core::keys;
use tutio_core::player_prefs::PlayerPrefs;
use tutio_core::sound::SoundMode;
use tutio_core::subtitles::{self, default_langs};

pub(crate) fn player_prefs(state: &Shared<'_>) -> PlayerPrefs {
    PlayerPrefs::read(&state.store.lock().unwrap())
}

/// Puts a sound mode in force, for what plays now and everything after it. The players get its
/// numbers, not its name: what a mode is stays in `tutio_core::sound`.
pub(super) fn set_sound(
    player: &crate::player::SharedPlayer,
    mode: SoundMode,
) -> anyhow::Result<()> {
    player.set_property("sound", &serde_json::to_string(&mode.shape())?)
}

/// Whether this session already started a title at the volume chosen in Settings.
static STARTING_VOLUME_SET: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// `file_name`: the file (or the add-on's name for the link), used to tell a local dub apart.
pub(super) fn apply_player_prefs(
    state: &Shared<'_>,
    player: &crate::player::SharedPlayer,
    file_name: Option<&str>,
) {
    let prefs = player_prefs(state);
    let sound = prefs.sound();
    let language = state.setting(keys::LANGUAGE).unwrap_or_default();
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
    set(
        "hwdec",
        if prefs.hwdec == Some(false) {
            "no"
        } else {
            "auto-safe"
        },
    );
    // The starting volume applies once per session; after that the volume the person set in
    // the player carries on to the next episode and to source switches. Counted per session,
    // not per player: the page creates the player (subtitle margin) before the first play.
    if let Some(v) = prefs.volume
        && !STARTING_VOLUME_SET.swap(true, std::sync::atomic::Ordering::SeqCst)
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
