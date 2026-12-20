//! The automatic source choice as it shipped before the 2026-12-19 round ("v1"), frozen
//! verbatim (only its imports, visibility and the parts the evaluation doesn't use changed)
//! so the evaluation can compare the current ranking against it on the same scenarios.
//! Do not "fix" this file: it is the baseline.
#![allow(dead_code, clippy::all)]

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use tutio_core::autopick::{AddonStat, Found};
use tutio_core::types::{Stream, StreamSource, is_web_url};

/// What picture the person prefers. Default: up to 1080p (fast to start, looks great).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Quality {
    /// The sharpest picture available, 4K included.
    Best,
    /// 1080p first; 4K only when nothing else plays.
    #[default]
    #[serde(alias = "1080")]
    Fhd,
    /// Data saver: 720p first.
    #[serde(alias = "720")]
    Hd,
}

/// Whether torrents may be tried. Default: yes, scored on health like any other link.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TorrentPolicy {
    #[default]
    Allow,
    /// Direct links first; torrents only when nothing direct exists.
    Avoid,
    /// Never use torrents.
    Never,
}

#[derive(Debug, Clone, Default)]
pub struct Prefs {
    pub quality: Quality,
    /// Lower-case markers that mean "in my language" (e.g. `dublado`, `pt-br`, `🇧🇷`).
    pub lang_markers: Vec<String>,
    pub torrents: TorrentPolicy,
    /// Skip files known to be bigger than this many GB.
    pub max_size_gb: Option<f64>,
    /// Drop cinema recordings (CAM/TS/screener) instead of only ranking them last.
    pub hide_low_quality: bool,
    /// Lower-case words that rule a link out (e.g. `3d`, `hdr10+`).
    pub exclude_words: Vec<String>,
}

impl Prefs {
    /// Markers for an app language code (`pt-BR`, `es`…); English needs none. Words match
    /// whole (see [`has_marker`]). No "DL": it is also the end of every "WEB-DL", and a German
    /// dual-language release says "German DL", which "german" already finds.
    pub fn for_language(quality: Quality, language: &str) -> Self {
        let markers: &[&str] = match language {
            "pt-BR" | "pt" => &[
                "dublado",
                "dual",
                "pt-br",
                "ptbr",
                "português",
                "portugues",
                "portuguese",
                "🇧🇷",
                "nacional",
            ],
            "es" => &[
                "latino",
                "castellano",
                "español",
                "espanol",
                "spanish",
                "🇪🇸",
                "🇲🇽",
                "dual",
            ],
            "fr" => &[
                "french",
                "français",
                "vff",
                "vf",
                "truefrench",
                "multi",
                "🇫🇷",
            ],
            "de" => &["german", "deutsch", "ger", "🇩🇪", "multi"],
            _ => &[],
        };
        Self {
            quality,
            lang_markers: markers.iter().map(|s| s.to_string()).collect(),
            ..Self::default()
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    pub stream: Stream,
    pub addon_url: String,
    pub addon_name: String,
    pub score: f64,
    /// Detected vertical resolution (0 = unknown), shown in the player while trying.
    pub resolution: u32,
}

/// Facts read from an addon's free-form stream labels.
#[derive(Debug, Default, PartialEq)]
pub struct Traits {
    pub resolution: u32,
    pub seeders: Option<u32>,
    pub size_gb: Option<f64>,
    pub low_quality: bool,
    pub torrent: bool,
}

fn label(s: &Stream) -> String {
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

fn has_word(text: &str, word: &str) -> bool {
    text.match_indices(word).any(|(i, _)| {
        let before = text[..i].chars().next_back();
        let after = text[i + word.len()..].chars().next();
        !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
    })
}

/// A language marker: a word matches whole ("ger" not in "Stranger", "vf" not in "vff"),
/// a flag emoji anywhere.
fn has_marker(text: &str, marker: &str) -> bool {
    if marker.chars().any(char::is_alphanumeric) {
        has_word(text, marker)
    } else {
        text.contains(marker)
    }
}

/// Whether Tutio can play this link at all: a torrent, or a web address (an add-on's
/// `file:` path, `ytdl:` id or relative path is refused by the player).
fn playable(s: &Stream) -> bool {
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

fn quality_points(q: Quality, res: u32) -> f64 {
    match (q, res) {
        (Quality::Best, 2160) => 40.0,
        (Quality::Best, 1440) => 37.0,
        (Quality::Best, 1080) => 34.0,
        (Quality::Best, 720) => 22.0,
        (Quality::Fhd, 1080) => 40.0,
        (Quality::Fhd, 1440) => 35.0,
        (Quality::Fhd, 2160) => 28.0,
        (Quality::Fhd, 720) => 26.0,
        (Quality::Hd, 720) => 40.0,
        (Quality::Hd, 1080) => 30.0,
        (Quality::Hd, 1440) => 12.0,
        (Quality::Hd, 2160) => 4.0,
        (Quality::Hd, 480) => 24.0,
        (_, 480) => 8.0,
        _ => 16.0, // unknown: often fine, never preferred over a labelled match
    }
}

/// Score one stream. Higher is better; anything that can't play here is `None`.
pub fn score(
    s: &Stream,
    index_in_addon: usize,
    position: usize,
    stat: Option<&AddonStat>,
    prefs: &Prefs,
) -> Option<f64> {
    if !playable(s) {
        return None;
    }
    let t = traits(s);
    let text = label(s);
    if t.torrent && prefs.torrents == TorrentPolicy::Never {
        return None;
    }
    if t.low_quality && prefs.hide_low_quality {
        return None;
    }
    if let (Some(max), Some(gb)) = (prefs.max_size_gb, t.size_gb)
        && gb > max
    {
        return None;
    }
    if prefs
        .exclude_words
        .iter()
        .any(|w| !w.is_empty() && has_word(&text, w))
    {
        return None;
    }
    let mut points = quality_points(prefs.quality, t.resolution);
    if t.low_quality {
        points -= 60.0;
    }
    if t.torrent && prefs.torrents == TorrentPolicy::Avoid {
        points -= 45.0;
    }
    if t.torrent {
        match t.seeders {
            Some(0) => points -= 30.0,
            Some(n) => points += (6.0 * (1.0 + n as f64).ln()).min(24.0),
            None => {}
        }
        // Huge remuxes take ages to buffer over peers.
        match t.size_gb {
            Some(gb) if gb > 40.0 => points -= 18.0,
            Some(gb) if gb > 20.0 => points -= 8.0,
            _ => {}
        }
    } else {
        // Direct/debrid links start fast and seek instantly.
        points += 14.0;
    }
    if !prefs.lang_markers.is_empty() && prefs.lang_markers.iter().any(|m| has_marker(&text, m)) {
        points += 15.0;
    }
    if let Some(st) = stat {
        points += (st.rate() - 0.5) * 40.0;
        if st.avg_ms > 0.0 {
            points += ((9000.0 - st.avg_ms) / 1000.0).clamp(-8.0, 8.0);
        }
    }
    // Addons usually sort their own best first; the person's addon order breaks ties.
    points -= (index_in_addon as f64 * 0.4).min(6.0);
    points -= position as f64 * 0.5;
    Some(points)
}

fn identity(s: &Stream) -> String {
    match s.source() {
        StreamSource::Torrent {
            info_hash,
            file_idx,
        } => format!(
            "t:{}:{}",
            info_hash.to_lowercase(),
            file_idx.unwrap_or(u32::MAX)
        ),
        StreamSource::Magnet(m) => format!("m:{m}"),
        StreamSource::Http(u) => format!("h:{u}"),
        _ => String::new(),
    }
}

/// Rank every playable stream best-first. Consecutive tries are spread across addons, so one
/// addon that is down today can't burn every attempt.
pub fn rank(found: &[Found], stats: &HashMap<String, AddonStat>, prefs: &Prefs) -> Vec<Candidate> {
    let mut seen = HashSet::new();
    let mut pool: Vec<Candidate> = Vec::new();
    for f in found {
        for (i, s) in f.streams.iter().enumerate() {
            let Some(points) = score(s, i, f.position, stats.get(&f.addon_url), prefs) else {
                continue;
            };
            if !seen.insert(identity(s)) {
                continue;
            }
            pool.push(Candidate {
                resolution: traits(s).resolution,
                stream: s.clone(),
                addon_url: f.addon_url.clone(),
                addon_name: f.addon_name.clone(),
                score: points,
            });
        }
    }
    pool.sort_by(|a, b| b.score.total_cmp(&a.score));
    // "Avoid torrents": every direct link first, however low its score; torrents only after.
    if prefs.torrents == TorrentPolicy::Avoid {
        let (direct, torrents): (Vec<_>, Vec<_>) =
            pool.into_iter().partition(|c| !traits(&c.stream).torrent);
        let mut out = spread(direct);
        out.extend(spread(torrents));
        return out;
    }
    spread(pool)
}

/// Greedy re-order of a list sorted best first: each pick pays a small penalty per earlier
/// pick from the same addon, so one addon's links don't fill every attempt.
fn spread(mut pool: Vec<Candidate>) -> Vec<Candidate> {
    let mut picked: HashMap<String, u32> = HashMap::new();
    let mut out = Vec::with_capacity(pool.len());
    while !pool.is_empty() {
        let (best, _) = pool
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let n = picked.get(&c.addon_url).copied().unwrap_or(0) as f64;
                (i, c.score - 10.0 * n)
            })
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .expect("pool is not empty");
        let c = pool.remove(best);
        *picked.entry(c.addon_url.clone()).or_default() += 1;
        out.push(c);
    }
    out
}
