//! The player preferences the settings screen saves (this device's and the profile's:
//! `store::prefs`), and what automatic mode makes of them. Read by every player: mpv and Media3
//! in the apps, the browser's `<video>` in the web version.

use serde::{Deserialize, Serialize};

use crate::autopick::{self, Binge, Prefs, Quality, TorrentPolicy};
use crate::sound::SoundMode;
use crate::store::Store;

/// Player preferences saved by the settings screen.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PlayerPrefs {
    #[serde(deserialize_with = "lenient")]
    pub audio_langs: Option<String>,
    #[serde(deserialize_with = "lenient")]
    pub sub_langs: Option<String>,
    /// Start every title with subtitles off (the person can still turn them on).
    #[serde(deserialize_with = "lenient")]
    pub subs_off: Option<bool>,
    #[serde(deserialize_with = "lenient")]
    pub sub_scale: Option<f64>,
    /// `#RRGGBB`.
    #[serde(deserialize_with = "lenient")]
    pub sub_color: Option<String>,
    /// `outline` (default), `shadow` or `box`.
    #[serde(deserialize_with = "lenient")]
    pub sub_style: Option<String>,
    /// Vertical position, 100 = bottom edge.
    #[serde(deserialize_with = "lenient")]
    pub sub_pos: Option<u32>,
    #[serde(deserialize_with = "lenient")]
    pub sub_bold: Option<bool>,
    #[serde(deserialize_with = "lenient")]
    pub hwdec: Option<bool>,
    /// Windows: turn HDR on for the films in HDR, on a screen that shows it. Unset: never asked.
    #[serde(deserialize_with = "lenient")]
    pub smart_hdr: Option<bool>,
    /// Windows: in full screen, have the screen at the film's own rate.
    #[serde(deserialize_with = "lenient")]
    pub match_rate: Option<bool>,
    /// Volume each title starts at (0-130).
    #[serde(deserialize_with = "lenient")]
    pub volume: Option<u32>,
    /// The switch from before the sound modes ("even out the volume"): [`PlayerPrefs::sound`]
    /// reads it as Night when no mode was ever chosen. Still written along with the mode, for a
    /// backup opened by an older app.
    #[serde(deserialize_with = "lenient")]
    pub normalize: Option<bool>,
    #[serde(deserialize_with = "lenient")]
    pub sound_mode: Option<SoundMode>,
    /// Windows: hand Dolby and DTS sound to the receiver as it is in the file.
    #[serde(deserialize_with = "lenient")]
    pub passthrough: Option<bool>,
    #[serde(deserialize_with = "lenient")]
    pub quality: Option<Quality>,
    #[serde(deserialize_with = "lenient")]
    pub torrents: Option<TorrentPolicy>,
    #[serde(deserialize_with = "lenient")]
    pub max_size_gb: Option<f64>,
    /// Automatic mode leaves cinema recordings out, unless the person wants them too.
    #[serde(deserialize_with = "lenient")]
    pub hide_cam: Option<bool>,
    /// Comma-separated words that rule a source out.
    #[serde(deserialize_with = "lenient")]
    pub exclude_words: Option<String>,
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

impl PlayerPrefs {
    /// Never fails: unreadable fields fall back one by one, broken JSON gives the defaults
    /// (logged).
    #[cfg(test)]
    pub fn parse(json: &str) -> Self {
        serde_json::from_str(json).unwrap_or_else(|e| {
            tracing::warn!(error = %e, "player preferences unreadable, using defaults");
            Self::default()
        })
    }

    /// What `profile` plays with on this device.
    pub fn read(store: &Store, profile: i64) -> Self {
        store
            .player_prefs(profile)
            .ok()
            .and_then(|saved| serde_json::from_value(saved.into()).ok())
            .unwrap_or_default()
    }

    /// The sound mode in force. The old switch promised quieter explosions and clearer dialogue
    /// "for watching at night": that is Night.
    pub fn sound(&self) -> SoundMode {
        self.sound_mode.unwrap_or(if self.normalize == Some(true) {
            SoundMode::Night
        } else {
            SoundMode::Original
        })
    }

    /// Automatic mode's preferences for the title `id`: these, in the app's language
    /// (`app_language`), on a phone or not. `binge`: the source the previous episode played
    /// from, so the next one prefers the same release.
    pub fn source_prefs(
        &self,
        app_language: &str,
        id: &str,
        binge: Option<Binge>,
        mobile: bool,
    ) -> Prefs {
        let language = autopick::listening_language(app_language, self.audio_langs.as_deref());
        let mut prefs = Prefs::for_language(self.quality.unwrap_or_default(), language);
        prefs.torrents = self.torrents.unwrap_or_default();
        prefs.max_size_gb = self.max_size_gb.filter(|g| *g > 0.0);
        prefs.hide_low_quality = self.hide_cam.unwrap_or(true);
        prefs.exclude_words = self
            .exclude_words
            .clone()
            .unwrap_or_default()
            .split(',')
            .map(|w| w.trim().to_lowercase())
            .filter(|w| !w.is_empty())
            .collect();
        prefs.episode = autopick::episode_of(id);
        prefs.binge = binge.filter(|b| !b.addon_url.is_empty() || b.info_hash.is_some());
        prefs.mobile = mobile;
        prefs
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wrong_field_keeps_the_other_player_prefs() {
        let p =
            PlayerPrefs::parse(r#"{"volume":"loud","subScale":1.5,"quality":"8k","subsOff":true}"#);
        assert_eq!(p.volume, None);
        assert_eq!(p.sub_scale, Some(1.5));
        assert!(p.quality.is_none());
        assert_eq!(p.subs_off, Some(true));
    }

    #[test]
    fn unknown_fields_are_ignored() {
        let p = PlayerPrefs::parse(r#"{"newThing":1,"hwdec":false}"#);
        assert_eq!(p.hwdec, Some(false));
    }

    #[test]
    fn broken_json_gives_defaults() {
        let p = PlayerPrefs::parse("{");
        assert_eq!(p.volume, None);
        assert_eq!(p.hwdec, None);
        assert!(p.quality.is_none());
    }

    #[test]
    fn the_old_volume_switch_is_night_until_a_mode_is_chosen() {
        let mode = |json: &str| PlayerPrefs::parse(json).sound();
        assert_eq!(mode("{}"), SoundMode::Original);
        assert_eq!(mode(r#"{"normalize":true}"#), SoundMode::Night);
        assert_eq!(mode(r#"{"normalize":false}"#), SoundMode::Original);
        // A mode chosen since then wins, whatever the old switch says.
        assert_eq!(
            mode(r#"{"normalize":true,"soundMode":"original"}"#),
            SoundMode::Original
        );
        assert_eq!(
            mode(r#"{"normalize":false,"soundMode":"voices"}"#),
            SoundMode::Voices
        );
        assert_eq!(
            mode(r#"{"normalize":true,"soundMode":"even"}"#),
            SoundMode::Even
        );
        // A mode from a newer app reads as unset.
        assert_eq!(
            mode(r#"{"normalize":true,"soundMode":"cinema"}"#),
            SoundMode::Night
        );
    }

    #[test]
    fn source_prefs_follow_the_settings() {
        let p = PlayerPrefs::parse(r#"{"maxSizeGb":0,"excludeWords":" Dubbed, ,HC "}"#);
        let prefs = p.source_prefs("en", "tt1:2:3", None, true);
        assert_eq!(prefs.max_size_gb, None, "zero means no limit");
        assert!(
            prefs.hide_low_quality,
            "cinema recordings are out by default"
        );
        let wanted = PlayerPrefs::parse(r#"{"hideCam":false}"#);
        assert!(
            !wanted
                .source_prefs("en", "tt1", None, false)
                .hide_low_quality
        );
        assert_eq!(prefs.exclude_words, ["dubbed", "hc"]);
        assert_eq!(prefs.episode, Some((2, 3)));
        assert!(prefs.mobile);
        // A binge with nothing to match by is no binge.
        let empty = Binge {
            addon_url: String::new(),
            ..Binge::default()
        };
        assert!(
            p.source_prefs("en", "tt1", Some(empty), false)
                .binge
                .is_none()
        );
    }

    #[test]
    fn they_are_read_from_the_store() {
        let store = Store::open_in_memory().unwrap();
        let me = crate::store::SEEDED_PROFILE;
        assert_eq!(PlayerPrefs::read(&store, me).volume, None);
        let saved = serde_json::json!({"volume": 80, "subScale": 1.5, "hwdec": "maybe"});
        store
            .save_player_prefs(me, saved.as_object().unwrap().clone())
            .unwrap();
        let mine = PlayerPrefs::read(&store, me);
        assert_eq!(
            (mine.volume, mine.sub_scale, mine.hwdec),
            (Some(80), Some(1.5), None)
        );
        // Another profile of this device: its sound, not the first one's subtitles.
        let other = store.create_profile("Ana", "#fff", None).unwrap().id;
        let hers = PlayerPrefs::read(&store, other);
        assert_eq!((hers.volume, hers.sub_scale), (Some(80), None));
    }
}
