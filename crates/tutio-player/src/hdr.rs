//! The HDR of a film, and whether it goes out in HDR, by what mpv says of both (docs/smart-hdr.md).
//! What the screen is capable of, and what is done about it, is the app's to know.

use serde::Serialize;
use serde_json::Value;

/// The properties that change as a film's picture, or the one sent to the screen, starts or stops
/// being in HDR.
pub(crate) const OBSERVED: [&str; 2] = ["video-params/gamma", "video-target-params/gamma"];

/// The best kind of HDR a film has: one in Dolby Vision or HDR10+ usually has plain HDR10 under it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Hdr {
    DolbyVision,
    Hdr10Plus,
    Hdr10,
    Hlg,
}

impl Hdr {
    /// Of a film by its `track` (`current-tracks/video`) and its `picture` (`video-params`).
    pub(crate) fn of(track: &Value, picture: &Value) -> Option<Self> {
        let is = |name: &str, what: &str| picture[name] == what;
        // The container says so, or each frame does.
        if track["dolby-vision-profile"].is_u64() || is("colormatrix", "dolbyvision") {
            return Some(Self::DolbyVision);
        }
        if is("gamma", "hlg") {
            return Some(Self::Hlg);
        }
        // Each scene's brightness is only there when the film tells it.
        is("gamma", "pq").then(|| match picture["scene-max-r"].is_number() {
            true => Self::Hdr10Plus,
            false => Self::Hdr10,
        })
    }
}

/// Whether the picture goes out in HDR, by `video-target-params`.
pub(crate) fn goes_out(target: &Value) -> bool {
    ["pq", "hlg", "scrgb"].iter().any(|t| target["gamma"] == *t)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// What the libmpv the app ships answers for files of each kind, cut to what counts.
    #[test]
    fn each_kind_is_told_by_what_mpv_says_of_it() {
        let plain = json!({"codec": "hevc"});
        let pq = json!({"gamma": "pq", "colormatrix": "bt.2020-ncl", "max-cll": 1000.0});
        assert_eq!(Hdr::of(&plain, &pq), Some(Hdr::Hdr10));
        let plus = json!({"gamma": "pq", "max-cll": 1000.0, "scene-max-r": 600.0});
        assert_eq!(Hdr::of(&plain, &plus), Some(Hdr::Hdr10Plus));
        assert_eq!(Hdr::of(&plain, &json!({"gamma": "hlg"})), Some(Hdr::Hlg));
        assert_eq!(Hdr::of(&plain, &json!({"gamma": "bt.1886"})), None);
        // Nothing open.
        assert_eq!(Hdr::of(&Value::Null, &Value::Null), None);
    }

    #[test]
    fn dolby_vision_is_told_by_the_file_or_by_its_frames() {
        let track = json!({"codec": "hevc", "dolby-vision-profile": 8, "dolby-vision-level": 6});
        // With HDR10+ under it too, as some have.
        let plus = json!({"gamma": "pq", "scene-max-r": 600.0});
        assert_eq!(Hdr::of(&track, &plus), Some(Hdr::DolbyVision));
        let frames = json!({"gamma": "pq", "colormatrix": "dolbyvision"});
        assert_eq!(Hdr::of(&json!({}), &frames), Some(Hdr::DolbyVision));
    }

    #[test]
    fn hdr_goes_out_only_when_the_screen_is_sent_it() {
        assert!(goes_out(&json!({"gamma": "pq", "max-luma": 600.0})));
        assert!(!goes_out(&json!({"gamma": "gamma2.2"})));
        assert!(!goes_out(&Value::Null));
    }
}
