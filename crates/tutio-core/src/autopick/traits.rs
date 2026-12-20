//! Facts read from an add-on's free-form stream labels: resolution, seeders, size, and
//! whether a link is a cinema recording or a torrent.

use crate::types::{Stream, StreamSource, is_web_url};

/// Facts read from an addon's free-form stream labels.
#[derive(Debug, Default, PartialEq)]
pub struct Traits {
    /// Vertical resolution: 2160, 1440, 1080, 720, or 480 for any standard definition; 0 when
    /// the label doesn't say.
    pub resolution: u32,
    pub seeders: Option<u32>,
    pub size_gb: Option<f64>,
    /// A cinema recording (CAM, TS, screener).
    pub low_quality: bool,
    pub torrent: bool,
    /// Whether a debrid service already has the file (plays at once) or would first have to
    /// download it (usually never starts in time).
    pub cache: Cache,
    /// Where the file was ripped from (not a "source" in the glossary's sense).
    pub source: Release,
    /// Episodes and seasons the label names (`S01E03`, `1x03`, `S01-S03`, `Season 2`).
    pub episodes: EpisodeTags,
    /// A stereoscopic release (two pictures side by side or stacked).
    pub three_d: bool,
    pub av1: bool,
    /// Dolby Vision with no HDR10 layer to fall back on: wrong colours on most screens.
    pub dolby_vision_only: bool,
    /// HEVC in 10 bits: heavy for phones without a hardware decoder for it.
    pub hevc_10bit: bool,
}

/// What the debrid add-on says about its copy of the file.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Cache {
    #[default]
    Unknown,
    Cached,
    Uncached,
}

/// Where the file was ripped from, best first. Only a tie-breaker: the resolution and the
/// link's health matter far more.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Release {
    Remux,
    BluRay,
    WebDl,
    WebRip,
    Hdtv,
    Dvd,
    #[default]
    Unknown,
}

/// Episode tags found in a label: `(season, first episode, last episode)` for each `SxxEyy`
/// (a range for `S01E01-E03`), and `(first season, last season)` for season-only tags.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct EpisodeTags {
    pub episodes: Vec<(u32, u32, u32)>,
    pub seasons: Vec<(u32, u32)>,
}

/// How a link's label fits the episode that was asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EpisodeFit {
    /// Names the wanted episode (alone, in a range, or as the file of a pack).
    Match,
    /// Names other episodes only: it would play the wrong one.
    Mismatch,
    /// A whole-season pack that holds the wanted season.
    Pack,
    /// A pack of other seasons only.
    OtherSeason,
    /// Says nothing about episodes.
    Unknown,
}

impl EpisodeTags {
    /// How these tags fit the wanted episode. A tag naming episodes decides before one naming
    /// whole seasons: a pack whose file names another episode is a mismatch.
    pub fn fit(&self, season: u32, episode: u32) -> EpisodeFit {
        if self
            .episodes
            .iter()
            .any(|&(s, a, b)| s == season && (a..=b).contains(&episode))
        {
            EpisodeFit::Match
        } else if !self.episodes.is_empty() {
            EpisodeFit::Mismatch
        } else if self.seasons.iter().any(|&(a, b)| (a..=b).contains(&season)) {
            EpisodeFit::Pack
        } else if !self.seasons.is_empty() {
            EpisodeFit::OtherSeason
        } else {
            EpisodeFit::Unknown
        }
    }
}

/// Everything an add-on wrote about a stream, lower-cased, each field on its own line.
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

/// The digits and separators right after `marker` ("👤 1,234 💾" → "1,234"), without a
/// separator that only ends them, and the text that follows.
fn digits_after<'a>(text: &'a str, marker: &str) -> Option<(&'a str, &'a str)> {
    let start = text.find(marker)? + marker.len();
    let rest = text[start..].trim_start_matches([' ', ':', '\u{fe0f}']);
    let len = rest
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == ','))
        .unwrap_or(rest.len());
    let (digits, after) = rest.split_at(len);
    Some((digits.trim_end_matches(['.', ',']), after))
}

/// Number right after `marker` (e.g. "👤 42" → 42).
fn number_after(text: &str, marker: &str) -> Option<f64> {
    parse_number(digits_after(text, marker)?.0)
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

/// A size written after `marker` ("💾 1.5 GB", "💾 700 MB", "💾 1,2 TB"), in GB. Addons write
/// 1024-based units with either name (`GB`, `GiB`); a number with no unit is read as GB.
/// In GB and TB a lone separator is the decimal one ("2.345 GB" from a formatter that prints
/// bytes with three decimals): a thousand GB is written in TB.
fn size_after(text: &str, marker: &str) -> Option<f64> {
    let (digits, after) = digits_after(text, marker)?;
    let mut n = parse_number(digits)?;
    let unit: String = after
        .trim_start()
        .chars()
        .take_while(char::is_ascii_alphabetic)
        .collect();
    if matches!(unit.as_str(), "gb" | "gib" | "tb" | "tib" | "")
        && digits.matches(['.', ',']).count() == 1
    {
        n = digits.replace(',', ".").parse().unwrap_or(n);
    }
    Some(match unit.as_str() {
        "tb" | "tib" => n * 1024.0,
        "mb" | "mib" => n / 1024.0,
        "kb" | "kib" => n / (1024.0 * 1024.0),
        "b" => n / (1024.0 * 1024.0 * 1024.0),
        _ => n,
    })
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

/// A German release with the original audio along: "German DL", also with the audio codec in
/// between ("German.DTS.DL", "GERMAN.EAC3.DL"). The "DL" of a "WEB-DL", or of DebridLink's
/// "[DL+]", is no such thing.
pub(super) fn german_dual(text: &str) -> bool {
    text.lines().any(|line| {
        let words: Vec<&str> = line
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .collect();
        words.iter().position(|w| *w == "german").is_some_and(|g| {
            (g + 1..words.len()).any(|i| words[i] == "dl" && words[i - 1] != "web")
        })
    })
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

/// Reads a stream's labels (name, title, description, file name) into [`Traits`].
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
    // Zero is how some add-ons say "unknown": the label may still name the size.
    let size_gb = s
        .behavior_hints
        .video_size
        .filter(|&bytes| bytes > 0)
        .map(|b| b as f64 / 1e9)
        .or_else(|| size_after(&text, "💾"));
    let torrent = is_torrent(s);
    let any = |words: &[&str]| words.iter().any(|w| has_word(&text, w));
    let hdr = any(&["hdr", "hdr10", "hdr10plus"]);
    Traits {
        resolution,
        seeders,
        size_gb,
        low_quality,
        torrent,
        cache: cache(s.name.as_deref().unwrap_or_default()),
        source: release(&tags),
        episodes: episode_tags(&text),
        three_d: any(&["3d", "sbs", "hsbs", "half-sbs", "half-ou", "h-ou"]),
        av1: any(&["av1"]),
        dolby_vision_only: !hdr && any(&["dv", "dovi", "dolby vision", "dolbyvision"]),
        hevc_10bit: any(&["x265", "h265", "h.265", "hevc"])
            && any(&["10bit", "10-bit", "10 bit", "hi10", "hi10p"]),
    }
}

/// What a debrid addon says about its copy, in the link's name (the film's title is never
/// there, so "Instant Family" can't read as cached). Formats, from each addon's source:
/// - Torrentio, Jackettio: `[RD+] Torrentio` cached, `[RD download] Torrentio` not (codes RD,
///   PM, AD, DL, ED, OC, TB, Putio, HW);
/// - Comet: `[RD⚡]` cached, `[RD⬇️]` not;
/// - MediaFusion: `RD ⚡️` cached, `RD ⏳` not; StremThru: `⚡️ [RD]` cached.
///
/// An uncached mark wins, as in AIOStreams (which reads all of them).
fn cache(name: &str) -> Cache {
    let name = name.to_lowercase();
    let uncached = ["⏳", "⬇", "☁", " download]"]
        .iter()
        .any(|m| name.contains(m))
        || has_word(&name, "uncached");
    // `[RD+]`: a debrid service's code with a plus. Only known codes, so a `[HDR10+]` isn't one.
    let plus = DEBRID_CODES
        .iter()
        .any(|code| name.contains(&format!("[{code}+]")));
    if uncached {
        Cache::Uncached
    } else if plus || name.contains('⚡') || name.contains('🚀') || has_word(&name, "cached") {
        Cache::Cached
    } else {
        Cache::Unknown
    }
}

/// Debrid services' short codes, as Torrentio, Jackettio, Comet and MediaFusion write them.
const DEBRID_CODES: &[&str] = &[
    "rd", "pm", "ad", "dl", "ed", "oc", "tb", "trb", "putio", "hw", "pp", "pkp", "db", "dbr", "dr",
];

/// Whether the link is a torrent (played through the built-in engine).
pub(super) fn is_torrent(s: &Stream) -> bool {
    matches!(
        s.source(),
        StreamSource::Torrent { .. } | StreamSource::Magnet(_)
    )
}

fn release(tags: &str) -> Release {
    let any = |words: &[&str]| words.iter().any(|w| has_word(tags, w));
    // "web-rip" holds the word "web": the rips are looked for first.
    if any(&["remux", "bdremux"]) {
        Release::Remux
    } else if any(&["bluray", "blu-ray", "bdrip", "brrip", "uhdrip"]) {
        Release::BluRay
    } else if any(&["webrip", "web-rip", "webrip-dl"]) {
        Release::WebRip
    } else if any(&["web-dl", "webdl", "web"]) {
        Release::WebDl
    } else if any(&["hdtv", "pdtv", "hdtvrip", "tvrip"]) {
        Release::Hdtv
    } else if any(&["dvdrip", "dvd", "dvd5", "dvd9", "dvdscr"]) {
        Release::Dvd
    } else {
        Release::Unknown
    }
}

/// Episode and season tags: `s01e03`, `s01e01-e03`, `s01e01e02`, `1x03`, `s01`, `s01-s03`,
/// `season 2` (and the same word in the app's other languages).
fn episode_tags(text: &str) -> EpisodeTags {
    let c: Vec<char> = text.chars().collect();
    let mut tags = EpisodeTags::default();
    // A number of 1..=`max` digits at `i`, and where it ends.
    let number = |i: usize, max: usize| -> Option<(u32, usize)> {
        let n = c
            .get(i..)?
            .iter()
            .take_while(|ch| ch.is_ascii_digit())
            .count();
        if n == 0 || n > max {
            return None;
        }
        Some((c[i..i + n].iter().collect::<String>().parse().ok()?, i + n))
    };
    let ends = |i: usize| c.get(i).is_none_or(|ch| !ch.is_alphanumeric());
    let at = |i: usize, ch: char| c.get(i) == Some(&ch);
    let mut i = 0;
    while i < c.len() {
        if i > 0 && c[i - 1].is_alphanumeric() {
            i += 1;
            continue;
        }
        if c[i] == 's'
            && let Some((season, j)) = number(i + 1, 2)
        {
            if at(j, 'e')
                && let Some((first, mut k)) = number(j + 1, 3)
            {
                // A run of episodes, up to its last: s01e01-e03, s01e01-03, s01e01e02e03,
                // s01e01-e02-e03, s01e01-s01e03.
                let mut last = first;
                loop {
                    let mut r = k;
                    if at(r, '-') {
                        r += 1;
                    }
                    if at(r, 's')
                        && let Some((again, m)) = number(r + 1, 2)
                        && again == season
                        && at(m, 'e')
                    {
                        r = m;
                    }
                    if at(r, 'e') {
                        r += 1;
                    }
                    // The next number must end there or carry the run on ("e02e03").
                    match number(r, 3) {
                        Some((l, m)) if r > k && l > last && (ends(m) || at(m, 'e')) => {
                            last = l;
                            k = m;
                        }
                        _ => break,
                    }
                }
                if ends(k) {
                    tags.episodes.push((season, first, last));
                    i = k;
                    continue;
                }
            } else {
                // A season pack, maybe of several: s01-s03, s01-03.
                let mut last = season;
                let mut k = j;
                if at(j, '-') {
                    let r = if at(j + 1, 's') { j + 2 } else { j + 1 };
                    if let Some((l, m)) = number(r, 2)
                        && ends(m)
                        && l >= season
                    {
                        last = l;
                        k = m;
                    }
                }
                if ends(k) {
                    tags.seasons.push((season, last));
                    i = k;
                    continue;
                }
            }
        }
        // 1x03: two or three digits after the x, so "2x2" or a resolution isn't one.
        if let Some((season, j)) = number(i, 2)
            && at(j, 'x')
            && let Some((episode, k)) = number(j + 1, 3)
            && k - (j + 1) >= 2
            && ends(k)
        {
            tags.episodes.push((season, episode, episode));
            i = k;
            continue;
        }
        i += 1;
    }
    // "Season 2", "Temporada 2", and whole runs: "Seasons 1-3", "Temporadas 1 a 3",
    // "Staffel 1 bis 3".
    let number_at = |rest: &str| -> Option<(u32, usize)> {
        let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
        let after = rest[digits.len()..].chars().next();
        ((1..=2).contains(&digits.len()) && !after.is_some_and(char::is_alphanumeric))
            .then(|| Some((digits.parse().ok()?, digits.len())))
            .flatten()
    };
    for word in [
        "seasons",
        "season",
        "temporadas",
        "temporada",
        "saisons",
        "saison",
        "staffeln",
        "staffel",
    ] {
        for (start, _) in text.match_indices(word) {
            let end = start + word.len();
            let around = (
                text[..start].chars().next_back(),
                text[end..].chars().next(),
            );
            if around.0.is_some_and(char::is_alphanumeric)
                || around.1.is_some_and(char::is_alphabetic)
            {
                continue;
            }
            let rest = text[end..].trim_start_matches([' ', '.', '_', '-']);
            let Some((first, len)) = number_at(rest) else {
                continue;
            };
            let more = rest[len..].trim_start_matches([' ', '.', '_']);
            let last = ["-", "–", "to ", "a ", "al ", "à ", "bis "]
                .iter()
                .find_map(|joint| more.strip_prefix(joint))
                .and_then(|r| number_at(r.trim_start_matches([' ', '.', '_'])))
                .map(|(n, _)| n)
                .filter(|n| *n >= first)
                .unwrap_or(first);
            tags.seasons.push((first, last));
        }
    }
    tags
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
        // Three decimals in GB are decimals, not thousands.
        let t = traits(&torrent("Movie 1080p\n👤 1.234 💾 2.345 GB", "e"));
        assert_eq!(t.seeders, Some(1234));
        assert_eq!(t.size_gb, Some(2.345));
        let t = traits(&torrent("Movie 1080p\n💾 1,250 TB", "f"));
        assert_eq!(t.size_gb, Some(1.25 * 1024.0));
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

    #[test]
    fn reads_episode_tags() {
        let tags = |label: &str| traits(&http(label, "https://x/1")).episodes;
        assert_eq!(tags("Show.S01E03.1080p.WEB-DL").episodes, [(1, 3, 3)]);
        assert_eq!(tags("Show S01E01-E03 720p").episodes, [(1, 1, 3)]);
        assert_eq!(tags("Show.s01e01e02.mkv").episodes, [(1, 1, 2)]);
        assert_eq!(tags("Show 1x03 HDTV").episodes, [(1, 3, 3)]);
        assert_eq!(tags("Show S02 1080p").seasons, [(2, 2)]);
        assert_eq!(tags("Show S01-S03 Complete").seasons, [(1, 3)]);
        assert_eq!(tags("Show Season 4 Complete").seasons, [(4, 4)]);
        assert_eq!(tags("Série Temporada 2 Dublado").seasons, [(2, 2)]);
        // Runs of episodes, up to their last.
        assert_eq!(tags("Show.S01E01-E02-E03.1080p").episodes, [(1, 1, 3)]);
        assert_eq!(tags("Show S01E01-02-03 720p").episodes, [(1, 1, 3)]);
        assert_eq!(tags("Show.S01E01E02E03.mkv").episodes, [(1, 1, 3)]);
        assert_eq!(tags("Show S01E01-S01E03 1080p").episodes, [(1, 1, 3)]);
        assert_eq!(tags("Show.S01E05-720p").episodes, [(1, 5, 5)]);
        assert_eq!(tags("Show.S01E05-1080p").episodes, [(1, 5, 5)]);
        // Runs of seasons, in any language.
        assert_eq!(tags("Show Season 1-3 Complete").seasons, [(1, 3)]);
        assert_eq!(tags("Show Seasons 1 - 3 1080p").seasons, [(1, 3)]);
        assert_eq!(tags("Série Temporadas 1 a 5 Dublado").seasons, [(1, 5)]);
        assert_eq!(tags("Série Saisons 2 à 4").seasons, [(2, 4)]);
        assert_eq!(tags("Serie Staffel 1 bis 3 German").seasons, [(1, 3)]);
        assert_eq!(tags("Show Season 2 A Story").seasons, [(2, 2)]);
        // Nothing that only looks like one.
        for label in [
            "Movie 1920x1080 x264 DTS 5.1",
            "S.W.A.T. 2017 1080p",
            "Shorts 4K",
            "Movie 2x2 Edition",
            "Seasons Greetings 1080p",
        ] {
            assert_eq!(tags(label), EpisodeTags::default(), "{label}");
        }
    }

    #[test]
    fn german_dual_language_releases() {
        let dual = |label: &str| german_dual(&label.to_lowercase());
        for label in [
            "Movie.2023.German.DL.1080p.BluRay.x264",
            "Movie.2023.German.DTS.DL.1080p.BluRay",
            "Movie.2023.GERMAN.AC3.DL.2160p.WEB.h265",
            "Movie 2023 German EAC3 DL 1080p",
        ] {
            assert!(dual(label), "{label}");
        }
        for label in [
            "Movie.2023.German.1080p.WEB-DL.h264",
            "[DL+] Torrentio\nMovie.2023.German.1080p",
            "Movie.2023.1080p.WEB-DL\nGerman",
            "Movie.2023.DL.German.1080p",
        ] {
            assert!(!dual(label), "{label}");
        }
    }

    #[test]
    fn episode_fit() {
        let fit = |label: &str, s, e| traits(&http(label, "https://x/1")).episodes.fit(s, e);
        assert_eq!(fit("Show.S04E01.1080p", 4, 1), EpisodeFit::Match);
        assert_eq!(fit("Show.S04E01.1080p", 4, 2), EpisodeFit::Mismatch);
        assert_eq!(fit("Show.S04E01.1080p", 3, 1), EpisodeFit::Mismatch);
        assert_eq!(fit("Show S04E01-E08 1080p", 4, 5), EpisodeFit::Match);
        assert_eq!(fit("Show S04 1080p", 4, 2), EpisodeFit::Pack);
        assert_eq!(fit("Show S01-S05 1080p", 4, 2), EpisodeFit::Pack);
        assert_eq!(fit("Show S03 1080p", 4, 2), EpisodeFit::OtherSeason);
        assert_eq!(fit("Show 1080p", 4, 2), EpisodeFit::Unknown);
        // A season pack whose file names the episode.
        assert_eq!(
            fit("Show.S04.1080p.WEB-DL\nShow.S04E02.mkv", 4, 2),
            EpisodeFit::Match
        );
        assert_eq!(
            fit("Show.S04.1080p.WEB-DL\nShow.S04E03.mkv", 4, 2),
            EpisodeFit::Mismatch
        );
    }

    /// The cache marks of each debrid addon, as their source code writes them.
    #[test]
    fn reads_debrid_cache_marks() {
        let cache = |name: &str| traits(&http(name, "https://x/1")).cache;
        for name in [
            "[RD+] Torrentio\n1080p",
            "[Putio+] Torrentio\n4k",
            "[TB+] Torrentio\n720p",
            "[RD⚡] Comet 1080p",
            "MediaFusion 🧲 RD ⚡\u{fe0f} 1080p",
            "⚡\u{fe0f} [RD]\nTorz\n1080p",
            "[RD+] Jackettio 1080p",
        ] {
            assert_eq!(cache(name), Cache::Cached, "{name}");
        }
        for name in [
            "[RD download] Torrentio\n1080p",
            "[AD download] Torrentio\n720p",
            "[RD⬇\u{fe0f}] Comet 1080p",
            "MediaFusion 🧲 RD ⏳ 1080p",
        ] {
            assert_eq!(cache(name), Cache::Uncached, "{name}");
        }
        for name in ["[RD] Jackettio 1080p", "Torrentio\n1080p", "4K [HDR10+]"] {
            assert_eq!(cache(name), Cache::Unknown, "{name}");
        }
        // The title is not the name: a film called "Instant Family" says nothing.
        let film: Stream = serde_json::from_value(serde_json::json!({
            "name": "Site\n1080p", "title": "Instant Family cached 2018", "url": "https://x/2"
        }))
        .unwrap();
        assert_eq!(traits(&film).cache, Cache::Unknown);
    }

    #[test]
    fn reads_sizes_in_any_unit() {
        let size = |label: &str| traits(&torrent(label, "a")).size_gb.unwrap();
        assert!((size("👤 3 💾 1.2 TB") - 1228.8).abs() < 1e-9);
        assert!((size("👤 3 💾 700 MB") - 700.0 / 1024.0).abs() < 1e-9);
        assert!((size("👤 3 💾 2 GiB") - 2.0).abs() < 1e-9);
        assert!(size("👤 3 💾 512 kB") < 0.001);
        assert!((size("💾 4.37 GB ⚙️ mbtorrent") - 4.37).abs() < 1e-9);
    }

    /// Some add-ons send `videoSize: 0` for a size they don't know. That is no size: the one
    /// in the label still counts, and a film isn't taken for a "1080p in 300 MB" fake.
    #[test]
    fn a_video_size_of_zero_is_no_size() {
        let sized = |label: &str, bytes: u64| -> Option<f64> {
            let s: Stream = serde_json::from_value(serde_json::json!({
                "name": "Torrent", "title": label, "infoHash": "a",
                "behaviorHints": { "videoSize": bytes }
            }))
            .unwrap();
            traits(&s).size_gb
        };
        assert_eq!(sized("Movie 1080p 💾 4.37 GB", 0), Some(4.37));
        assert_eq!(sized("Movie 1080p", 0), None);
        // A real size still wins over the label.
        assert_eq!(sized("Movie 1080p 💾 4.37 GB", 2_000_000_000), Some(2.0));
    }

    #[test]
    fn reads_release_and_format() {
        let t = |label: &str| traits(&http(label, "https://x/1"));
        assert_eq!(t("Movie.2024.1080p.WEB-DL.x264").source, Release::WebDl);
        assert_eq!(t("Movie.2024.1080p.WEB.h264-GRP").source, Release::WebDl);
        assert_eq!(t("Movie 2024 1080p WEB-Rip").source, Release::WebRip);
        assert_eq!(t("Movie 2160p BluRay REMUX").source, Release::Remux);
        assert_eq!(t("Movie 1080p BDRip").source, Release::BluRay);
        assert_eq!(t("Show S01E01 HDTV").source, Release::Hdtv);
        assert_eq!(t("Movie 1080p").source, Release::Unknown);
        assert!(t("Movie 2160p DV").dolby_vision_only);
        assert!(!t("Movie 2160p DV HDR10").dolby_vision_only);
        assert!(!t("Movie 2160p DVDRip").dolby_vision_only);
        assert!(t("Movie 1080p AV1").av1);
        assert!(t("Movie 1080p x265 10bit").hevc_10bit);
        assert!(!t("Movie 1080p x265").hevc_10bit);
        assert!(t("Movie 1080p 3D HSBS").three_d);
        assert!(t("Movie 1080p Half-SBS").three_d);
        assert!(!t("Movie 1080p").three_d);
    }
}
