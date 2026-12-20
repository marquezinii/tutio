//! The player preferences saved by the settings screen, and applying them to the player.

use serde::Deserialize;

use super::subtitles::{SubsChoice, base_lang, dubbed_hint, sub_langs_for, subs_choice};
use crate::state::Shared;
use tutio_core::keys;
/// Player preferences saved by the settings screen (JSON under the `player` key).
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct PlayerPrefs {
    #[serde(deserialize_with = "lenient")]
    pub(crate) audio_langs: Option<String>,
    #[serde(deserialize_with = "lenient")]
    pub(super) sub_langs: Option<String>,
    /// Start every title with subtitles off (the person can still turn them on).
    #[serde(deserialize_with = "lenient")]
    pub(super) subs_off: Option<bool>,
    #[serde(deserialize_with = "lenient")]
    sub_scale: Option<f64>,
    /// `#RRGGBB`.
    #[serde(deserialize_with = "lenient")]
    sub_color: Option<String>,
    /// `outline` (default), `shadow` or `box`.
    #[serde(deserialize_with = "lenient")]
    sub_style: Option<String>,
    /// Vertical position, 100 = bottom edge.
    #[serde(deserialize_with = "lenient")]
    sub_pos: Option<u32>,
    #[serde(deserialize_with = "lenient")]
    sub_bold: Option<bool>,
    #[serde(deserialize_with = "lenient")]
    hwdec: Option<bool>,
    /// Volume each title starts at (0-130).
    #[serde(deserialize_with = "lenient")]
    volume: Option<u32>,
    /// Even out loud explosions and quiet dialogue.
    #[serde(deserialize_with = "lenient")]
    normalize: Option<bool>,
    #[serde(deserialize_with = "lenient")]
    pub(crate) quality: Option<tutio_core::autopick::Quality>,
    #[serde(deserialize_with = "lenient")]
    pub(crate) torrents: Option<tutio_core::autopick::TorrentPolicy>,
    #[serde(deserialize_with = "lenient")]
    pub(crate) max_size_gb: Option<f64>,
    #[serde(deserialize_with = "lenient")]
    pub(crate) hide_cam: Option<bool>,
    /// Comma-separated words that rule a link out.
    #[serde(deserialize_with = "lenient")]
    pub(crate) exclude_words: Option<String>,
}

/// A field saved with another type (an older or newer app wrote it) reads as unset, so one bad
/// value doesn't reset every other preference.
fn lenient<'de, D, T>(d: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::de::DeserializeOwned,
{
    let value = serde_json::Value::deserialize(d)?;
    Ok(serde_json::from_value(value).ok())
}

/// Never fails: unreadable fields fall back one by one, broken JSON gives the defaults (logged).
fn parse_player_prefs(json: &str) -> PlayerPrefs {
    serde_json::from_str(json).unwrap_or_else(|e| {
        tracing::warn!(error = %e, "player preferences unreadable, using defaults");
        PlayerPrefs::default()
    })
}

pub(crate) fn player_prefs(state: &Shared<'_>) -> PlayerPrefs {
    state
        .store
        .lock()
        .unwrap()
        .setting(keys::PLAYER)
        .ok()
        .flatten()
        .map(|v| parse_player_prefs(&v))
        .unwrap_or_default()
}

/// Audio/subtitle preference list that follows the app language when the person set none.
pub(super) fn default_langs(language: &str) -> &'static str {
    match language {
        // Brazilian before European Portuguese ("pob" is OpenSubtitles' code for pt-BR).
        "pt-BR" => "pt-BR,pob,pt,por,en,eng",
        "es" => "es,spa,en,eng",
        "fr" => "fr,fre,fra,en,eng",
        "de" => "de,ger,deu,en,eng",
        _ => "en,eng",
    }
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
    let language = state
        .store
        .lock()
        .unwrap()
        .setting(keys::LANGUAGE)
        .ok()
        .flatten()
        .unwrap_or_default();
    let set = |k: &str, v: &str| {
        if let Err(e) = player.set_property(k, v) {
            tracing::warn!(property = k, error = %e, "could not apply player preference");
        }
    };
    let default_langs = default_langs(&language);
    let audio = prefs.audio_langs.clone().filter(|s| !s.trim().is_empty());
    set(
        "alang",
        audio.as_deref().map(str::trim).unwrap_or(default_langs),
    );
    let choice = subs_choice(state);
    set("slang", &sub_langs_for(&prefs, &choice, &language));
    // Explicit "auto" undoes a previous title's "subtitles off". The profile's own last choice
    // wins over the setting; the setting decides until the profile picks something.
    // A dub in the subtitle language (untagged audio, so mpv can't tell) needs no subtitles:
    // otherwise mpv switches on the file's own subtitles in that language.
    let dub = dubbed_hint(file_name, &language);
    let off = match &choice {
        SubsChoice::Off => true,
        SubsChoice::On(l) => {
            let wanted = if l.is_empty() {
                base_lang(&language)
            } else {
                base_lang(l)
            };
            dub.as_deref() == Some(wanted.as_str())
        }
        SubsChoice::Unset => prefs.subs_off == Some(true) || dub.is_some(),
    };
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
    set(
        "af",
        if prefs.normalize == Some(true) {
            "lavfi=[dynaudnorm=f=150:g=15:p=0.6]"
        } else {
            ""
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_wrong_field_keeps_the_other_player_prefs() {
        let p =
            parse_player_prefs(r#"{"volume":"loud","subScale":1.5,"quality":"8k","subsOff":true}"#);
        assert_eq!(p.volume, None);
        assert_eq!(p.sub_scale, Some(1.5));
        assert!(p.quality.is_none());
        assert_eq!(p.subs_off, Some(true));
    }

    #[test]
    fn unknown_fields_are_ignored() {
        let p = parse_player_prefs(r#"{"newThing":1,"hwdec":false}"#);
        assert_eq!(p.hwdec, Some(false));
    }

    #[test]
    fn broken_json_gives_defaults() {
        let p = parse_player_prefs("{");
        assert_eq!(p.volume, None);
        assert_eq!(p.hwdec, None);
        assert!(p.quality.is_none());
    }
}
