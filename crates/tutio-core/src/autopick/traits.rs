//! Facts read from an add-on's free-form stream labels: resolution, seeders, size, and
//! whether a link is a cinema recording or a torrent.

use crate::types::{Stream, StreamSource, is_web_url};

/// Facts read from an addon's free-form stream labels.
#[derive(Debug, Default, PartialEq)]
pub struct Traits {
    pub resolution: u32,
    pub seeders: Option<u32>,
    pub size_gb: Option<f64>,
    pub low_quality: bool,
    pub torrent: bool,
}

pub(super) fn label(s: &Stream) -> String {
    [
        s.name.as_deref(),
        s.title.as_deref(),
        s.description.as_deref(),
        s.behavior_hints.filename.as_deref(),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" \n ")
    .to_lowercase()
}

/// Number right after `marker` (e.g. "👤 42" → 42).
fn number_after(text: &str, marker: &str) -> Option<f64> {
    let start = text.find(marker)? + marker.len();
    let rest = text[start..].trim_start_matches([' ', ':', '\u{fe0f}']);
    let num: String = rest
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.' || *c == ',')
        .collect();
    parse_number(num.trim_end_matches(['.', ',']))
}

/// A number as labels write it, in either convention: "1,234" and "1.234.567" group
/// thousands, "1,5" and "4.37" have decimals, "1.234,5" and "1,234.5" have both (the last
/// separator is the decimal one). A single separator followed by exactly three digits groups
/// thousands ("1,234", "12.345"): sizes come with a unit chosen to keep them short, so a size
/// of "1.234 GB" doesn't occur, and seeders are whole.
fn parse_number(num: &str) -> Option<f64> {
    let Some(last) = num.rfind(['.', ',']) else {
        return num.parse().ok();
    };
    let grouped = |sep: char| {
        let mut parts = num.split(sep);
        parts.next().is_some_and(|p| (1..=3).contains(&p.len()))
            && parts.all(|p| p.len() == 3 && p.bytes().all(|b| b.is_ascii_digit()))
    };
    let (int, frac) = if num.contains('.') && num.contains(',') {
        (&num[..last], &num[last + 1..])
    } else if grouped(num.as_bytes()[last] as char) {
        (num, "")
    } else {
        (&num[..last], &num[last + 1..])
    };
    let int: String = int.chars().filter(char::is_ascii_digit).collect();
    format!("{int}.{frac}").trim_end_matches('.').parse().ok()
}

pub(super) fn has_word(text: &str, word: &str) -> bool {
    text.match_indices(word).any(|(i, _)| {
        let before = text[..i].chars().next_back();
        let after = text[i + word.len()..].chars().next();
        !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
    })
}

/// A language marker: a word matches whole ("ger" not in "Stranger", "vf" not in "vff"),
/// a flag emoji anywhere.
pub(super) fn has_marker(text: &str, marker: &str) -> bool {
    if marker.chars().any(char::is_alphanumeric) {
        has_word(text, marker)
    } else {
        text.contains(marker)
    }
}

/// Whether Tutio can play this link at all: a torrent, or a web address (an add-on's
/// `file:` path, `ytdl:` id or relative path is refused by the player).
pub(super) fn playable(s: &Stream) -> bool {
    match s.source() {
        StreamSource::Http(url) => is_web_url(url),
        StreamSource::Torrent { .. } | StreamSource::Magnet(_) => true,
        StreamSource::YouTube(_) | StreamSource::External(_) | StreamSource::Unsupported => false,
    }
}

pub fn traits(s: &Stream) -> Traits {
    let text = label(s);
    // A pixel count says what the file is; "4K" can be the source ("4K Remastered 1080p").
    let resolution = if has_word(&text, "2160p") {
        2160
    } else if has_word(&text, "1440p") {
        1440
    } else if has_word(&text, "1080p") {
        1080
    } else if has_word(&text, "720p") {
        720
    } else if ["480p", "576p", "360p"].iter().any(|w| has_word(&text, w)) {
        480
    } else if ["4k", "uhd"].iter().any(|w| has_word(&text, w)) {
        2160
    } else if has_word(&text, "fhd") {
        1080
    } else if has_word(&text, "sd") {
        480
    } else {
        0
    };
    // `.ts` at the end of a file name is a container (MPEG-TS), not a telesync.
    let tags = text
        .split(|c: char| c.is_whitespace())
        .map(|w| w.strip_suffix(".ts").unwrap_or(w))
        .collect::<Vec<_>>()
        .join(" ");
    // A label that names a real source isn't a cinema recording, even when a recording's word
    // is in it: that is the title (the film *Cam*, 2018) or a group's name.
    let real_source = [
        "web-dl", "webdl", "webrip", "web-rip", "bluray", "blu-ray", "bdrip", "brrip", "bdremux",
        "remux", "hdtv", "dvdrip", "uhdrip",
    ]
    .iter()
    .any(|w| has_word(&tags, w));
    let low_quality = !real_source
        && [
            "cam", "camrip", "hdcam", "ts", "hdts", "telesync", "tsrip", "telecine", "tc",
            "screener", "scr", "hdtc",
        ]
        .iter()
        .any(|w| has_word(&tags, w));
    let seeders = number_after(&text, "👤")
        .or_else(|| number_after(&text, "seeders"))
        .or_else(|| number_after(&text, "seeds"))
        .map(|n| n as u32);
    let size_gb = s
        .behavior_hints
        .video_size
        .map(|b| b as f64 / 1e9)
        .or_else(|| {
            let n = number_after(&text, "💾")?;
            let unit_at = text.find("💾")?;
            // By characters, not bytes: labels are full of multi-byte emoji.
            let tail: String = text[unit_at..].chars().take(14).collect();
            Some(if tail.contains("mb") { n / 1024.0 } else { n })
        });
    let torrent = matches!(
        s.source(),
        StreamSource::Torrent { .. } | StreamSource::Magnet(_)
    );
    Traits {
        resolution,
        seeders,
        size_gb,
        low_quality,
        torrent,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn http(name: &str, url: &str) -> Stream {
        serde_json::from_value(serde_json::json!({ "name": name, "url": url })).unwrap()
    }
    fn torrent(title: &str, hash: &str) -> Stream {
        serde_json::from_value(
            serde_json::json!({ "name": "Torrent", "title": title, "infoHash": hash }),
        )
        .unwrap()
    }

    #[test]
    fn reads_common_labels() {
        let t = traits(&torrent(
            "Movie.2023.1080p.WEB-DL\n👤 152 💾 2.4 GB ⚙️ Site",
            "a",
        ));
        assert_eq!(t.resolution, 1080);
        assert_eq!(t.seeders, Some(152));
        assert_eq!(t.size_gb, Some(2.4));
        assert!(t.torrent && !t.low_quality);
        let cam = traits(&torrent("Movie 2024 HDCAM x264 👤 900", "b"));
        assert!(cam.low_quality);
        // "ts" inside a word is not a telesync.
        assert!(!traits(&http("Shorts 4K", "https://x/1")).low_quality);
        assert_eq!(traits(&http("Shorts 4K", "https://x/1")).resolution, 2160);
        // The file's own resolution beats where it came from.
        assert_eq!(
            traits(&http("Movie 4K Remastered 1080p", "https://x/2")).resolution,
            1080
        );
        // A .ts file is a container, not a telesync; a TS release still is.
        assert!(!traits(&http("Site\nEpisode.01.ts", "https://x/3")).low_quality);
        assert!(traits(&http("Movie.2024.TS.x264", "https://x/4")).low_quality);
    }

    /// Thousands separators are read as such, decimal commas as decimals.
    #[test]
    fn numbers_with_separators_read_as_written() {
        let t = traits(&torrent("Movie 1080p\n👤 1,234 💾 1,5 GB", "a"));
        assert_eq!(t.seeders, Some(1234));
        assert_eq!(t.size_gb, Some(1.5));
        let t = traits(&torrent("Movie 1080p\n👤 12.345 💾 4.37 GB", "b"));
        assert_eq!(t.seeders, Some(12345));
        assert_eq!(t.size_gb, Some(4.37));
        let t = traits(&torrent("Movie 1080p\n👤 2,048,000 💾 1,024 MB", "c"));
        assert_eq!(t.seeders, Some(2_048_000));
        assert_eq!(t.size_gb, Some(1.0));
        let t = traits(&torrent("Movie 1080p\n💾 1.234,5 MB", "d"));
        assert!((t.size_gb.unwrap() - 1234.5 / 1024.0).abs() < 1e-9);
    }

    /// A cinema-recording word in the title (the film *Cam*, 2018) isn't the recording's tag
    /// when the label names a real source.
    #[test]
    fn a_title_that_says_cam_is_not_a_recording() {
        let film = traits(&torrent("Cam.2018.1080p.WEB-DL.x264\n👤 40", "a"));
        assert!(!film.low_quality);
        let film = traits(&torrent("Cam (2018) 720p BluRay", "b"));
        assert!(!film.low_quality);
        let recording = traits(&torrent("Movie 2024 HDCAM x264", "c"));
        assert!(recording.low_quality);
        let recording = traits(&torrent("Cam 2018 CAM", "d"));
        assert!(
            recording.low_quality,
            "no real source: still read as a recording"
        );
    }

    #[test]
    fn emoji_heavy_labels_never_panic() {
        let t = traits(&torrent("💾 4.37 gb 👤 12 🔗 torrentio ⚙️ 🇧🇷", "z"));
        assert_eq!(t.size_gb, Some(4.37));
        assert_eq!(t.seeders, Some(12));
        let t = traits(&torrent("💾 700 MB", "y"));
        assert!(t.size_gb.unwrap() < 1.0);
    }
}
