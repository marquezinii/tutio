//! Facts read from an add-on's free-form stream labels: resolution, seeders, size, and
//! whether a link is a cinema recording or a torrent.

use super::container::picture_class;
use super::looks::same_server;
use crate::types::{Stream, StreamSource, is_web_url};

/// Facts read from an addon's free-form stream labels.
#[derive(Debug, Default, PartialEq)]
pub struct Traits {
    /// Vertical resolution: 2160, 1440, 1080, 720, or 480 for any standard definition; 0 when
    /// the label doesn't say.
    pub resolution: u32,
    /// The resolution is only a word ("Full HD"), not a pixel count: sites write it on 720p too.
    pub vague: bool,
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
    /// Any kind of HDR, Dolby Vision included.
    pub hdr: bool,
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
    /// They come only from the form add-ons use to repeat what was asked (`T04·E21`): a word
    /// on the source, not on the other labels.
    pub asked: bool,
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
    let text = [
        s.name.as_deref(),
        s.title.as_deref(),
        s.description.as_deref(),
        s.behavior_hints.filename.as_deref(),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" \n ")
    .to_lowercase();
    without_age(text)
}

/// The label without a release's age ("📅 3d", "age: 23h"), which would read as a 3D film.
fn without_age(mut text: String) -> String {
    for mark in ["📅", "age:"] {
        let mut from = 0;
        while let Some(at) = text[from..].find(mark).map(|i| from + i + mark.len()) {
            let rest = text[at..].trim_start_matches([' ', '\u{fe0f}']);
            let start = text.len() - rest.len();
            let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
            if digits > 0 && rest[digits..].starts_with(['d', 'h']) {
                text.replace_range(start..start + digits + 1, "");
            }
            from = at;
        }
    }
    text
}

/// What the label says of the sound: without the parts that list subtitles ("📝 🇧🇷 / 🇪🇸",
/// "Legendas: Português", "SUB ITA"), up to where the sound is named again on the same line.
pub(super) fn sound_of(text: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    for line in text.lines() {
        let marks = [
            "📝",
            "subs /",
            "subs:",
            "subtitles:",
            "legenda:",
            "legendas:",
        ];
        let mut line = line.to_owned();
        if let Some(at) = marks.iter().filter_map(|m| line.find(m)).min() {
            let again = ["áudio", "audio"]
                .iter()
                .filter_map(|a| line[at..].find(a))
                .min();
            let rest = again.map_or(String::new(), |i| line[at + i..].to_owned());
            line = format!("{} {rest}", &line[..at]);
        }
        for word in ["sub", "subs"] {
            let named = line.match_indices(word).find(|&(i, _)| {
                let open = line[..i]
                    .chars()
                    .next_back()
                    .is_none_or(|c| !c.is_alphanumeric());
                open && line[i + word.len()..].starts_with([' ', '.', '_', '-'])
            });
            if let Some((i, _)) = named {
                let after = i + word.len() + 1;
                let language = line[after..]
                    .find(|c: char| !c.is_alphabetic())
                    .map_or(line.len(), |n| after + n);
                line.replace_range(i..language, " ");
            }
        }
        out.push(line);
    }
    out.join("\n")
}

/// Whether the label says that only the subtitles are in Portuguese.
pub(super) fn subtitled_only(text: &str) -> bool {
    let word = |w: &str| w == "leg" || w.starts_with("legendad");
    text.split(|c: char| !c.is_alphanumeric()).any(word)
        && !["dublado", "dual", "nacional"]
            .iter()
            .any(|m| has_word(text, m))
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
    read(s, &label(s))
}

/// [`traits`], from the stream's [`label`].
pub(super) fn read(s: &Stream, text: &str) -> Traits {
    let (resolution, vague) = resolution(text);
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
    let seeders = number_after(text, "👤")
        .or_else(|| number_after(text, "👥"))
        .or_else(|| number_after(text, "seeders"))
        .or_else(|| number_after(text, "seeds"))
        .map(|n| n as u32);
    // Zero is how some add-ons say "unknown": the label may still name the size.
    let size_gb = s
        .behavior_hints
        .video_size
        .filter(|&bytes| bytes > 0)
        .map(|b| b as f64 / 1e9)
        .or_else(|| size_after(text, "💾"))
        .or_else(|| {
            text.split_once("📦")
                .and_then(|(_, after)| loose_size(after))
        })
        .or_else(|| loose_size(text));
    let torrent = is_torrent(s);
    let any = |words: &[&str]| words.iter().any(|w| has_word(text, w));
    let (hdr, dolby_vision_only) = hdr(text);
    Traits {
        resolution,
        vague,
        seeders,
        size_gb,
        low_quality,
        torrent,
        cache: cache_of(s),
        source: release(&tags),
        episodes: episode_tags(text),
        three_d: any(&["3d", "hsbs", "half-sbs", "h-sbs", "half-ou", "h-ou"]),
        av1: any(&["av1"]),
        hdr,
        dolby_vision_only,
        hevc_10bit: any(&["x265", "h265", "h.265", "hevc"])
            && any(&["10bit", "10-bit", "10 bit", "hi10", "hi10p"]),
    }
}

/// Whether a label says the picture is in HDR, and whether that is Dolby Vision alone, with no HDR10
/// layer under it.
pub(super) fn hdr(text: &str) -> (bool, bool) {
    let any = |words: &[&str]| words.iter().any(|w| has_word(text, w));
    let plain = any(&["hdr", "hdr10", "hdr10p", "hdr10plus", "hlg"]);
    let dolby_vision = any(&["dv", "dovi", "dolby vision", "dolbyvision"]);
    (plain || dolby_vision, dolby_vision && !plain)
}

/// The picture's height class a label names. A frame ("1280×534") is measured on the file, so it
/// beats a badge; a pixel count says what the file is, while "4K" can be the source ("4K
/// Remastered 1080p"). True when it is only a word ([`Traits::vague`]).
fn resolution(text: &str) -> (u32, bool) {
    if let Some((width, height)) = frame(text) {
        return (picture_class(width, height), false);
    }
    let any = |words: &[&str]| words.iter().any(|w| has_word(text, w));
    for usual in [2160, 1440, 1080, 720] {
        if has_word(text, &format!("{usual}p")) {
            return (usual, false);
        }
    }
    if any(&["480p", "540p", "576p", "360p"]) {
        (480, false)
    } else if let Some(lines) = odd_lines(text) {
        (lines, false)
    } else if any(&["4k", "uhd", "ultra hd", "ultrahd"]) {
        (2160, false)
    } else if any(&["fhd", "full hd", "fullhd"]) {
        (1080, true)
    } else if has_word(text, "sd") {
        (480, false)
    } else if has_word(text, "hd") {
        (720, true)
    } else {
        (0, true)
    }
}

/// The sides of a frame written `1920x804` or `1280×534`.
fn frame(text: &str) -> Option<(u32, u32)> {
    text.match_indices(['x', '×']).find_map(|(i, x)| {
        let digits = |s: &str| (3..=4).contains(&s.len()).then(|| s.parse::<u32>().ok())?;
        let before = &text[..i];
        let start = before.rfind(|c: char| !c.is_ascii_digit()).map_or(0, |at| {
            at + before[at..].chars().next().map_or(1, char::len_utf8)
        });
        let after = &text[i + x.len()..];
        let end = after
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(after.len());
        let whole = !before[..start].ends_with(char::is_alphanumeric)
            && !after[end..].starts_with(char::is_alphanumeric);
        let (width, height) = (digits(&before[start..])?, digits(&after[..end])?);
        (whole && width > height && height >= 200).then_some((width, height))
    })
}

/// The class of a height written as the file has it (`404p`, `534p`, `796p`): wide films are
/// cut short of their class's usual count.
fn odd_lines(text: &str) -> Option<u32> {
    text.split(|c: char| !c.is_alphanumeric()).find_map(|word| {
        let digits = word.strip_suffix('p')?;
        let lines: u32 = (3..=4)
            .contains(&digits.len())
            .then(|| digits.parse().ok())??;
        match lines {
            200..=519 => Some(480),
            520..=779 => Some(720),
            780..=1200 => Some(1080),
            1201..=1599 => Some(1440),
            1600..=2200 => Some(2160),
            _ => None,
        }
    })
}

/// A size with no mark of its own ("1080P / 1.8 GB", "~838 MB"), in GB: the first number right
/// before a unit. In a file's name it is stuck to what comes before ("x264.1.4GB").
fn loose_size(text: &str) -> Option<f64> {
    ["gb", "gib", "mb", "mib", "tb"]
        .iter()
        .flat_map(|unit| text.match_indices(unit).map(move |(i, _)| (i, *unit)))
        .filter(|&(i, unit)| {
            // "10 mbps" and "8 mb/s" are speeds.
            let after = &text[i + unit.len()..];
            !after.starts_with(char::is_alphanumeric) && !after.starts_with("/s")
        })
        .filter_map(|(i, unit)| {
            let number = last_number(text[..i].trim_end_matches(' '))?;
            let gb = match unit {
                "tb" => number * 1024.0,
                "mb" | "mib" => number / 1024.0,
                _ => number,
            };
            // More than any pack: misread.
            (gb < 2048.0).then_some((i, gb))
        })
        .min_by_key(|&(i, _)| i)
        .map(|(_, gb)| gb)
}

/// The number `text` ends with, with its decimals. What stands before a point may belong to
/// something else: a year, a codec ("h.264"), another number ("5.1.2.4").
fn last_number(text: &str) -> Option<f64> {
    let digits = |s: &str| s.len() - s.trim_end_matches(|c: char| c.is_ascii_digit()).len();
    let decimals = &text[text.len() - digits(text)..];
    if decimals.is_empty() {
        return None;
    }
    let before = &text[..text.len() - decimals.len()];
    let alone = || decimals.parse().ok();
    let Some(whole) = before.strip_suffix(['.', ',']) else {
        return alone();
    };
    let int = &whole[whole.len() - digits(whole)..];
    let ahead = whole[..whole.len() - int.len()].chars().next_back();
    let codec = ["264", "265"].contains(&int);
    if !(1..=3).contains(&int.len()) || codec || ahead.is_some_and(char::is_alphanumeric) {
        return alone();
    }
    format!("{int}.{decimals}").parse().ok()
}

/// [`Traits::cache`] alone.
pub(super) fn cache_of(s: &Stream) -> Cache {
    cache(
        s.name.as_deref().unwrap_or_default(),
        s.description.as_deref().unwrap_or_default(),
    )
}

/// What a debrid addon says about its copy, in the link's name (the film's title is never
/// there, so "Instant Family" can't read as cached). Formats, from each addon's source:
/// - Torrentio, Jackettio: `[RD+] Torrentio` cached, `[RD download] Torrentio` not (codes RD,
///   PM, AD, DL, ED, OC, TB, Putio, HW);
/// - Comet: `[RD⚡]` cached, `[RD⬇️]` not;
/// - MediaFusion: `RD ⚡️` cached, `RD ⏳` not; StremThru: `⚡️ [RD]` cached.
///
/// An uncached mark wins, as in AIOStreams (which reads all of them), whose own formatters
/// write the person's library as ☁ beside the cache's mark, 1080p as "🚀 FHD", and the state in
/// the description ("⚡Ready", "❌ Not Ready": of a plain web link too, where it means nothing).
fn cache(name: &str, description: &str) -> Cache {
    let (name, description) = (name.to_lowercase(), description.to_lowercase());
    if description.contains("not ready") {
        return if description.contains("web link") {
            Cache::Unknown
        } else {
            Cache::Uncached
        };
    }
    if description.contains("⚡ready") {
        return Cache::Cached;
    }
    let rocket = name.replace("🚀 fhd", "").contains('🚀');
    let uncached =
        ["⏳", "⬇", " download]"].iter().any(|m| name.contains(m)) || has_word(&name, "uncached");
    // `[RD+]`: a debrid service's code with a plus. Only known codes, so a `[HDR10+]` isn't one.
    let plus = DEBRID_CODES
        .iter()
        .any(|code| name.contains(&format!("[{code}+]")));
    if uncached {
        Cache::Uncached
    } else if plus || name.contains('⚡') || rocket || has_word(&name, "cached") {
        Cache::Cached
    } else if name.contains('☁') {
        Cache::Uncached
    } else {
        Cache::Unknown
    }
}

/// Debrid services' short codes, as Torrentio, Jackettio, Comet and MediaFusion write them.
const DEBRID_CODES: &[&str] = &[
    "rd", "pm", "ad", "dl", "ed", "oc", "tb", "trb", "putio", "hw", "pp", "pkp", "db", "dbr", "dr",
];

/// Whether a debrid service may be the one that answers for this link: by a mark of its copy, a
/// service's code (`[RD] …`, with no word on the copy) or a service's name in the address. In
/// doubt it is: asking for such a link may start a download on the person's account.
pub(super) fn maybe_debrid(s: &Stream) -> bool {
    let name = s.name.as_deref().unwrap_or_default().to_lowercase();
    let coded = |code: &&str| {
        let after = name.split(&format!("[{code}")).nth(1);
        after.is_some_and(|rest| !rest.starts_with(|c: char| c.is_alphanumeric()))
    };
    let named = |text: &str| {
        let services = [
            "debrid",
            "premiumize",
            "torbox",
            "offcloud",
            "put.io",
            "putio",
        ];
        services.iter().any(|service| text.contains(service))
    };
    cache_of(s) != Cache::Unknown
        || s.info_hash.is_some()
        || DEBRID_CODES.iter().any(coded)
        || named(&name)
        || s.url.as_ref().is_some_and(|u| named(&u.to_lowercase()))
}

/// Whether the next episode may be opened from this source before its turn comes, behind the one
/// playing (Predictive Preloading, `docs/predictive-preloading.md`). Not from a debrid copy that
/// isn't known to be there: asking would start a download on the person's account, for an episode
/// they may not get to. Nor from one that needs request headers of its own: the player would send
/// them (often a key) with whatever it opens meanwhile. `beside`: the source of a film that still
/// needs its server, which is not asked for a second one.
pub fn opens_ahead(s: &Stream, beside: Option<&Stream>) -> bool {
    if beside.is_some_and(|film| same_server(film, s)) {
        return false;
    }
    if is_torrent(s) {
        return true;
    }
    let asked = s.behavior_hints.proxy_headers.as_ref();
    let asked = asked.and_then(|h| h.get("request")?.as_object());
    matches!(s.source(), StreamSource::Http(_))
        && asked.is_none_or(|headers| headers.is_empty())
        && (!maybe_debrid(s) || cache_of(s) == Cache::Cached)
}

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

/// What joins the first and the last of a run, in the app's languages.
const JOINTS: &[&str] = &[
    "-", "–", "~", "&", "+", "to", "a", "à", "ao", "até", "e", "y", "al", "bis", "et", "und",
];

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
    // The `e` of "s04 e21" and "t04·e21", past what stands between the two.
    let episode_mark = |j: usize| {
        let gap = c[j.min(c.len())..]
            .iter()
            .take_while(|ch| matches!(ch, ' ' | '.' | '·' | '_' | '-' | ':'))
            .count();
        (gap <= 3 && at(j + gap, 'e') && number(j + gap + 1, 3).is_some()).then_some(j + gap)
    };
    let blank = |i: usize| {
        let i = i.min(c.len());
        i + c[i..].iter().take_while(|ch| **ch == ' ').count()
    };
    // Past a joint with room around it, and whether it is a word ("e01 - e10", "e01 to e10",
    // "e01 ao 10") or only lists what comes next ("e01, e02", "e01 & e02").
    enum Joint {
        Dash,
        Word,
        List,
    }
    let joint = |k: usize| -> Option<(usize, Joint)> {
        let at_joint = blank(k);
        let (after, kind) = match c.get(at_joint)? {
            '-' | '~' | '–' => (at_joint + 1, Joint::Dash),
            '&' | '+' | ',' => (at_joint + 1, Joint::List),
            _ => {
                let word: String = c[at_joint..]
                    .iter()
                    .take_while(|ch| ch.is_alphabetic())
                    .collect();
                if at_joint == k || !JOINTS.contains(&word.as_str()) {
                    return None;
                }
                (at_joint + word.chars().count(), Joint::Word)
            }
        };
        let next = blank(after);
        (next > at_joint).then_some((next, kind))
    };
    let whole = |i: usize| {
        number(i, 3).filter(|&(_, m)| {
            let decimal = at(m, '.') && c.get(m + 1).is_some_and(char::is_ascii_digit);
            ends(m) && !decimal
        })
    };
    // Where a run that began with episode `first` goes on: at the `e`, at the `s` of its season,
    // or at a bare number where it can only be the last episode ("e01 - 24", not "e05 - 12
    // Monkeys").
    let run_on = |k: usize, first: u32| {
        let (next, kind) = joint(k)?;
        let episode = |i: usize| at(i, 'e') && number(i + 1, 3).is_some();
        let named = at(next, 's') && number(next + 1, 2).is_some_and(|(_, m)| episode(m));
        let bare = match kind {
            Joint::Word => true,
            Joint::Dash => first == 1,
            Joint::List => false,
        } && whole(next).is_some_and(|(n, _)| n > first);
        (episode(next) || named || bare).then_some(next)
    };
    // The run of episodes at the `e` in `j`: its first, its last, where it ends, and whether
    // something that may be its end was left unread.
    let run = |season: u32, j: usize| -> Option<(u32, u32, usize, bool)> {
        let (first, mut k) = number(j + 1, 3)?;
        // Up to its last: s01e01-e03, s01e01-03, s01e01e02e03, s01e01-e02-e03, s01e01-s01e03.
        let mut last = first;
        loop {
            let mut r = run_on(k, first).unwrap_or(k);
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
        let unread = joint(k).is_some_and(|(next, _)| whole(next).is_some());
        ends(k).then_some((first, last, k, unread))
    };
    // `t04·e21`, Portuguese for the same: add-ons write there the episode asked for, so it
    // only speaks when the file's own name says nothing.
    let mut asked = Vec::new();
    let mut i = 0;
    while i < c.len() {
        if i > 0 && c[i - 1].is_alphanumeric() {
            i += 1;
            continue;
        }
        if c[i] == 't'
            && let Some((season, j)) = number(i + 1, 2)
            && let Some(j) = episode_mark(j)
            && let Some((first, last, k, unread)) = run(season, j)
        {
            if !unread {
                asked.push((season, first, last));
            }
            i = k;
            continue;
        }
        if c[i] == 's'
            && let Some((season, j)) = number(i + 1, 2)
        {
            let mark = episode_mark(j).unwrap_or(j);
            if at(mark, 'e')
                && let Some((first, last, k, unread)) = run(season, mark)
            {
                // "S04 E05 - 12…": it may be a run or a title. The season is sure.
                if unread && mark != j {
                    tags.seasons.push((season, season));
                } else {
                    tags.episodes.push((season, first, last));
                }
                i = k;
                continue;
            }
            if !at(mark, 'e') {
                // A season pack, maybe of several: s01-s03, s01-03, s01 - s03 (never "s01 - 03",
                // which is how anime releases write episode 3).
                let mut last = season;
                let mut k = j;
                let glued = at(j, '-').then(|| if at(j + 1, 's') { j + 2 } else { j + 1 });
                let apart = joint(j).and_then(|(next, _)| at(next, 's').then_some(next + 1));
                if let Some(r) = glued.or(apart)
                    && let Some((l, m)) = number(r, 2)
                    && ends(m)
                    && l >= season
                {
                    last = l;
                    k = m;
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
    // "4ª Temporada", "4th Season", and runs: "1ª a 5ª Temporada", "1 a 5ª Temporada", "1ª, 2ª e
    // 3ª Temporada", "1ª até a 5ª Temporada".
    let words: Vec<&str> = text.split_whitespace().collect();
    let bare = |word: &str| -> Option<u32> {
        let word = word.trim_end_matches(',');
        (1..=2).contains(&word.len()).then(|| word.parse().ok())?
    };
    let ordinal = |word: &str| -> Option<u32> {
        let word = word.trim_end_matches(',');
        ["ª", "º", "a", "st", "nd", "rd", "th"]
            .iter()
            .find_map(|end| word.strip_suffix(end))
            .and_then(bare)
    };
    for (i, word) in words.iter().enumerate().skip(1) {
        if !["temporada", "season"].contains(&word.trim_end_matches(['.', ',', ')', ']'])) {
            continue;
        }
        let Some(last) = ordinal(words[i - 1]) else {
            continue;
        };
        let (mut first, mut at) = (last, i - 1);
        // A joint whose other end can't be read says that there is more than this one.
        let mut unread = false;
        while at > 0 {
            let comma = words[at - 1].ends_with(',');
            let joints = (0..2)
                .take_while(|n| at > *n && JOINTS.contains(&words[at - 1 - n]))
                .count();
            if !comma && joints == 0 {
                break;
            }
            let before = at.checked_sub(if comma { 1 } else { joints + 1 });
            match before.and_then(|b| Some((b, ordinal(words[b]).or_else(|| bare(words[b]))?))) {
                Some((b, n)) if n <= first => (first, at) = (n, b),
                _ => {
                    unread = at == i - 1;
                    break;
                }
            }
        }
        if !unread {
            tags.seasons.push((first, last));
        }
    }
    if tags.episodes.is_empty() && tags.seasons.is_empty() {
        tags.asked = !asked.is_empty();
        tags.episodes = asked;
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

    /// Labels as Brazilian web add-ons write them (seen in real answers, December 2026).
    #[test]
    fn reads_labels_of_web_add_ons() {
        let read = |label: &str| traits(&http(label, "https://x/1"));
        // The frame says what the file is, whatever the badge says.
        let t =
            read("Site 1080p\n🎞️ 1280×534 · H.264 · 1.7 Mbps\n📦 ~1.75 GB · HTTP MP4 · ⏱️ 2h28m");
        assert_eq!((t.resolution, t.size_gb), (720, Some(1.75)));
        let t = read("Site\n720p\n🎞️ 1920x804 · 4.2 Mbps\n📦 ~838 MB · HTTP MP4");
        assert_eq!(t.resolution, 1080);
        assert!((t.size_gb.unwrap() - 838.0 / 1024.0).abs() < 1e-9);
        for (label, resolution) in [
            ("Fonte Full HD", 1080),
            ("Filme FullHD Dublado", 1080),
            ("DUBLADO 5.1 MKV BLURAY ULTRA HD", 2160),
            ("DUBLADO 1080P FULL HD", 1080),
            ("Embed 404p", 480),
            ("Embed 796p", 1080),
            ("Embed 534p", 720),
            // A standard small format, not a 720p cut short.
            ("Show.E05.540p-NEXT", 480),
            // Square pictures (old series, anime): their class is their height's.
            ("Site 1080p\n1440×1080 · H.264", 1080),
            ("Show (BD 1440x1080 HEVC)", 1080),
            ("Show 960x720", 720),
            ("Film 2880x2160", 2160),
            ("Show 720x576", 480),
            ("Site HD", 720),
            ("Site Auto", 0),
            ("Movie x264 HDTV", 0),
        ] {
            assert_eq!(read(label).resolution, resolution, "{label}");
        }
        // Peers and sizes without the usual marks.
        let t = traits(&torrent("Site 1080p\n📦 11.59 GB · MKV · 👥 15", "a"));
        assert_eq!((t.seeders, t.size_gb), (Some(15), Some(11.59)));
        let t = traits(&torrent("BluRay 1080p | MKV | 11.6 GB | Dual Áudio", "b"));
        assert_eq!(t.size_gb, Some(11.6));
        let t = traits(&torrent("DUBLADO MP4 1080P / 800 MB", "c"));
        assert_eq!(t.size_gb, Some(800.0 / 1024.0));
        // Sizes stuck to the rest of a file's name.
        for (label, gb) in [
            ("Movie.2023.1080p.x264.1.4GB-GRP", 1.4),
            ("Movie.2023.1.4GB.WEBRip", 1.4),
            ("Movie.2019.2GB.WEBRip", 2.0),
            ("Movie.DDP5.1.2.4GB", 2.4),
            ("Movie.H.264.3GB", 3.0),
            ("Movie.720p.x264.700MB-GRP", 700.0 / 1024.0),
            ("Movie.720p.H.264.700MB-GRP", 700.0 / 1024.0),
            ("Movie 1080p 983.43 MB", 983.43 / 1024.0),
            ("Movie.x264.9GB\n📦 1.4 GB", 1.4),
        ] {
            let read = traits(&torrent(label, "d")).size_gb.expect(label);
            assert!((read - gb).abs() < 1e-6, "{label}: {read}");
        }
        // Nor is a speed.
        assert_eq!(read("Site 1080p · 8 Mb/s").size_gb, None);
        assert_eq!(read("Site 1080p · 12.5 MB/s · 📦 2 GB").size_gb, Some(2.0));
        // A bit rate is no size, and a marked size wins over a loose one.
        assert_eq!(read("Site 1080p 10 Mbps 5.1").size_gb, None);
        assert_eq!(read("Pack 50 GB 1080p 💾 2 GB").size_gb, Some(2.0));
        assert!(read("DUBLADO MP4 HDCAM GRAVADO NO CINEMA").low_quality);
    }

    /// `T04·E21` is how Portuguese labels say it. Add-ons write there the episode that was
    /// asked for, next to the file's own name: the file's word goes first.
    #[test]
    fn reads_portuguese_episode_tags() {
        let fit = |label: &str| traits(&http(label, "https://x/1")).episodes.fit(4, 21);
        for label in [
            "Série\n🌀 T04·E21",
            "Série\n📺 T04 E21",
            "Serie T4E21",
            "Show S04 E21",
            "Show S04.E21 720p",
        ] {
            assert_eq!(fit(label), EpisodeFit::Match, "{label}");
        }
        assert_eq!(fit("Série\n🌀 T04·E20"), EpisodeFit::Mismatch);
        assert_eq!(
            fit("Show.S04E20.1080p.mkv\n🥏 T04·E21"),
            EpisodeFit::Mismatch
        );
        assert_eq!(fit("Show.S04.1080p.WEB-DL\n🥏 T04·E21"), EpisodeFit::Pack);
        assert_eq!(fit("Show 4ª Temporada 1080p"), EpisodeFit::Pack);
        assert_eq!(fit("Show 3ª Temporada 1080p"), EpisodeFit::OtherSeason);
        assert_eq!(fit("Show 4th Season"), EpisodeFit::Pack);
        // The Portuguese form runs too, and a run may name its last episode with no `e`.
        for label in [
            "Serie T04E01-E24 1080p Castellano",
            "Serie T4 E01 ao E24",
            "Show S04 E01 - 24 1080p",
            "Show S04 E01 ao 24",
            "Show S04 E20 & E21",
            "Show S04 E19, E20, E21",
        ] {
            assert_eq!(fit(label), EpisodeFit::Match, "{label}");
        }
        // Words after a dash are a title, not a run; one that can't be read is a season's pack.
        assert_eq!(fit("Show S04 E05 - 99 Problems"), EpisodeFit::Pack);
        assert_eq!(fit("Show S04E05 - 5.1 1080p"), EpisodeFit::Mismatch);
        for label in [
            "Show S01 - S05 Complete 1080p",
            "Show S01 a S05",
            "Show 1 a 5ª Temporada",
            "Show 1ª até a 5ª Temporada",
            "Show 3ª + 4ª Temporada",
        ] {
            assert_eq!(fit(label), EpisodeFit::Pack, "{label}");
        }
        assert_eq!(
            fit("Show S2 - 05"),
            EpisodeFit::OtherSeason,
            "an anime's episode 5"
        );
        assert_eq!(fit("Assista a 3ª Temporada"), EpisodeFit::Unknown);
        // A film's name is no tag.
        assert_eq!(fit("T2 Trainspotting 1080p"), EpisodeFit::Unknown);
        // Whole runs, the number first.
        for label in [
            "Show 1ª a 5ª Temporada Completa Dublado 1080p",
            "Show 1ª à 8ª Temporada",
            "Show 3ª, 4ª e 5ª Temporada",
            "Show 1st to 5th Season",
            "Show 1ª - 5ª Temporada",
        ] {
            assert_eq!(fit(label), EpisodeFit::Pack, "{label}");
        }
        assert_eq!(fit("Show 1ª a 3ª Temporada"), EpisodeFit::OtherSeason);
        // Runs of episodes with room around them.
        for label in [
            "Show S04 E01 - E24 1080p",
            "Show S04 E20 to E22",
            "Show S04 E01 ao E24",
            "Show S04E01 - S04E24",
        ] {
            assert_eq!(fit(label), EpisodeFit::Match, "{label}");
        }
        assert_eq!(fit("Show S04 E20 - 1080p"), EpisodeFit::Mismatch);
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
    /// AIOStreams' own formatters: the library mark beside the cache's, a rocket that is part of
    /// the resolution, the state in the description, the age of a release in days.
    #[test]
    fn reads_aggregator_labels() {
        let of = |name: &str, description: &str| {
            traits(
                &serde_json::from_value(serde_json::json!({
                    "name": name, "description": description, "url": "https://x/1"
                }))
                .unwrap(),
            )
        };
        assert_eq!(of("[TB☁️⚡] AIOStreams 1080p", "").cache, Cache::Cached);
        assert_eq!(of("[TB☁️⏳] AIOStreams 1080p", "").cache, Cache::Uncached);
        assert_eq!(of("[TB☁️] AIOStreams 1080p", "").cache, Cache::Uncached);
        assert_eq!(of("🚀 FHD", "❌ Not Ready").cache, Cache::Uncached);
        assert_eq!(of("🚀 FHD", "⚡Ready").cache, Cache::Cached);
        assert_eq!(of("🚀 FHD", "").cache, Cache::Unknown);
        assert_eq!(
            of("🚀 FHD", "❌ Not Ready 💻 Web Link").cache,
            Cache::Unknown
        );
        assert!(!of("[TB⚡] 1080p", "Show.S02E05 💾 2.4 GB 📅 3d").three_d);
        assert!(!of("[TB⚡] 1080p", "Show.S02E05 | Age: 3d").three_d);
        assert!(
            !of("Show.S01E01.1080p.SBS.WEB-DL", "").three_d,
            "a broadcaster"
        );
        for label in [
            "Film 1080p 3D",
            "Film 3D SBS",
            "Film HSBS 1080p",
            "Film Half-SBS",
        ] {
            assert!(of(label, "").three_d, "{label}");
        }
        // "SD" says what it is as well as "480p" does.
        assert!(!of("Site SD", "").vague && of("Site Full HD", "").vague);
    }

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
        assert!(!t("Movie 2160p DV HDR10P").dolby_vision_only);
        assert!(!t("Movie 2160p DVDRip").dolby_vision_only);
        for hdr in [
            "4K HDR",
            "2160p HDR10+",
            "2160p HLG",
            "2160p DV",
            "2160p DoVi HDR10",
        ] {
            assert!(t(hdr).hdr, "{hdr}");
        }
        for sdr in ["Movie 2160p SDR", "Movie 1080p HDRip", "Movie DVDRip"] {
            assert!(!t(sdr).hdr, "{sdr}");
        }
        assert!(t("Movie 1080p AV1").av1);
        assert!(t("Movie 1080p x265 10bit").hevc_10bit);
        assert!(!t("Movie 1080p x265").hevc_10bit);
        assert!(t("Movie 1080p 3D HSBS").three_d);
        assert!(t("Movie 1080p Half-SBS").three_d);
        assert!(!t("Movie 1080p").three_d);
    }

    #[test]
    fn only_what_costs_nobody_anything_opens_before_its_turn() {
        let opens = |json| opens_ahead(&serde_json::from_value(json).unwrap(), None);
        let hash = "a".repeat(40);
        for ahead in [
            serde_json::json!({"name": "Site 1080p", "url": "https://site.example/e2.mkv"}),
            serde_json::json!({"name": "[RD+] Torrentio 1080p", "url": "https://a.example/e2"}),
            serde_json::json!({"name": "Torrentio 1080p", "infoHash": hash}),
            serde_json::json!({"url": format!("magnet:?xt=urn:btih:{hash}")}),
            serde_json::json!({"url": "https://site.example/e2.mkv", "behaviorHints": {"proxyHeaders": {"request": {}}}}),
        ] {
            assert!(opens(ahead.clone()), "{ahead}");
        }
        for waits in [
            serde_json::json!({"name": "[RD download] Torrentio", "url": "https://a.example/e2"}),
            serde_json::json!({"name": "[RD] Says nothing of its copy", "url": "https://a.example/e2"}),
            serde_json::json!({"url": "https://site.example/e2.mkv", "behaviorHints": {"proxyHeaders": {"request": {"Authorization": "Bearer k"}}}}),
            serde_json::json!({"ytId": "abc"}),
            serde_json::json!({"externalUrl": "https://netflix.example"}),
        ] {
            assert!(!opens(waits.clone()), "{waits}");
        }
    }

    /// Some servers let one viewer in at a time. A debrid service is no such server.
    #[test]
    fn a_film_still_loading_has_its_server_to_itself() {
        let source = |json| serde_json::from_value::<Stream>(json).unwrap();
        let web = |url: &str| source(serde_json::json!({ "url": url }));
        let debrid = |n: u32| {
            let url = format!("https://a.example/e{n}");
            source(serde_json::json!({"name": "[RD+] Torrentio", "url": url}))
        };
        let hash = "a".repeat(40);
        let pack = |file: u32| source(serde_json::json!({"infoHash": hash, "fileIdx": file}));
        let film = web("https://site.example/e1.mkv");
        assert!(!opens_ahead(
            &web("https://site.example:443/e2.mkv"),
            Some(&film)
        ));
        for (next, film) in [
            (web("https://site.example/e2.mkv"), None),
            (web("https://site.example:8443/e2.mkv"), Some(&film)),
            (web("https://other.example/e2.mkv"), Some(&film)),
            (debrid(2), Some(&debrid(1))),
            (pack(2), Some(&pack(1))),
        ] {
            assert!(opens_ahead(&next, film), "{next:?} beside {film:?}");
        }
    }
}
