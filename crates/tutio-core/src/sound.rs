//! The sound modes and what each one does, in numbers. The numbers are in `sound.json`, one file
//! for every player and every test of theirs: libmpv's filters (Windows), Media3's audio
//! processor (Android) and the browser's audio worklet all get them from [`SoundMode::shape`],
//! so a mode means the same everywhere. How each number was measured, and why it is what it is:
//! `docs/som.md`.

use serde::{Deserialize, Serialize};

/// What the person chose in Settings or in the player's audio menu.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SoundMode {
    /// The film as it was mixed. Nothing touches a stereo file at 100 %.
    #[default]
    Original,
    /// Conversations over the music and the effects.
    Voices,
    /// Conversations as loud as they were, whispers and action closer to them: no reaching for the
    /// volume in the middle of a film.
    Even,
    /// Whispers come up, explosions come down: a film at a low volume, late.
    Night,
}

/// Turns loud passages down past a level (a compressor), then the whole up.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Squeeze {
    /// Loudness (RMS, dBFS) from which it acts.
    pub threshold_db: f64,
    /// How many dB over it come out as one.
    pub ratio: f64,
    /// How wide the bend around the threshold is.
    pub knee_db: f64,
    pub attack_ms: f64,
    pub release_ms: f64,
    /// Added to everything afterwards, so conversations stay as loud as they were.
    pub makeup_db: f64,
}

/// What a mode does to the sound, in this order. A film in surround has its voices in a speaker
/// of their own, the centre: they can be raised and the rest held back. A stereo file has them
/// mixed in for good: only its loud passages can come down.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Shape {
    /// The centre channel's gain.
    pub voice_db: f64,
    /// The other channels' gain, after `rest`.
    pub rest_db: f64,
    /// On the other channels only.
    pub rest: Option<Squeeze>,
    /// On the whole mix of a surround file.
    pub surround: Option<Squeeze>,
    /// On a stereo or mono file.
    pub stereo: Option<Squeeze>,
    /// No sample goes over this (a limiter): what would distort is held back instead.
    pub ceiling_db: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Shapes {
    original: Shape,
    voices: Shape,
    even: Shape,
    night: Shape,
}

impl SoundMode {
    /// A mode by its stored name; `None` for anything else.
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "original" => Some(Self::Original),
            "voices" => Some(Self::Voices),
            "even" => Some(Self::Even),
            "night" => Some(Self::Night),
            _ => None,
        }
    }

    pub fn shape(self) -> Shape {
        let all: Shapes = serde_json::from_str(include_str!("sound.json"))
            .expect("sound.json is part of the build and tested");
        match self {
            Self::Original => all.original,
            Self::Voices => all.voices,
            Self::Even => all.even,
            Self::Night => all.night,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [SoundMode; 4] = [
        SoundMode::Original,
        SoundMode::Voices,
        SoundMode::Even,
        SoundMode::Night,
    ];

    #[test]
    fn names_are_the_stored_ones() {
        for mode in ALL {
            let name = serde_json::to_value(mode).unwrap();
            assert_eq!(SoundMode::parse(name.as_str().unwrap()), Some(mode));
        }
        for wrong in ["", "Night", "lavfi=[volume=9]", "off"] {
            assert_eq!(SoundMode::parse(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn original_only_keeps_what_would_distort_in_check() {
        let s = SoundMode::Original.shape();
        assert_eq!((s.voice_db, s.rest_db), (0.0, 0.0));
        assert!(s.rest.is_none() && s.surround.is_none() && s.stereo.is_none());
    }

    /// Even works like Night, only less: it turns later, by less, and leaves the peaks alone. So its
    /// gain never moves faster than Night's, which was measured on a real film (`docs/som.md`).
    #[test]
    fn even_is_gentler_than_night_everywhere() {
        let (even, night) = (SoundMode::Even.shape(), SoundMode::Night.shape());
        for (e, n) in [
            (even.rest, night.rest),
            (even.surround, night.surround),
            (even.stereo, night.stereo),
        ] {
            let (e, n) = (e.unwrap(), n.unwrap());
            assert!(e.ratio < n.ratio && e.threshold_db > n.threshold_db);
            assert!(e.release_ms >= n.release_ms && e.attack_ms >= n.attack_ms);
        }
        assert_eq!(even.ceiling_db, SoundMode::Original.shape().ceiling_db);
        // In a calm scene music and voices keep the balance they were mixed with.
        assert_eq!((even.voice_db, even.rest_db), (0.0, 0.0));
    }

    #[test]
    fn every_mode_stays_within_what_the_players_filters_take() {
        for mode in ALL {
            let s = mode.shape();
            // ffmpeg's alimiter: 0.0625 to 1.
            assert!((-24.0..=0.0).contains(&s.ceiling_db), "{mode:?}");
            for q in [s.rest, s.surround, s.stereo].into_iter().flatten() {
                // ffmpeg's acompressor: a threshold down to -60 dB, a ratio up to 20.
                assert!((-60.0..=0.0).contains(&q.threshold_db), "{mode:?}");
                assert!((1.0..=20.0).contains(&q.ratio), "{mode:?}");
                assert!((0.0..=18.0).contains(&q.knee_db), "{mode:?}");
                assert!((0.0..=36.0).contains(&q.makeup_db), "{mode:?}");
            }
        }
    }

    #[test]
    fn the_players_get_the_file_as_it_is() {
        // PlayerPlugin.kt, soundWorklet.ts and tutio-player's `Sound` read this JSON by its names.
        let file: serde_json::Value = serde_json::from_str(include_str!("sound.json")).unwrap();
        for mode in ALL {
            let name = serde_json::to_value(mode).unwrap();
            let sent = serde_json::to_value(mode.shape()).unwrap();
            assert_eq!(sent, file[name.as_str().unwrap()]);
        }
    }
}
