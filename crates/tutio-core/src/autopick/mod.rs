//! Automatic source choice: the "it just plays" mode.
//!
//! People install several addons; some have the title, some don't, some are slow, some are
//! broken today. Instead of making them pick from a wall of links, Tutio gathers every addon's
//! streams for a short window, scores each one and returns them best-first. The player tries
//! them in order and moves on by itself when one fails, reporting back so the next choice is
//! smarter.
//!
//! What a score weighs, roughly from most to least:
//! - whether the link can work at all: the right episode, a debrid copy that is ready (not one
//!   the service would first have to download), a torrent with peers, no cinema recording;
//! - the picture the person asked for, and the language: their own (or the original), never a
//!   dub in a third language;
//! - what this device learned: how each addon's direct and torrent links played here, and the
//!   very links that failed or played lately (the past fades in days, see [`History`]);
//! - continuity: the next episode prefers the release the last one played from;
//! - small things: where the file was ripped from, formats this device decodes badly.
//!
//! `docs/autopick.md` explains the design, its limits and the evaluation that measures it.

mod browser;
mod gather;
mod traits;

pub use browser::{BrowserCaps, Unplayable, browser_playable, browser_url_allowed};
pub use gather::{Gathered, Timing, gather};
pub use traits::{Cache, EpisodeFit, EpisodeTags, Release, Traits, traits};

use std::collections::{HashMap, HashSet, VecDeque};

use serde::{Deserialize, Serialize};

use crate::types::{Stream, StreamSource};
use traits::{german_dual, has_marker, has_word, is_torrent, label, playable};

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

/// The link the previous episode played from. The next episode prefers the same release:
/// same language and picture, and often the same season pack, already partly downloaded.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Binge {
    pub addon_url: String,
    /// The addon's `behaviorHints.bingeGroup` for that link.
    pub binge_group: Option<String>,
    pub info_hash: Option<String>,
}

/// What a score follows: the person's settings, their language's markers, and the title being
/// played (its episode, the release the last one played from, the kind of device).
#[derive(Debug, Clone, Default)]
pub struct Prefs {
    pub quality: Quality,
    /// Lower-case markers that mean "in my language" (e.g. `dublado`, `pt-br`, `🇧🇷`).
    pub lang_markers: Vec<String>,
    /// Markers that only may mean it (`dual`, `multi`: two languages, which ones unsaid): they
    /// count a little, and not at all next to another language's marker ("Dual Audio 🇬🇧 /
    /// 🇵🇹" is no Spanish dub).
    pub weak_markers: Vec<String>,
    /// Markers of a dub in some other language (`rus`, `latino`, `🇮🇹`...): such a link is for
    /// someone else, unless it also has [`keep_markers`](Self::keep_markers).
    pub foreign_markers: Vec<String>,
    /// Markers that the person's language or the original audio is in there too (their own
    /// language, English, `multi`, `dual`).
    pub keep_markers: Vec<String>,
    pub torrents: TorrentPolicy,
    /// Skip files known to be bigger than this many GB.
    pub max_size_gb: Option<f64>,
    /// Drop cinema recordings (CAM/TS/screener) instead of only ranking them last.
    pub hide_low_quality: bool,
    /// Lower-case words that rule a link out (e.g. `3d`, `hdr10+`).
    pub exclude_words: Vec<String>,
    /// The episode wanted, `(season, episode)`: links naming other episodes are never tried.
    pub episode: Option<(u32, u32)>,
    pub binge: Option<Binge>,
    /// A phone or tablet: AV1, Dolby Vision and 10-bit HEVC often decode badly there.
    pub mobile: bool,
}

/// Language groups: the markers that say a link is in that language. Words match whole (see
/// [`has_marker`]). No "DL": it is also the end of every "WEB-DL", and a German dual-language
/// release says "German DL", which "german" already finds. `dual` and `multi` say the original
/// audio comes along, so they never count against a link.
const LANGUAGES: &[(&str, &[&str])] = &[
    (
        "pt",
        &[
            "dublado",
            "dual",
            "pt-br",
            "ptbr",
            "português",
            "portugues",
            "portuguese",
            "🇧🇷",
            // Torrentio shows every Portuguese release, Brazilian dubs included, with this flag.
            "🇵🇹",
            "nacional",
        ],
    ),
    (
        "es",
        &[
            "latino",
            "castellano",
            "español",
            "espanol",
            "spanish",
            "🇪🇸",
            "🇲🇽",
            "dual",
        ],
    ),
    (
        "fr",
        &[
            "french",
            "français",
            "vff",
            "vf",
            "vostfr",
            "truefrench",
            "multi",
            "🇫🇷",
        ],
    ),
    ("de", &["german", "deutsch", "ger", "🇩🇪", "multi"]),
    ("it", &["italian", "italiano", "ita", "🇮🇹", "multi"]),
    ("en", &["english", "eng", "🇬🇧", "🇺🇸"]),
];

/// Markers that say two languages are in there, or subtitles in one, without saying the audio
/// is that one.
const WEAK_MARKERS: &[&str] = &["dual", "multi", "vostfr"];

/// Dubs in languages Tutio has no group for: they only ever count against a link. No language
/// that is usually a show's original (Japanese, Korean...): that audio is what people want.
const OTHER_DUBS: &[&str] = &[
    "rus",
    "russian",
    "🇷🇺",
    "ukr",
    "ukrainian",
    "🇺🇦",
    "polish",
    "lektor",
    "🇵🇱",
    "hindi",
    "🇮🇳",
    "tamil",
    "telugu",
    "turkish",
    "🇹🇷",
    "hungarian",
    "🇭🇺",
    "czech",
    "🇨🇿",
];

/// The language group of an app language or audio code (`pt-BR`, `pob`, `spa`, `fre`...).
fn language_group(code: &str) -> Option<&'static str> {
    Some(match code.trim().to_lowercase().as_str() {
        "pt" | "pt-br" | "pt_br" | "pob" | "por" | "pt-pt" => "pt",
        "es" | "es-419" | "es-mx" | "spa" | "esp" => "es",
        "fr" | "fre" | "fra" => "fr",
        "de" | "ger" | "deu" => "de",
        "it" | "ita" => "it",
        "en" | "eng" | "en-us" | "en-gb" => "en",
        _ => return None,
    })
}

/// The language group the person listens in: the first audio language they listed (Settings →
/// Playback) that Tutio knows, else the app's language, else English.
pub fn listening_language(app_language: &str, audio_langs: Option<&str>) -> &'static str {
    audio_langs
        .and_then(|langs| langs.split(',').find_map(language_group))
        .or_else(|| language_group(app_language))
        .unwrap_or("en")
}

impl Prefs {
    /// Language markers for a language group or code (`pt-BR`, `es`, `en`...). English earns no
    /// bonus (most links are in English and say nothing), but a dub in a third language still
    /// counts against a link for everyone.
    pub fn for_language(quality: Quality, language: &str) -> Self {
        let own = language_group(language).unwrap_or("en");
        let group = |g: &str| {
            LANGUAGES
                .iter()
                .find(|(code, _)| *code == g)
                .map(|(_, m)| *m)
                .unwrap_or_default()
        };
        let strings = |m: &[&str]| m.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let (weak_markers, lang_markers): (Vec<String>, Vec<String>) = if own == "en" {
            Default::default()
        } else {
            strings(group(own))
                .into_iter()
                .partition(|m| WEAK_MARKERS.contains(&m.as_str()))
        };
        let mut keep_markers = strings(group(own));
        keep_markers.extend(strings(group("en")));
        // (German releases say "German DL" when the original comes along: see `german_dual`.)
        keep_markers.extend(["dual", "multi"].map(String::from));
        let mut foreign_markers: Vec<String> = LANGUAGES
            .iter()
            .filter(|(code, _)| *code != own && *code != "en")
            .flat_map(|(_, m)| m.iter())
            .chain(OTHER_DUBS)
            .filter(|m| !keep_markers.iter().any(|k| k == *m))
            .map(|m| m.to_string())
            .collect();
        foreign_markers.dedup();
        Self {
            quality,
            lang_markers,
            weak_markers,
            foreign_markers,
            keep_markers,
            ..Self::default()
        }
    }
}

/// How an addon has behaved here: decayed success/failure counts and time to first frame.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct AddonStat {
    pub ok: f64,
    pub fail: f64,
    pub avg_ms: f64,
}

impl AddonStat {
    /// Laplace-smoothed success rate: an unknown addon starts at 0.5.
    pub fn rate(&self) -> f64 {
        (self.ok + 1.0) / (self.ok + self.fail + 2.0)
    }
}

/// How one link played here lately (counts already faded with time).
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct SourceStat {
    pub ok: f64,
    pub fail: f64,
}

/// What this device remembers, as the store hands it over (already faded with time).
#[derive(Debug, Clone, Default)]
pub struct History {
    /// By [`addon_key`] (an addon's direct and torrent links apart), or by the bare addon URL
    /// for history recorded before they were told apart.
    pub addons: HashMap<String, AddonStat>,
    /// By [`source_key`].
    pub sources: HashMap<String, SourceStat>,
}

impl History {
    /// The addon's record for this kind of link, else its older record for all its links.
    pub fn addon(&self, url: &str, torrent: bool) -> Option<&AddonStat> {
        self.addons
            .get(&addon_key(url, torrent))
            .or_else(|| self.addons.get(url))
    }
}

/// Key of an addon's record for one kind of link: a debrid addon's direct links can be
/// instant while its torrents crawl, and one must not drag the other down.
pub fn addon_key(addon_url: &str, torrent: bool) -> String {
    format!("{addon_url}|{}", if torrent { "torrent" } else { "direct" })
}

/// Stable identity of a link, the same the player uses (`streamKey`): a web address (a debrid
/// link that also names its torrent is the link), else the torrent and file.
pub fn source_key(s: &Stream) -> String {
    match s.source() {
        StreamSource::Torrent {
            info_hash,
            file_idx,
        } => hash_key(info_hash, file_idx),
        StreamSource::Magnet(m) | StreamSource::Http(m) => m.to_owned(),
        _ => String::new(),
    }
}

/// Key of a torrent's file, as [`source_key`] writes it.
pub fn hash_key(info_hash: &str, file_idx: Option<u32>) -> String {
    format!(
        "{}:{}",
        info_hash.to_lowercase(),
        file_idx.unwrap_or(u32::MAX)
    )
}

/// Season and episode from a series id like `tt0944947:2:5` (the last two parts), as the
/// player reads it. Only IMDb and TMDB ids number episodes by season: anime ids
/// (`kitsu:12345:5`, `mal:20:5`) count episodes alone, and their small ids would read as a
/// season, so any other scheme gives none.
pub fn episode_of(id: &str) -> Option<(u32, u32)> {
    let parts: Vec<&str> = id.split(':').collect();
    let seasonal = parts[0].starts_with("tt") || parts[0] == "tmdb";
    if parts.len() < 3 || !seasonal {
        return None;
    }
    let season: u32 = parts[parts.len() - 2].parse().ok()?;
    let episode: u32 = parts[parts.len() - 1].parse().ok()?;
    (season <= 100).then_some((season, episode))
}

/// Which file of a pack an episode is, by its id: the season, when the id has one, and the
/// episode. `kitsu:1376:12` is episode 12 of the show 1376: read as a season, no file would be
/// it and the largest one would play.
pub fn episode_in_pack(id: &str) -> Option<(Option<u32>, u32)> {
    let parts: Vec<&str> = id.split(':').collect();
    let [.., season, episode] = parts.as_slice() else {
        return None;
    };
    let episode = episode.parse().ok()?;
    match parts.len() {
        // `tmdb:1399:1:2`: the show, then the season.
        4.. => Some((Some(season.parse().ok()?), episode)),
        3 if parts[0].starts_with("tt") => Some((Some(season.parse().ok()?), episode)),
        3 => Some((None, episode)),
        _ => None,
    }
}

/// One addon's streams, with its place in the person's addon order.
#[derive(Debug, Clone)]
pub struct Found {
    pub addon_url: String,
    pub addon_name: String,
    pub position: usize,
    pub streams: Vec<Stream>,
    pub elapsed_ms: u64,
}

/// A stream worth trying, under the add-on it came from; [`rank`] returns them best first.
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

/// At most this many links of one addon are looked at: an addon that answers with thousands
/// must not stall the choice (its own best come first anyway).
const MAX_PER_ADDON: usize = 250;

/// A score from which a link is worth playing at once: what the person asked for, from a link
/// that should start. [`gather`] stops waiting for slow addons sooner once one is in.
pub const GOOD_ENOUGH: f64 = 45.0;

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

/// Points for where the file was ripped from: a tie-breaker between links alike otherwise.
fn release_points(r: Release) -> f64 {
    match r {
        Release::Remux | Release::BluRay | Release::WebDl => 3.0,
        Release::WebRip => 1.0,
        Release::Unknown => 0.0,
        Release::Hdtv => -3.0,
        Release::Dvd => -5.0,
    }
}

/// Where a stream came from, and what this device remembers about it.
#[derive(Debug, Clone, Copy, Default)]
pub struct Origin<'a> {
    pub addon_url: &'a str,
    /// Its place in the addon's own list.
    pub index: usize,
    /// The addon's place in the person's addon order.
    pub position: usize,
    /// The addon's record for this kind of link ([`History::addon`]).
    pub stat: Option<&'a AddonStat>,
    /// This very link's record.
    pub source_stat: Option<&'a SourceStat>,
    /// The best picture (`quality_points`) among links worth playing on their own: the
    /// previous episode's release gets its bonus only at that picture, so continuity wins
    /// among links alike and never costs a step of the picture asked for. `None`: at any.
    pub top_tier: Option<f64>,
    /// No link names the very episode wanted: links naming another one are kept (last) in case
    /// the labels were read wrong, instead of leaving nothing to play.
    pub keep_mismatch: bool,
}

/// One link's score in parts, so [`rank`] can look at the whole list before it adds the
/// previous episode's bonus.
#[derive(Debug, Clone, Copy)]
struct Parts {
    /// Everything but that bonus.
    base: f64,
    binge: f64,
    /// Its picture's points ([`quality_points`]).
    tier: f64,
    resolution: u32,
}

impl Parts {
    fn total(&self, top_tier: Option<f64>) -> f64 {
        let at_top = top_tier.is_none_or(|top| self.tier >= top);
        self.base + if at_top { self.binge } else { 0.0 }
    }
}

/// Score one stream. Higher is better; anything that can't play here, or would play the wrong
/// thing, is `None`.
pub fn score(s: &Stream, from: &Origin<'_>, prefs: &Prefs) -> Option<f64> {
    parts(s, from, prefs).map(|p| p.total(from.top_tier))
}

fn parts(s: &Stream, from: &Origin<'_>, prefs: &Prefs) -> Option<Parts> {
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
    let tier = quality_points(prefs.quality, t.resolution);
    let mut points = tier;
    if let Some((season, episode)) = prefs.episode {
        match t.episodes.fit(season, episode) {
            // It would play another episode, and count as a success.
            EpisodeFit::Mismatch if from.keep_mismatch => points -= 80.0,
            EpisodeFit::Mismatch => return None,
            EpisodeFit::OtherSeason => points -= 40.0,
            // A pack with no file named: the engine has to guess which file is the episode.
            EpisodeFit::Pack if s.file_idx.is_none() && t.torrent => points -= 6.0,
            EpisodeFit::Match => points += 4.0,
            EpisodeFit::Pack | EpisodeFit::Unknown => {}
        }
    }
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
        // Direct/debrid links start fast and seek instantly...
        points += 14.0;
        // ...when the service has the file. Otherwise it plays a "downloading" clip, or
        // nothing, for minutes.
        match t.cache {
            Cache::Cached => points += 10.0,
            Cache::Uncached => points -= 45.0,
            Cache::Unknown => {}
        }
    }
    points += release_points(t.source);
    // Two pictures side by side, on a flat screen.
    if t.three_d {
        points -= 35.0;
    }
    if prefs.mobile {
        if t.av1 {
            points -= 10.0;
        }
        if t.dolby_vision_only {
            points -= 10.0;
        }
        if t.hevc_10bit {
            points -= 4.0;
        }
    } else if t.dolby_vision_only {
        points -= 4.0;
    }
    // A film's "1080p" in 300 MB, or "4K" in 1.5 GB, is a re-encode or a fake.
    if prefs.episode.is_none()
        && let Some(gb) = t.size_gb
        && ((t.resolution >= 2160 && gb < 2.0) || (t.resolution == 1080 && gb < 0.5))
    {
        points -= 8.0;
    }
    points += language_points(&text, prefs);
    if let Some(st) = from.stat {
        points += (st.rate() - 0.5) * 40.0;
        if st.avg_ms > 0.0 {
            points += ((9000.0 - st.avg_ms) / 1000.0).clamp(-8.0, 8.0);
        }
    }
    // This very link, lately: one that just failed is tried after the others.
    if let Some(l) = from.source_stat {
        points += 8.0 * l.ok.min(1.0) - 25.0 * l.fail.min(2.0);
    }
    let binge = prefs
        .binge
        .as_ref()
        .map_or(0.0, |last| binge_points(s, from.addon_url, last));
    // Addons usually sort their own best first; the person's addon order breaks ties.
    points -= (from.index as f64 * 0.4).min(6.0);
    points -= from.position as f64 * 0.5;
    Some(Parts {
        base: points,
        binge,
        tier,
        resolution: t.resolution,
    })
}

/// Points for the audio a label names: the person's language, two languages unsaid (a little),
/// or a dub in a third language (against it).
fn language_points(text: &str, prefs: &Prefs) -> f64 {
    let marked = |markers: &[String]| markers.iter().any(|m| has_marker(text, m));
    let foreign = marked(&prefs.foreign_markers);
    if marked(&prefs.lang_markers) {
        15.0
    } else if !foreign && marked(&prefs.weak_markers) {
        6.0
    } else if foreign && !marked(&prefs.keep_markers) && !german_dual(text) {
        // Dubbed into a third language: for someone else.
        -30.0
    } else {
        0.0
    }
}

/// The bonus for the release the previous episode played from (`last`). Enough to win among
/// links alike (same picture, both healthy); given only at the best picture worth playing
/// tonight (see [`Origin::top_tier`]): the last episode may have played in 720p only because
/// nothing better was there that evening.
fn binge_points(s: &Stream, addon_url: &str, last: &Binge) -> f64 {
    let same_addon = !last.addon_url.is_empty() && last.addon_url == addon_url;
    let same_group = s
        .behavior_hints
        .binge_group
        .as_deref()
        .is_some_and(|g| !g.is_empty() && Some(g) == last.binge_group.as_deref());
    let same_hash = last
        .info_hash
        .as_deref()
        .zip(s.info_hash.as_deref())
        .is_some_and(|(a, b)| !a.is_empty() && a.eq_ignore_ascii_case(b));
    if same_addon && same_group {
        12.0
    } else if same_hash {
        10.0
    } else if same_addon {
        2.0
    } else {
        0.0
    }
}

/// Whether a link is worth playing at once (see [`GOOD_ENOUGH`]): judged alone, without the
/// device's history, which only reorders links that are good on paper.
pub fn good_enough(s: &Stream, prefs: &Prefs) -> bool {
    score(s, &Origin::default(), prefs).is_some_and(|p| p >= GOOD_ENOUGH)
}

/// Rank every playable stream best-first. Consecutive tries are spread across addons, so one
/// addon that is down today can't burn every attempt. A link several addons offer is tried
/// once, under the addon where it scores best.
pub fn rank(found: &[Found], history: &History, prefs: &Prefs) -> Vec<Candidate> {
    let fit = |s: &Stream| prefs.episode.map(|(se, ep)| traits(s).episodes.fit(se, ep));
    let mut scored: Vec<(&Found, &Stream, Parts)> = found
        .iter()
        .flat_map(|f| {
            f.streams
                .iter()
                .take(MAX_PER_ADDON)
                .enumerate()
                .map(move |(i, s)| (f, i, s))
        })
        .filter_map(|(f, i, s)| {
            let from = Origin {
                addon_url: &f.addon_url,
                index: i,
                position: f.position,
                stat: history.addon(&f.addon_url, is_torrent(s)),
                source_stat: history.sources.get(&source_key(s)),
                top_tier: None,
                keep_mismatch: true,
            };
            parts(s, &from, prefs).map(|p| (f, s, p))
        })
        .collect();
    // Links naming another episode go when a link that can play names this one: the labels
    // read right. One the filters drop (a torrent with torrents off) doesn't count.
    if scored
        .iter()
        .any(|(_, s, _)| fit(s) == Some(EpisodeFit::Match))
    {
        scored.retain(|(_, s, _)| fit(s) != Some(EpisodeFit::Mismatch));
    }
    // The best picture among links worth playing on their own (see `Origin::top_tier`).
    let top_tier = scored
        .iter()
        .filter(|(_, _, p)| p.base >= GOOD_ENOUGH)
        .map(|(_, _, p)| p.tier)
        .max_by(f64::total_cmp);
    let mut pool: Vec<Candidate> = scored
        .into_iter()
        .map(|(f, s, p)| Candidate {
            resolution: p.resolution,
            stream: s.clone(),
            addon_url: f.addon_url.clone(),
            addon_name: f.addon_name.clone(),
            score: p.total(top_tier),
        })
        .collect();
    // Stable: equal scores keep the addons' order.
    pool.sort_by(|a, b| b.score.total_cmp(&a.score));
    let mut seen = HashSet::new();
    pool.retain(|c| seen.insert(source_key(&c.stream)));
    // "Avoid torrents": every direct link first, however low its score; torrents only after.
    if prefs.torrents == TorrentPolicy::Avoid {
        let (direct, torrents): (Vec<_>, Vec<_>) =
            pool.into_iter().partition(|c| !is_torrent(&c.stream));
        let mut out = spread(direct);
        out.extend(spread(torrents));
        return out;
    }
    spread(pool)
}

/// Re-order a list sorted best first: each pick pays a small penalty per earlier pick from the
/// same addon, so one addon's links don't fill every attempt. Every addon's own links stay in
/// order, so only the head of each competes: linear in the links, not quadratic.
fn spread(pool: Vec<Candidate>) -> Vec<Candidate> {
    let total = pool.len();
    let mut addons: Vec<(String, VecDeque<Candidate>)> = Vec::new();
    for c in pool {
        match addons.iter_mut().find(|(url, _)| *url == c.addon_url) {
            Some((_, list)) => list.push_back(c),
            None => addons.push((c.addon_url.clone(), VecDeque::from([c]))),
        }
    }
    let mut picked = vec![0u32; addons.len()];
    let mut out = Vec::with_capacity(total);
    loop {
        // Ties go to the addon whose head came first (the better-placed one).
        let mut best: Option<(usize, f64)> = None;
        for (i, (_, list)) in addons.iter().enumerate() {
            if let Some(head) = list.front() {
                let value = head.score - 10.0 * picked[i] as f64;
                if best.is_none_or(|(_, b)| value > b) {
                    best = Some((i, value));
                }
            }
        }
        let Some((i, _)) = best else { break };
        picked[i] += 1;
        out.extend(addons[i].1.pop_front());
    }
    out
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
    fn found(url: &str, position: usize, streams: Vec<Stream>) -> Found {
        Found {
            addon_url: url.into(),
            addon_name: url.into(),
            position,
            streams,
            elapsed_ms: 100,
        }
    }

    #[test]
    fn filters_follow_the_preferences() {
        let big = torrent("Movie 2160p REMUX\n👤 300 💾 62 GB", "a");
        let cam = http("Site\nMovie HDCAM 1080p", "https://x/cam.mp4");
        let threed = http("Site\nMovie 1080p 3D SBS", "https://x/3d.mp4");
        let fine = http("Site\nMovie 1080p", "https://x/ok.mp4");
        let mut p = Prefs::default();
        assert!(score(&big, &Origin::default(), &p).is_some());
        p.max_size_gb = Some(20.0);
        assert!(score(&big, &Origin::default(), &p).is_none());
        p.max_size_gb = None;
        p.torrents = TorrentPolicy::Never;
        assert!(score(&big, &Origin::default(), &p).is_none());
        p.hide_low_quality = true;
        assert!(score(&cam, &Origin::default(), &p).is_none());
        p.exclude_words = vec!["3d".into()];
        assert!(score(&threed, &Origin::default(), &p).is_none());
        assert!(score(&fine, &Origin::default(), &p).is_some());
        // Avoid keeps torrents as a last resort below any direct link.
        let small = torrent("Movie 1080p\n👤 900 💾 2 GB", "b");
        p = Prefs {
            torrents: TorrentPolicy::Avoid,
            ..Prefs::default()
        };
        let worst_http = http("Site\nMovie 480p", "https://x/sd.mp4");
        assert!(score(&small, &Origin::default(), &p) < score(&worst_http, &Origin::default(), &p));
        // Even a dubbed, well-seeded torrent the person's language bonus lifts.
        p.lang_markers = vec!["dublado".into()];
        let dubbed = torrent("Movie 1080p Dublado\n👤 500", "c");
        let ranked = rank(
            &[found("a", 0, vec![dubbed, worst_http.clone()])],
            &History::default(),
            &p,
        );
        assert!(!traits(&ranked[0].stream).torrent);
    }

    #[test]
    fn prefers_requested_quality_and_skips_cams() {
        let prefs = Prefs::default(); // up to 1080p
        let list = vec![found(
            "a",
            0,
            vec![
                torrent("Film 2160p 👤 50", "1"),
                torrent("Film CAM 1080p 👤 999", "2"),
                torrent("Film 1080p 👤 50", "3"),
            ],
        )];
        let ranked = rank(&list, &History::default(), &prefs);
        assert_eq!(ranked[0].stream.info_hash.as_deref(), Some("3"));
        assert_eq!(
            ranked.last().unwrap().stream.info_hash.as_deref(),
            Some("2")
        );

        let best = Prefs {
            quality: Quality::Best,
            ..Prefs::default()
        };
        let ranked = rank(&list, &History::default(), &best);
        assert_eq!(ranked[0].stream.info_hash.as_deref(), Some("1"));
    }

    #[test]
    fn dead_torrents_and_unplayable_links_lose() {
        let list = vec![found(
            "a",
            0,
            vec![
                torrent("1080p 👤 0", "dead"),
                torrent("720p 👤 300", "alive"),
                serde_json::from_value(serde_json::json!({ "ytId": "x" })).unwrap(),
            ],
        )];
        let ranked = rank(&list, &History::default(), &Prefs::default());
        assert_eq!(ranked.len(), 2);
        assert_eq!(ranked[0].stream.info_hash.as_deref(), Some("alive"));
    }

    #[test]
    fn history_moves_a_flaky_addon_down() {
        let list = vec![
            found("flaky", 0, vec![http("1080p", "https://flaky/1")]),
            found("solid", 1, vec![http("1080p", "https://solid/1")]),
        ];
        let mut stats = HashMap::new();
        let history = |stats: &HashMap<String, AddonStat>| History {
            addons: stats.clone(),
            ..History::default()
        };
        assert_eq!(
            rank(&list, &history(&stats), &Prefs::default())[0].addon_url,
            "flaky"
        );
        stats.insert(
            "flaky".into(),
            AddonStat {
                ok: 0.0,
                fail: 4.0,
                avg_ms: 0.0,
            },
        );
        stats.insert(
            "solid".into(),
            AddonStat {
                ok: 5.0,
                fail: 0.0,
                avg_ms: 2500.0,
            },
        );
        assert_eq!(
            rank(&list, &history(&stats), &Prefs::default())[0].addon_url,
            "solid"
        );
    }

    #[test]
    fn language_markers_match_whole_words() {
        let de = Prefs::for_language(Quality::Fhd, "de");
        let plain = Prefs::default();
        let bonus = |s: &Stream, p: &Prefs| {
            score(s, &Origin::default(), p).unwrap() - score(s, &Origin::default(), &plain).unwrap()
        };
        // An English WEB-DL, or a title with "ger" inside a word, is not German.
        for label in [
            "Movie.2024.1080p.WEB-DL x264",
            "Stranger Things S01 1080p",
            "Tiger King 1080p",
        ] {
            assert_eq!(bonus(&http(label, "https://x/1"), &de), 0.0, "{label}");
        }
        // A German dual-language release, even with "DL" last.
        for label in ["Movie 1080p German DL", "Movie.GER.1080p", "Film 🇩🇪 1080p"] {
            assert!(bonus(&http(label, "https://x/2"), &de) > 0.0, "{label}");
        }
        let fr = Prefs::for_language(Quality::Fhd, "fr");
        assert!(bonus(&http("Film 1080p VF", "https://x/3"), &fr) > 0.0);
        let pt = Prefs::for_language(Quality::Fhd, "pt-BR");
        assert!(bonus(&http("Filme 1080p Português", "https://x/4"), &pt) > 0.0);
    }

    #[test]
    fn links_the_player_refuses_are_never_picked() {
        let list = vec![found(
            "a",
            0,
            vec![
                http("1080p", "file:///C:/movie.mkv"),
                http("1080p", "ytdl:abc"),
                http("720p", "https://x/ok.mp4"),
            ],
        )];
        let ranked = rank(&list, &History::default(), &Prefs::default());
        assert_eq!(ranked.len(), 1);
        assert_eq!(ranked[0].stream.url.as_deref(), Some("https://x/ok.mp4"));
    }

    #[test]
    fn language_and_spread_across_addons() {
        let prefs = Prefs::for_language(Quality::Fhd, "pt-BR");
        let list = vec![
            found(
                "a",
                0,
                vec![
                    http("1080p", "https://a/1"),
                    http("1080p", "https://a/2"),
                    http("1080p", "https://a/3"),
                ],
            ),
            found("b", 1, vec![http("1080p Dublado", "https://b/1")]),
        ];
        let ranked = rank(&list, &History::default(), &prefs);
        assert_eq!(ranked[0].addon_url, "b", "dubbed wins for a pt-BR user");
        let order: Vec<_> = ranked.iter().map(|c| c.addon_url.as_str()).collect();
        assert_eq!(order, ["b", "a", "a", "a"]);
        // Duplicate links across addons are tried once.
        let dup = vec![
            found("a", 0, vec![torrent("1080p", "ABC")]),
            found("b", 1, vec![torrent("1080p", "abc")]),
        ];
        assert_eq!(rank(&dup, &History::default(), &prefs).len(), 1);
    }

    fn named(name: &str, title: &str, url: &str) -> Stream {
        serde_json::from_value(serde_json::json!({ "name": name, "title": title, "url": url }))
            .unwrap()
    }
    fn hashes(ranked: &[Candidate]) -> Vec<String> {
        ranked
            .iter()
            .map(|c| {
                c.stream
                    .info_hash
                    .clone()
                    .or(c.stream.url.clone())
                    .unwrap_or_default()
            })
            .collect()
    }

    /// A realistic evening: a pt-BR viewer, a series episode, three addons answering with what
    /// real addons send. The top three are what a person would pick by hand.
    #[test]
    fn a_realistic_mixed_list_puts_the_right_links_first() {
        let mut prefs = Prefs::for_language(Quality::Fhd, "pt-BR");
        prefs.episode = Some((2, 5));
        let list = vec![
            found(
                "torrentio",
                0,
                vec![
                    // Wrong episode: never.
                    torrent("Show.S02E04.1080p.WEB-DL\n👤 900 💾 2 GB", "wrong"),
                    torrent(
                        "Show.S02.1080p.WEB-DL.DUAL\nShow.S02E05.mkv\n👤 120 💾 1.9 GB\nDual Audio / 🇵🇹",
                        "pack-dual",
                    ),
                    torrent("Show.S02E05.2160p.WEB-DL\n👤 300 💾 9 GB", "uhd"),
                    torrent("Show.S02E05.1080p.WEB-DL.RUS\n👤 2000 💾 2 GB\n🇷🇺", "rus"),
                ],
            ),
            found(
                "debrid",
                1,
                vec![
                    named(
                        "[RD+] Debrid\n1080p",
                        "Show.S02E05.1080p.WEB-DL",
                        "https://d/cached",
                    ),
                    named(
                        "[RD download] Debrid\n1080p",
                        "Show.S02E05.1080p.BluRay",
                        "https://d/uncached",
                    ),
                ],
            ),
            found(
                "other",
                2,
                vec![http("Other\n1080p Show S02E05 Dublado", "https://o/dub")],
            ),
        ];
        let ranked = rank(&list, &History::default(), &prefs);
        let order = hashes(&ranked);
        assert!(!order.iter().any(|o| o == "wrong"), "{order:?}");
        // The three that play the episode in the person's language or start at once: the
        // dual-audio pack (healthy, and in Portuguese), the dubbed link, the cached copy.
        let mut top: Vec<_> = order[..3].to_vec();
        top.sort();
        assert_eq!(
            top,
            ["https://d/cached", "https://o/dub", "pack-dual"],
            "{order:?}"
        );
        // A Russian dub and an uncached debrid copy are last resorts.
        let at = |h: &str| order.iter().position(|o| *o == h).unwrap();
        assert!(at("rus") > at("uhd"), "{order:?}");
        assert!(at("https://d/uncached") > at("uhd"), "{order:?}");
        // Between two direct links alike, the one in the person's language.
        assert!(at("https://o/dub") < at("https://d/cached"), "{order:?}");
    }

    #[test]
    fn a_dub_in_a_third_language_loses_to_the_original() {
        let en = Prefs::for_language(Quality::Fhd, "en");
        let list = vec![found(
            "a",
            0,
            vec![
                torrent("Movie 1080p WEB-DL\n👤 900 💾 2 GB\n🇷🇺", "rus"),
                torrent("Movie 1080p iTALiAN\n👤 900 💾 2 GB", "ita"),
                torrent("Movie 720p WEB-DL\n👤 40 💾 1 GB", "orig"),
                torrent("Movie 1080p\n👤 50 💾 2 GB\nMulti Audio / 🇬🇧 / 🇷🇺", "multi"),
            ],
        )];
        let order = hashes(&rank(&list, &History::default(), &en)).join(",");
        assert_eq!(order, "multi,orig,rus,ita");
        // "German DL" carries the original too: no penalty for an English speaker.
        let o = Origin::default();
        let dl = score(&torrent("Movie 1080p German.DL\n👤 50", "dl"), &o, &en).unwrap();
        let plain = score(&torrent("Movie 1080p\n👤 50", "p"), &o, &en).unwrap();
        assert_eq!(dl, plain);
        let de = score(&torrent("Movie 1080p German\n👤 50", "de"), &o, &en).unwrap();
        assert!(de < plain - 20.0);
        // Spanish is no third language for a Spanish speaker.
        let es = Prefs::for_language(Quality::Fhd, "es");
        let list = vec![found(
            "a",
            0,
            vec![
                torrent("Movie 1080p\n👤 50\n🇲🇽 Latino", "latino"),
                torrent("Movie 1080p\n👤 50\n🇷🇺", "rus"),
            ],
        )];
        assert_eq!(hashes(&rank(&list, &History::default(), &es))[0], "latino");
        // With a codec in between, "German DL" is still the original along.
        let dts = score(&torrent("Movie 1080p German.DTS.DL\n👤 50", "d"), &o, &en).unwrap();
        assert_eq!(dts, plain);
    }

    #[test]
    fn two_languages_unsaid_count_a_little() {
        let o = Origin::default();
        let es = Prefs::for_language(Quality::Fhd, "es");
        let plain = score(&torrent("Movie 1080p\n👤 50", "p"), &o, &es).unwrap();
        let dual = score(&torrent("Movie 1080p Dual Audio\n👤 50", "d"), &o, &es).unwrap();
        assert_eq!(dual, plain + 6.0);
        // Dual, but the flags say English and Portuguese: no Spanish dub.
        let pt = "Movie 1080p Dual Audio\n👤 50\n🇬🇧 / 🇵🇹";
        assert_eq!(score(&torrent(pt, "pt"), &o, &es).unwrap(), plain);
        let latino = score(&torrent("Movie 1080p Dual Latino\n👤 50", "l"), &o, &es).unwrap();
        assert_eq!(latino, plain + 15.0);
        // A French MULTi is French and the original: nothing for a German speaker either way.
        let de = Prefs::for_language(Quality::Fhd, "de");
        let plain = score(&torrent("Movie 1080p\n👤 50", "p"), &o, &de).unwrap();
        let fr = score(&torrent("Movie.MULTi.FRENCH.1080p\n👤 50", "f"), &o, &de).unwrap();
        assert_eq!(fr, plain);
        let multi = score(&torrent("Movie.MULTi.1080p\n👤 50", "m"), &o, &de).unwrap();
        assert_eq!(multi, plain + 6.0);
        let german = score(&torrent("Movie.MULTi.GERMAN.1080p\n👤 50", "g"), &o, &de).unwrap();
        assert_eq!(german, plain + 15.0);
    }

    #[test]
    fn listening_language_follows_the_audio_preference() {
        assert_eq!(listening_language("pt-BR", None), "pt");
        assert_eq!(listening_language("pt-BR", Some("")), "pt");
        assert_eq!(listening_language("en", Some("por,eng")), "pt");
        assert_eq!(listening_language("pt-BR", Some("eng,por")), "en");
        assert_eq!(listening_language("de", Some("jpn, ger")), "de");
        assert_eq!(listening_language("xx", Some("jpn")), "en");
        assert_eq!(listening_language("es", Some("pob")), "pt");
    }

    #[test]
    fn uncached_debrid_links_go_last_but_stay() {
        let list = vec![found(
            "d",
            0,
            vec![
                named("[RD download] D\n2160p", "Movie 2160p", "https://d/1"),
                named("[RD+] D\n720p", "Movie 720p", "https://d/2"),
                named("D\n1080p", "Movie 1080p", "https://d/3"),
            ],
        )];
        let order = hashes(&rank(&list, &History::default(), &Prefs::default()));
        assert_eq!(order, ["https://d/3", "https://d/2", "https://d/1"]);
    }

    #[test]
    fn the_next_episode_prefers_the_release_that_just_played() {
        let ep = |name: &str, group: &str, url: &str| -> Stream {
            serde_json::from_value(serde_json::json!({
                "name": name, "url": url, "behaviorHints": { "bingeGroup": group }
            }))
            .unwrap()
        };
        let list = vec![
            found(
                "a",
                0,
                vec![
                    ep("A\n1080p", "a|1080p|web", "https://a/1"),
                    ep("A\n1080p", "a|1080p|bluray", "https://a/2"),
                ],
            ),
            found("b", 1, vec![http("B\n1080p", "https://b/1")]),
        ];
        let mut prefs = Prefs::default();
        assert_eq!(rank(&list, &History::default(), &prefs)[0].addon_url, "a");
        prefs.binge = Some(Binge {
            addon_url: "a".into(),
            binge_group: Some("a|1080p|bluray".into()),
            info_hash: None,
        });
        let order = hashes(&rank(&list, &History::default(), &prefs));
        assert_eq!(order[0], "https://a/2");
        // The same season pack, from any addon.
        let packs = vec![
            found("a", 0, vec![torrent("Show S01 1080p\n👤 100", "p1")]),
            found("b", 1, vec![torrent("Show S01 1080p\n👤 100", "PACK")]),
        ];
        prefs.binge = Some(Binge {
            addon_url: "zzz".into(),
            binge_group: None,
            info_hash: Some("pack".into()),
        });
        assert_eq!(
            hashes(&rank(&packs, &History::default(), &prefs))[0],
            "PACK"
        );
    }

    #[test]
    fn the_release_that_just_played_never_costs_a_step_of_picture() {
        let ep = |name: &str, group: &str, url: &str| -> Stream {
            serde_json::from_value(serde_json::json!({
                "name": name, "url": url, "behaviorHints": { "bingeGroup": group }
            }))
            .unwrap()
        };
        let mut prefs = Prefs {
            quality: Quality::Best,
            binge: Some(Binge {
                addon_url: "a".into(),
                binge_group: Some("a|1080p".into()),
                info_hash: None,
            }),
            ..Prefs::default()
        };
        // Last week only 1080p was there; tonight a 4K is too: the person asked for the best.
        let list = vec![
            found("a", 0, vec![ep("A\n1080p", "a|1080p", "https://a/1")]),
            found("b", 1, vec![http("B\n4k 2160p", "https://b/4k")]),
        ];
        assert_eq!(
            hashes(&rank(&list, &History::default(), &prefs))[0],
            "https://b/4k"
        );
        // A 4K nobody seeds is no reason to give up the release: it isn't worth playing.
        let list = vec![
            found("a", 0, vec![ep("A\n1080p", "a|1080p", "https://a/1")]),
            found(
                "b",
                1,
                vec![
                    http("B\n1080p", "https://b/1080"),
                    torrent("Movie 2160p\n👤 0 💾 20 GB", "dead4k"),
                ],
            ),
        ];
        assert_eq!(
            hashes(&rank(&list, &History::default(), &prefs))[0],
            "https://a/1"
        );
        // Under Full HD, a 720p of the same release loses to a 1080p elsewhere.
        prefs.quality = Quality::Fhd;
        prefs.binge.as_mut().unwrap().binge_group = Some("a|720p".into());
        let list = vec![
            found("a", 0, vec![ep("[RD+] A\n720p", "a|720p", "https://a/720")]),
            found("b", 1, vec![http("B\n1080p", "https://b/1080")]),
        ];
        assert_eq!(
            hashes(&rank(&list, &History::default(), &prefs))[0],
            "https://b/1080"
        );
    }

    #[test]
    fn another_episode_goes_only_when_this_one_is_named() {
        let prefs = Prefs {
            episode: Some((1, 2)),
            ..Prefs::default()
        };
        let list = vec![found(
            "a",
            0,
            vec![
                torrent("Show S01E03 1080p\n👤 900", "e3"),
                torrent("Show S01E02 720p\n👤 50", "e2"),
                torrent("Show S01 Complete\n👤 50", "pack"),
            ],
        )];
        assert_eq!(
            hashes(&rank(&list, &History::default(), &prefs)),
            ["e2", "pack"]
        );
        // None names it: what reads as another episode stays, last, in case it was read
        // wrong (an add-on was asked for this one and sent it).
        let list = vec![found(
            "a",
            0,
            vec![
                torrent("Show S01E03 1080p\n👤 900", "e3"),
                torrent("Show S01 Complete\n👤 50", "pack"),
            ],
        )];
        assert_eq!(
            hashes(&rank(&list, &History::default(), &prefs)),
            ["pack", "e3"]
        );
        // The only link naming it is a torrent with torrents off: it doesn't count, so the
        // direct link read as another episode stays (absolute numbering read wrong).
        let prefs = Prefs {
            torrents: TorrentPolicy::Never,
            ..prefs
        };
        let list = vec![found(
            "a",
            0,
            vec![
                torrent("Show S01E02 1080p\n👤 900", "e2"),
                named("Direct", "Show S01E03 1080p", "https://cdn/e3"),
            ],
        )];
        assert_eq!(
            hashes(&rank(&list, &History::default(), &prefs)),
            ["https://cdn/e3"]
        );
    }

    #[test]
    fn a_link_that_just_failed_is_tried_after_its_siblings() {
        let list = vec![found(
            "a",
            0,
            vec![
                torrent("Movie 1080p\n👤 500", "dead"),
                torrent("Movie 1080p\n👤 400", "alive"),
            ],
        )];
        let mut history = History::default();
        assert_eq!(hashes(&rank(&list, &history, &Prefs::default()))[0], "dead");
        history
            .sources
            .insert(hash_key("dead", None), SourceStat { ok: 0.0, fail: 1.0 });
        assert_eq!(
            hashes(&rank(&list, &history, &Prefs::default()))[0],
            "alive"
        );
    }

    /// A debrid addon whose torrents crawl here keeps its instant direct links on top.
    #[test]
    fn torrent_history_does_not_drag_direct_links_down() {
        let list = vec![
            found(
                "mixed",
                0,
                vec![http("1080p", "https://m/1"), torrent("1080p 👤 50", "t")],
            ),
            found("other", 1, vec![http("1080p", "https://o/1")]),
        ];
        let mut history = History::default();
        history.addons.insert(
            addon_key("mixed", true),
            AddonStat {
                ok: 0.0,
                fail: 6.0,
                avg_ms: 0.0,
            },
        );
        let ranked = rank(&list, &history, &Prefs::default());
        assert_eq!(hashes(&ranked)[0], "https://m/1");
        assert_eq!(hashes(&ranked).last().map(String::as_str), Some("t"));
        // Records from before the split still count, for both kinds.
        let mut old = History::default();
        old.addons.insert(
            "mixed".into(),
            AddonStat {
                ok: 0.0,
                fail: 6.0,
                avg_ms: 0.0,
            },
        );
        assert_eq!(
            hashes(&rank(&list, &old, &Prefs::default()))[0],
            "https://o/1"
        );
    }

    /// A link two addons offer is kept under the addon where it scores best, not under
    /// whichever answered first.
    #[test]
    fn duplicates_keep_their_best_copy() {
        let list = vec![
            found("flaky", 0, vec![torrent("1080p 👤 50", "ABC")]),
            found("solid", 1, vec![torrent("1080p 👤 50", "abc")]),
        ];
        let mut history = History::default();
        history.addons.insert(
            "flaky".into(),
            AddonStat {
                ok: 0.0,
                fail: 5.0,
                avg_ms: 0.0,
            },
        );
        let ranked = rank(&list, &history, &Prefs::default());
        assert_eq!(ranked.len(), 1);
        assert_eq!(ranked[0].addon_url, "solid");
    }

    #[test]
    fn this_device_decides_on_heavy_formats() {
        let dv = http("Movie 2160p DV", "https://x/dv");
        let hdr = http("Movie 2160p HDR10", "https://x/hdr");
        let best = |mobile: bool| {
            let prefs = Prefs {
                quality: Quality::Best,
                mobile,
                ..Prefs::default()
            };
            let list = vec![found("a", 0, vec![dv.clone(), hdr.clone()])];
            hashes(&rank(&list, &History::default(), &prefs))[0].to_string()
        };
        assert_eq!(best(true), "https://x/hdr");
        assert_eq!(best(false), "https://x/hdr");
        let p = Prefs {
            mobile: true,
            ..Prefs::default()
        };
        let o = Origin::default();
        let av1 = score(&http("Movie 1080p AV1", "https://x/1"), &o, &p).unwrap();
        let h264 = score(&http("Movie 1080p x264", "https://x/2"), &o, &p).unwrap();
        assert!(av1 < h264);
        // A stereoscopic file is a last resort everywhere.
        let flat = score(&http("Movie 1080p", "https://x/3"), &o, &Prefs::default()).unwrap();
        let sbs = score(
            &http("Movie 1080p 3D HSBS", "https://x/4"),
            &o,
            &Prefs::default(),
        );
        assert!(sbs.unwrap() < flat - 30.0);
    }

    #[test]
    fn good_enough_means_play_it_now() {
        let p = Prefs::default();
        assert!(good_enough(&http("1080p", "https://x/1"), &p));
        assert!(good_enough(&torrent("1080p 👤 30", "a"), &p));
        assert!(!good_enough(&http("720p", "https://x/2"), &p));
        assert!(!good_enough(&http("1080p HDCAM", "https://x/3"), &p));
        assert!(!good_enough(
            &named("[RD download] D", "1080p", "https://x/4"),
            &p
        ));
        assert!(!good_enough(&torrent("1080p 👤 0", "b"), &p));
    }

    /// An addon answering with thousands of links costs a bounded amount of work.
    #[test]
    fn a_flood_of_links_is_bounded() {
        let streams: Vec<Stream> = (0..20_000)
            .map(|i| torrent(&format!("Movie 1080p 👤 {i}"), &format!("{i:040x}")))
            .collect();
        let list: Vec<Found> = (0..8)
            .map(|a| found(&format!("addon{a}"), a, streams.clone()))
            .collect();
        let started = std::time::Instant::now();
        let ranked = rank(&list, &History::default(), &Prefs::default());
        assert_eq!(ranked.len(), MAX_PER_ADDON, "same links in every addon");
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
    }

    /// The linear spread gives the order the old quadratic one gave (scores without ties).
    #[test]
    fn spread_matches_the_greedy_definition() {
        let mut seed = 7u64;
        let mut next = || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) as f64 / (1u64 << 31) as f64
        };
        for _ in 0..50 {
            let mut pool: Vec<Candidate> = (0..40)
                .map(|i| Candidate {
                    stream: http("x", &format!("https://x/{i}")),
                    addon_url: format!("a{}", (next() * 5.0) as u32),
                    addon_name: String::new(),
                    score: next() * 100.0,
                    resolution: 0,
                })
                .collect();
            pool.sort_by(|a, b| b.score.total_cmp(&a.score));
            let mut naive = pool.clone();
            let mut picked: HashMap<String, u32> = HashMap::new();
            let mut expected = Vec::new();
            while !naive.is_empty() {
                let (best, _) = naive
                    .iter()
                    .enumerate()
                    .map(|(i, c)| {
                        (
                            i,
                            c.score - 10.0 * picked.get(&c.addon_url).copied().unwrap_or(0) as f64,
                        )
                    })
                    .max_by(|a, b| a.1.total_cmp(&b.1))
                    .unwrap();
                let c = naive.remove(best);
                *picked.entry(c.addon_url.clone()).or_default() += 1;
                expected.push(c.stream.url.clone());
            }
            let got: Vec<_> = spread(pool).into_iter().map(|c| c.stream.url).collect();
            assert_eq!(got, expected);
        }
    }

    #[test]
    fn a_packs_file_is_found_by_season_only_when_the_id_has_one() {
        assert_eq!(episode_in_pack("tt0944947:1:2"), Some((Some(1), 2)));
        assert_eq!(episode_in_pack("tmdb:1399:1:10"), Some((Some(1), 10)));
        assert_eq!(episode_in_pack("kitsu:1376:12"), Some((None, 12)));
        assert_eq!(episode_in_pack("mal:20:5"), Some((None, 5)));
        assert_eq!(episode_in_pack("tt0111161"), None);
        assert_eq!(episode_in_pack("kitsu:12"), None, "a film");
        assert_eq!(episode_in_pack("tt1:x:5"), None);
        assert_eq!(episode_in_pack("kitsu:1376:x"), None);
    }

    #[test]
    fn episode_of_reads_series_ids_like_the_player() {
        assert_eq!(episode_of("tt0944947:2:5"), Some((2, 5)));
        assert_eq!(episode_of("tmdb:1399:1:10"), Some((1, 10)));
        assert_eq!(episode_of("tt0944947"), None);
        assert_eq!(episode_of("kitsu:12345:5"), None);
        assert_eq!(episode_of("mal:20:5"), None, "an anime id is no season");
        assert_eq!(episode_of("anilist:21:1050"), None);
        assert_eq!(episode_of("tt1:2024:5"), None, "a year is no season");
        assert_eq!(episode_of("tt1:x:5"), None);
    }
}
