//! What may take the place of a picture this device can't keep up with (Decoder AutoTune,
//! `docs/decoder-autotune.md`).

use serde::{Deserialize, Serialize};

use super::traits::{has_word, label};
use crate::types::Stream;

/// A picture this device doesn't keep up with, whoever decodes it. While there is one, only lighter
/// sources of its title are chosen ([`super::Prefs::too_heavy`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TooHeavy {
    /// About how many lines it has (720, 1080, 1440 or 2160).
    pub lines: u32,
    /// Its codec, as mpv calls it; empty where the player can't tell (a browser).
    pub codec: String,
    /// The source it came from, whose label may name the codec.
    pub stream: Stream,
}

impl TooHeavy {
    /// Whether a source asks less of the device, by its `resolution` (0: nobody knows) and its
    /// label's `text`: a smaller picture; or, up to 1080p, one of the same size in H.264, which nearly
    /// everything decodes, where this one is in something heavier.
    pub(super) fn gives_way_to(&self, resolution: u32, text: &str) -> bool {
        let same_size = resolution == self.lines && self.lines <= 1080;
        (resolution > 0 && resolution < self.lines)
            || (same_size
                && names(text, &H264)
                && !names(text, &TEN_BITS)
                && self.in_a_heavy_codec())
    }

    fn in_a_heavy_codec(&self) -> bool {
        match self.codec.as_str() {
            "" => names(&label(&self.stream), &HEAVY),
            codec => HEAVY.contains(&codec),
        }
    }
}

const H264: [&str; 4] = ["x264", "h264", "h.264", "avc"];
const HEAVY: [&str; 6] = ["av1", "hevc", "x265", "h265", "h.265", "vp9"];
/// Of H.264 no graphics card decodes it.
const TEN_BITS: [&str; 5] = ["10bit", "10-bit", "10 bit", "hi10", "hi10p"];

fn names(text: &str, words: &[&str]) -> bool {
    words.iter().any(|w| has_word(text, w))
}

#[cfg(test)]
mod tests {
    use super::super::{Found, History, Prefs, rank};
    use super::*;

    fn source(label: &str) -> Stream {
        serde_json::from_value(serde_json::json!({
            "name": label, "url": format!("https://a/{}", label.replace(' ', "-"))
        }))
        .unwrap()
    }

    /// Of `labels`, those that may take the place of a picture of `lines` in `codec` from `playing`.
    fn left<'a>(playing: &str, lines: u32, codec: &str, labels: &[&'a str]) -> Vec<&'a str> {
        let found = Found {
            addon_url: "https://a".into(),
            addon_name: "A".into(),
            position: 0,
            streams: labels.iter().map(|l| source(l)).collect(),
        };
        let prefs = Prefs {
            too_heavy: Some(TooHeavy {
                lines,
                codec: codec.into(),
                stream: source(playing),
            }),
            ..Prefs::default()
        };
        let chosen = rank(&[found], &History::default(), &prefs);
        let is_in = |l: &&&str| chosen.iter().any(|c| c.stream.name.as_deref() == Some(**l));
        labels.iter().filter(is_in).copied().collect()
    }

    #[test]
    fn only_a_smaller_picture_takes_the_place_of_a_4k_one() {
        let labels = ["4K HEVC", "4K x264", "1080p HEVC", "720p", "Film"];
        assert_eq!(
            left("4K HEVC", 2160, "hevc", &labels),
            ["1080p HEVC", "720p"]
        );
    }

    #[test]
    fn one_of_the_same_size_does_where_the_codec_is_what_was_heavy() {
        let labels = [
            "1080p x264",
            "1080p x265",
            "1080p AV1",
            "1080p",
            "1080p x264 Hi10P",
            "720p x265",
        ];
        for codec in ["hevc", "av1", "vp9"] {
            let found = left("1080p", 1080, codec, &labels);
            assert_eq!(found, ["1080p x264", "720p x265"], "{codec}");
        }
        assert_eq!(left("1080p", 1080, "h264", &labels), ["720p x265"]);
    }

    /// A browser doesn't say what it decodes: the label of what plays may.
    #[test]
    fn a_browser_goes_by_the_label() {
        let labels = ["1080p x264", "720p"];
        assert_eq!(left("1080p AV1", 1080, "", &labels), labels);
        assert_eq!(left("1080p x264", 1080, "", &labels), ["720p"]);
        assert_eq!(left("1080p", 1080, "", &labels), ["720p"]);
    }
}
