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
pub mod check;
pub mod container;
mod gather;
pub mod habits;
mod heavy;
pub mod learn;
mod looks;
mod servers;
mod traits;

pub use browser::{BrowserCaps, Unplayable, browser_playable, browser_url_allowed};
use check::SLOW;
pub use check::{Check, Verdict};
pub use gather::{Gathering, Timing, Worth};
pub use heavy::TooHeavy;
use learn::Via;
pub use looks::{Looks, Whose, may_look};
pub use servers::servers;
pub use traits::{Cache, EpisodeFit, EpisodeTags, Release, Traits, opens_ahead, traits};

use std::collections::{HashMap, HashSet, VecDeque};

use serde::{Deserialize, Serialize};

use crate::types::{Stream, StreamSource};
use traits::{
    german_dual, has_marker, has_word, is_torrent, label, playable, sound_of, subtitled_only,
};

/// What picture the person prefers. Default: up to 1080p (fast to start, looks great).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Quality {
    /// The sharpest picture available, 4K included.
    Best,
    /// 1080p first; 4K only when nothing else plays.
    #[default]
    Fhd,
    /// Data saver: 720p first.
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
    /// How long the title lasts, when its page said.
    pub secs: Option<f64>,
    pub binge: Option<Binge>,
    /// A phone or tablet: AV1, Dolby Vision and 10-bit HEVC often decode badly there.
    pub mobile: bool,
    /// The screen shows HDR, and films gain from it there (`tutio_core::hdr`).
    pub hdr: bool,
    /// The person's language group (`pt`), to compare with what a file says of its sound.
    pub listens: &'static str,
    /// What of this title this device just didn't keep up with: only lighter sources are chosen.
    pub too_heavy: Option<TooHeavy>,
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
        let foreign_markers: Vec<String> = LANGUAGES
            .iter()
            .filter(|(code, _)| *code != own && *code != "en")
            .flat_map(|(_, m)| m.iter())
            .chain(OTHER_DUBS)
            .filter(|m| !keep_markers.iter().any(|k| k == *m))
            .map(|m| m.to_string())
            .collect();
        Self {
            quality,
            lang_markers,
            weak_markers,
            foreign_markers,
            keep_markers,
            listens: own,
            ..Self::default()
        }
    }

    /// Whether a track in `language`, as files write it (`por`, `pt-br`), is in the person's.
    fn listens_in(&self, language: &str) -> bool {
        language_group(language) == Some(self.listens)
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
    /// By [`addon_key`] (an addon's direct and torrent links apart), by [`server_key`] (one
    /// server behind it), or by the bare addon URL for history recorded before they were told
    /// apart.
    pub addons: HashMap<String, AddonStat>,
    /// By [`source_key`].
    pub sources: HashMap<String, SourceStat>,
    /// What a look at the file itself said ([`check`]), by [`source_key`]: this sitting's only,
    /// never stored.
    pub checks: HashMap<String, Check>,
    /// The network this device is on, by a name that says nothing outside it; `None` when it
    /// isn't known (a browser).
    pub network: Option<String>,
    /// What whoever watches picks by hand.
    pub habits: habits::Habits,
}

impl History {
    /// The addon's record for this kind of link, else its older record for all its links.
    pub fn addon(&self, url: &str, torrent: bool) -> Option<&AddonStat> {
        self.addons.get(&addon_key(url, torrent)).or_else(|| {
            // Once the other kind has its own, the older one says nothing sure about this one.
            let told_apart = self.addons.contains_key(&addon_key(url, !torrent));
            self.addons.get(url).filter(|_| !told_apart)
        })
    }

    /// The record of the server a link comes from: of the names it goes by ([`servers`], the
    /// surest first), the first that has one.
    pub fn server(&self, url: &str, torrent: bool, names: &[String]) -> Option<&AddonStat> {
        names
            .iter()
            .find_map(|n| self.addons.get(&server_key(url, torrent, n)))
    }
}

/// Key of an addon's record for one kind of link: a debrid addon's direct links can be
/// instant while its torrents crawl, and one must not drag the other down.
pub fn addon_key(addon_url: &str, torrent: bool) -> String {
    format!("{addon_url}|{}", if torrent { "torrent" } else { "direct" })
}

/// Key of the record of one server behind an addon ([`servers`]).
pub fn server_key(addon_url: &str, torrent: bool, name: &str) -> String {
    format!("{}{SERVER_MARK}{name}", addon_key(addon_url, torrent))
}

/// What sets a server's key apart from its addon's.
pub const SERVER_MARK: &str = "|~";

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
    /// What the server behind the add-on goes by ([`servers`]): the player's report carries it
    /// back, so a server that fails is judged apart from its neighbours.
    #[serde(default)]
    pub servers: Vec<String>,
}

/// At most this many links of one addon are looked at: an addon that answers with thousands
/// must not stall the choice (its own best come first anyway).
const MAX_PER_ADDON: usize = 250;

/// A score from which a link is worth playing at once: what the person asked for, from a link
/// that should start. [`Gathering::wait`] stops waiting for slow addons sooner once one is in.
pub const GOOD_ENOUGH: f64 = 44.0;

/// [`quality_points`] of the very picture the person asked for.
const TOP_TIER: f64 = 40.0;

fn quality_points(q: Quality, res: u32) -> f64 {
    match (q, res) {
        (Quality::Best, 2160) => 40.0,
        (Quality::Best, 1440) => 37.0,
        (Quality::Best, 1080) => 32.0,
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

/// What HDR is worth on a screen that shows it: more than any other tie-breaker, and less than a
/// resolution, a language or a server that has the file.
const HDR: f64 = 6.0;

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
    /// The record of the server behind the addon ([`History::server`]).
    pub server_stat: Option<&'a AddonStat>,
    /// What this device learned besides those ([`learn`]), and the names the source's server
    /// goes by there.
    pub learned: Option<(&'a History, &'a [String])>,
    /// This very link's record.
    pub source_stat: Option<&'a SourceStat>,
    /// What a look at the file said, when there was one.
    pub check: Option<&'a Check>,
    /// The best picture (`quality_points`) among links worth playing on their own: the
    /// previous episode's release gets its bonus only at that picture, so continuity wins
    /// among links alike and never costs a step of the picture asked for. `None`: at any.
    pub top_tier: Option<f64>,
    /// No link names the very episode wanted: links naming another one are kept (last) in case
    /// the labels were read wrong, instead of leaving nothing to play.
    pub keep_mismatch: bool,
}

/// One link's score in parts, so [`rank`] can look at the whole list before it adds the two
/// bonuses that must never cost a step of the picture asked for.
#[derive(Debug, Clone, Copy)]
struct Parts {
    /// Everything but those.
    base: f64,
    /// For the previous episode's release.
    binge: f64,
    /// For a file seen to play.
    seen: f64,
    /// For what the person picks by hand ([`habits`]).
    habit: f64,
    /// Its picture's points ([`quality_points`]).
    tier: f64,
    /// Its audio's ([`language_points`]).
    language: f64,
    /// Its resolution is only a word ([`Traits::vague`]).
    vague: bool,
    resolution: u32,
    /// How its label fits the episode wanted, and whether it only repeats what was asked.
    fit: Option<(EpisodeFit, bool)>,
}

impl Parts {
    /// The picture and the audio asked for, the last episode's release when there was one, and
    /// nothing against it: a cinema recording may be sharp too.
    fn all_asked(&self, prefs: &Prefs) -> bool {
        let own_audio = prefs.lang_markers.is_empty() || self.language >= 14.0;
        let goes_on = prefs.binge.is_none() || self.binge >= 10.0;
        let fine = self.base >= GOOD_ENOUGH;
        fine && self.tier >= TOP_TIER && !self.vague && own_audio && goes_on
    }

    /// With the bonuses it is due: `top_tier` is the best picture among links worth playing,
    /// `unseen_tier` among those of them no look can tell of.
    fn total(&self, top_tier: Option<f64>, unseen_tier: Option<f64>) -> f64 {
        let at = |top: Option<f64>| top.is_none_or(|top| self.tier >= top);
        let binge = if at(top_tier) { self.binge } else { 0.0 };
        let seen = if at(unseen_tier) { self.seen } else { 0.0 };
        self.base + self.habit + binge + seen
    }
}

/// Score one stream. Higher is better; anything that can't play here, or would play the wrong
/// thing, is `None`.
pub fn score(s: &Stream, from: &Origin<'_>, prefs: &Prefs) -> Option<f64> {
    parts(s, from, prefs).map(|p| p.total(from.top_tier, None))
}

fn parts(s: &Stream, from: &Origin<'_>, prefs: &Prefs) -> Option<Parts> {
    if !playable(s) {
        return None;
    }
    let text = label(s);
    let t = traits::read(s, &text);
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
    // The file's own word for its picture beats the label's.
    let seen = from.check.and_then(|c| c.facts.class());
    let resolution = seen.unwrap_or(t.resolution);
    let vague = t.vague && seen.is_none();
    if let Some(heavy) = &prefs.too_heavy
        && !heavy.gives_way_to(resolution, &text)
    {
        return None;
    }
    let tier = quality_points(prefs.quality, resolution);
    let mut points = tier;
    // "Full HD" and no pixel count: 720p as often as not (`docs/autopick.md`, *Real add-ons*).
    if vague && resolution > 0 {
        points -= 12.0;
    }
    let fit = prefs
        .episode
        .map(|(season, episode)| (t.episodes.fit(season, episode), t.episodes.asked));
    if let Some((fit, _)) = fit {
        match fit {
            // It would play another episode, and count as a success.
            EpisodeFit::Mismatch if from.keep_mismatch => points -= 80.0,
            EpisodeFit::Mismatch => return None,
            EpisodeFit::OtherSeason => points -= 40.0,
            // A pack with no file named: the engine has to guess which file is the episode.
            EpisodeFit::Pack if s.file_idx.is_none() && t.torrent => points -= 6.0,
            EpisodeFit::Match if !t.episodes.asked => points += 4.0,
            EpisodeFit::Match | EpisodeFit::Pack | EpisodeFit::Unknown => {}
        }
    }
    if t.low_quality {
        points -= 60.0;
    }
    if t.torrent && prefs.torrents == TorrentPolicy::Avoid {
        points -= 45.0;
    }
    if t.torrent {
        points += swarm_points(t.seeders);
        // Huge remuxes take ages to buffer over peers. A 4K film of 25 GB is no such thing when
        // the sharpest picture was asked for and many share it.
        let usual = prefs.quality == Quality::Best && t.seeders.is_some_and(|n| n >= 50);
        match t.size_gb {
            Some(gb) if gb > 40.0 => points -= 18.0,
            Some(gb) if gb > 20.0 && !usual => points -= 8.0,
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
    if prefs.hdr && t.hdr {
        points += HDR;
    }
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
        && seen.is_none()
        && ((resolution >= 2160 && gb < 2.0) || (resolution == 1080 && gb < 0.5))
    {
        points -= 8.0;
    }
    let mut language = language_points(&text, prefs);
    // Only for, never against: rippers leave any language on a track.
    if let Some(c) = from.check
        && !prefs.lang_markers.is_empty()
        && c.facts.audio.iter().any(|l| prefs.listens_in(l))
    {
        language = language.max(15.0);
    }
    points += language;
    // What it gains is kept apart: a web 1080p seen to play is still no 4K torrent.
    let looked = from.check.map_or(0.0, check_points);
    points += looked.min(0.0);
    if let Some(rate) = learn::rate(from.stat, from.server_stat) {
        points += (rate - 0.5) * 40.0;
    }
    let mut avg_ms = [from.server_stat, from.stat]
        .into_iter()
        .flatten()
        .map(|r| r.avg_ms)
        .find(|ms| *ms > 0.0)
        .unwrap_or(0.0);
    if let Some((history, servers)) = from.learned {
        let via = Via {
            addon_url: from.addon_url,
            torrent: t.torrent,
            servers,
        };
        let kbps = learn::kbps(&t, resolution, prefs, from.check);
        points += history.points(via, &t, resolution, kbps, prefs.mobile);
        avg_ms = history.avg_ms(via);
    }
    if avg_ms > 0.0 {
        points += ((9000.0 - avg_ms) / 1000.0).clamp(-8.0, 8.0);
    }
    // This very link, lately: one that just failed is tried after the others.
    if let Some(l) = from.source_stat {
        points += 8.0 * l.ok.min(1.0) - 25.0 * l.fail.min(2.0);
    }
    let habit = from.learned.map_or(0.0, |(history, servers)| {
        let via = Via {
            addon_url: from.addon_url,
            torrent: t.torrent,
            servers,
        };
        let look = habits::look(&t, resolution, language >= 14.0, from.addon_url, prefs);
        history.habits.points(&look, history.chance(via))
    });
    let binge = prefs
        .binge
        .as_ref()
        .map_or(0.0, |last| binge_points(s, from.addon_url, last));
    // Addons usually sort their own best first; the person's addon order breaks ties.
    points -= (from.index as f64 * 0.4).min(6.0);
    points -= from.position as f64 * 0.5;
    Some(Parts {
        base: points,
        habit,
        binge,
        seen: looked.max(0.0),
        tier,
        language,
        vague,
        resolution,
        fit,
    })
}

/// Points for a torrent's peers. A torrent that never opens costs half a minute, so this follows
/// how many real ones did (`docs/autopick.md`, *Reading the file*): a fifth of those with one to
/// four peers, half of those with five to nineteen, nine in ten from fifty on, a third of those
/// that say nothing. Many peers are still no better than a web source, which starts at once.
fn swarm_points(seeders: Option<u32>) -> f64 {
    match seeders {
        Some(0) => -30.0,
        Some(n) => {
            let known = -16.0 + 6.0 * (1.0 + n as f64).ln();
            // Beyond sixty, more only break ties.
            let many = 0.3 * (1.0 + n as f64 / 60.0).ln();
            known.min(10.0) + many.min(1.0) - 1.5 * 5u32.saturating_sub(n) as f64
        }
        None => -8.0,
    }
}

/// What a source seen to play gains at most.
const SEEN: f64 = 12.0;

/// Points for how a source answered when it was looked at ([`check`]). One that showed its first
/// bytes is worth more than a better promise: half the web sources real add-ons send don't open
/// (`docs/autopick.md`, *Reading the file*).
fn check_points(c: &Check) -> f64 {
    match c.verdict {
        // Still in the list: a check is no player.
        Verdict::Dead => -100.0,
        Verdict::Silent => -40.0,
        Verdict::Busy => -35.0,
        Verdict::Plays => {
            let start = SEEN - (c.first_ms as f64 / 1000.0).min(8.0);
            // A server slower than the film needs stops it every few minutes.
            let slow = match c.pace() {
                Some(pace) if pace < 0.7 => 25.0,
                Some(pace) if pace < SLOW => 10.0,
                _ => 0.0,
            };
            // One that says neither its length nor its picture (a playlist): its first bytes
            // are fine, and that is all there is to know.
            let sure = if c.facts.secs > 0.0 || c.facts.width > 0 {
                0.0
            } else {
                6.0
            };
            start - slow - sure
        }
    }
}

/// Points for the audio a label names: the person's language, two languages unsaid (a little),
/// or a dub in a third language (against it).
fn language_points(text: &str, prefs: &Prefs) -> f64 {
    // "Legendado PT-BR": the subtitles are in Portuguese, the sound is the original.
    if subtitled_only(text) {
        return 0.0;
    }
    let text = &sound_of(text);
    // French for the same, with the flag of its subtitles.
    if has_word(text, "vostfr")
        && !["vff", "vf", "truefrench", "french", "multi", "dual"]
            .iter()
            .any(|m| has_word(text, m))
    {
        let theirs = prefs.weak_markers.iter().any(|m| m == "vostfr");
        return if theirs { 6.0 } else { 0.0 };
    }
    let marked = |markers: &[String]| markers.iter().any(|m| has_marker(text, m));
    let foreign = marked(&prefs.foreign_markers);
    if marked(&prefs.lang_markers) {
        // A bare 🇵🇹 may be a Brazilian dub (as a widely used add-on writes it) or a
        // European one: a little less than a label that says which.
        let sure = prefs
            .lang_markers
            .iter()
            .any(|m| m != "🇵🇹" && has_marker(text, m));
        if sure { 15.0 } else { 14.0 }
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

/// Whether a link is worth playing at once (see [`GOOD_ENOUGH`]): judged alone, on paper.
pub fn good_enough(s: &Stream, prefs: &Prefs) -> bool {
    score(s, &Origin::default(), prefs).is_some_and(|p| p >= GOOD_ENOUGH)
}

/// What an addon's answer is worth to someone waiting to play, by its best link among those
/// `usable` (not tried yet, playable here): on paper, except that a link from an addon or a
/// server that mostly fails here is no reason to stop waiting for the others.
pub fn worth(
    found: &Found,
    history: &History,
    prefs: &Prefs,
    usable: impl Fn(&Stream) -> bool,
) -> Worth {
    let streams: Vec<&Stream> = found.streams.iter().take(MAX_PER_ADDON).collect();
    let of = |s: &Stream, names: &[String]| {
        let Some(p) = parts(s, &Origin::default(), prefs).filter(|_| usable(s)) else {
            return Worth::Nothing;
        };
        let torrent = is_torrent(s);
        let via = Via {
            addon_url: &found.addon_url,
            torrent,
            servers: names,
        };
        let fails = history.chance(via).is_some_and(|plays| plays < 0.4);
        if p.total(None, None) < GOOD_ENOUGH || fails {
            return Worth::Usable;
        }
        if !torrent && p.all_asked(prefs) {
            Worth::Best
        } else {
            Worth::Good
        }
    };
    servers(&streams)
        .iter()
        .zip(&streams)
        .map(|(names, s)| of(s, names))
        .max()
        .unwrap_or_default()
}

/// How sure the best source is, for whoever waits to play it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sure {
    /// The file itself was seen to be all the person asked for: waiting for anything is a waste.
    Settled,
    /// From a server that nearly always played here: its word will do.
    Trusted,
    /// As sure as it gets: its file was seen, or can't be from here (a torrent, a debrid
    /// source).
    Enough,
    /// Only its label speaks for it, and a look may still tell.
    Unseen,
}

/// How often a server must have played here for its word to do ([`Sure::Trusted`]): a wrong try
/// costs a few seconds, a look about one.
const TRUSTED: f64 = 0.8;

/// How sure `best`, the first of a ranking made with `history`, is.
pub fn sure(best: &Candidate, history: &History, prefs: &Prefs) -> Sure {
    let s = &best.stream;
    if let Some(check) = history.checks.get(&source_key(s)) {
        let from = Origin {
            addon_url: &best.addon_url,
            check: Some(check),
            ..Origin::default()
        };
        // From a server fast enough: a slow one is worth the wait for another.
        let all = check.verdict == Verdict::Plays
            && check.keeps_up()
            && parts(s, &from, prefs).is_some_and(|p| p.all_asked(prefs));
        return if all { Sure::Settled } else { Sure::Enough };
    }
    let via = Via {
        addon_url: &best.addon_url,
        torrent: false,
        servers: &best.servers,
    };
    if !may_look(s) {
        Sure::Enough
    } else if history.chance(via).is_some_and(|plays| plays >= TRUSTED) {
        Sure::Trusted
    } else {
        Sure::Unseen
    }
}

/// Whether `c`, behind `best` by its label, would pass it if a look showed that it plays.
pub fn may_pass(c: &Candidate, best: &Candidate, prefs: &Prefs) -> bool {
    let tier = |c: &Candidate| quality_points(prefs.quality, c.resolution);
    // As in [`Parts::total`]: nothing seen makes up for a step of the picture.
    let a_step_below = !may_look(&best.stream) && tier(c) < tier(best);
    !a_step_below && c.score + SEEN > best.score
}

/// The names of the server behind the source called `key` ([`source_key`]) in an add-on's answer,
/// as [`Candidate::servers`] has them.
pub fn server_names(found: &Found, key: &str) -> Option<Vec<String>> {
    let streams: Vec<&Stream> = found.streams.iter().take(MAX_PER_ADDON).collect();
    let at = streams.iter().position(|s| source_key(s) == key)?;
    Some(servers(&streams).swap_remove(at))
}

/// `picked` was chosen by hand where automatic mode would have played `other`: the leanings that
/// changes ([`habits`]). Each comes with its add-on's address.
pub fn habits_after(
    history: &History,
    prefs: &Prefs,
    picked: (&str, &Stream),
    other: (&str, &Stream),
) -> Vec<(String, habits::Leaning)> {
    let look = |(addon_url, s): (&str, &Stream)| {
        let text = label(s);
        let t = traits::read(s, &text);
        let seen = history.checks.get(&source_key(s));
        let resolution = seen.and_then(|c| c.facts.class()).unwrap_or(t.resolution);
        let own = !prefs.lang_markers.is_empty() && language_points(&text, prefs) >= 14.0;
        habits::look(&t, resolution, own, addon_url, prefs)
    };
    history.habits.after(&look(picked), &look(other))
}

/// Rank every playable stream best-first. Consecutive tries are spread across addons, so one
/// addon that is down today can't burn every attempt. A link several addons offer is tried
/// once, under the addon where it scores best.
pub fn rank(found: &[Found], history: &History, prefs: &Prefs) -> Vec<Candidate> {
    rank_left(found, history, prefs, |_| false)
}

/// [`rank`], without the links already `tried` in this sitting. They still count: each one of
/// an addon's makes room for the others' ([`spread`]), so that one that is down can't burn every
/// try although the player asks anew after each failure.
pub fn rank_left(
    found: &[Found],
    history: &History,
    prefs: &Prefs,
    tried: impl Fn(&Stream) -> bool,
) -> Vec<Candidate> {
    let mut scored: Vec<(&Found, &Stream, Parts, Vec<String>)> = found
        .iter()
        .flat_map(|f| {
            let streams: Vec<&Stream> = f.streams.iter().take(MAX_PER_ADDON).collect();
            servers(&streams)
                .into_iter()
                .zip(streams)
                .enumerate()
                .map(move |(i, (names, s))| (f, i, s, names))
        })
        .filter_map(|(f, i, s, names)| {
            let from = Origin {
                addon_url: &f.addon_url,
                index: i,
                position: f.position,
                stat: history.addon(&f.addon_url, is_torrent(s)),
                server_stat: history.server(&f.addon_url, is_torrent(s), &names),
                learned: Some((history, &names)),
                source_stat: history.sources.get(&source_key(s)),
                check: history.checks.get(&source_key(s)),
                top_tier: None,
                keep_mismatch: true,
            };
            parts(s, &from, prefs).map(|p| (f, s, p, names))
        })
        .collect();
    // Links naming another episode go when a link that can play names this one: the labels
    // read right. One the filters drop (a torrent with torrents off) doesn't count, nor one
    // that only repeats what was asked.
    let named = Some((EpisodeFit::Match, false));
    if scored.iter().any(|(_, _, p, _)| p.fit == named) {
        scored.retain(|(_, _, p, _)| !matches!(p.fit, Some((EpisodeFit::Mismatch, _))));
    }
    // The best picture among links worth playing on their own (see `Origin::top_tier`), and
    // among those of them that can't be looked at: torrents and debrid sources.
    let best_of = |wanted: &dyn Fn(&Stream) -> bool| {
        let worthy = scored.iter().filter(|(_, _, p, _)| p.base >= GOOD_ENOUGH);
        let tiers = worthy
            .filter(|(_, s, ..)| wanted(s))
            .map(|(_, _, p, _)| p.tier);
        tiers.max_by(f64::total_cmp)
    };
    let top_tier = best_of(&|_| true);
    let unseen_tier = best_of(&|s| !history.checks.is_empty() && !may_look(s));
    let mut pool: Vec<Candidate> = scored
        .into_iter()
        .map(|(f, s, p, servers)| Candidate {
            servers,
            resolution: p.resolution,
            stream: s.clone(),
            addon_url: f.addon_url.clone(),
            addon_name: f.addon_name.clone(),
            score: p.total(top_tier, unseen_tier),
        })
        .collect();
    // Stable: equal scores keep the addons' order.
    pool.sort_by(|a, b| b.score.total_cmp(&a.score));
    let mut seen = HashSet::new();
    pool.retain(|c| seen.insert(source_key(&c.stream)));
    // By kind: torrents left out because their engine is down say nothing of the web links.
    let mut before: HashMap<(String, bool), u32> = HashMap::new();
    pool.retain(|c| {
        let gone = tried(&c.stream);
        if gone {
            let kind = (c.addon_url.clone(), is_torrent(&c.stream));
            *before.entry(kind).or_default() += 1;
        }
        !gone
    });
    // "Avoid torrents": every direct link first, however low its score; torrents only after.
    if prefs.torrents == TorrentPolicy::Avoid {
        let (direct, torrents): (Vec<_>, Vec<_>) =
            pool.into_iter().partition(|c| !is_torrent(&c.stream));
        let mut out = spread(direct, &before);
        out.extend(spread(torrents, &before));
        return out;
    }
    spread(pool, &before)
}

/// Re-order a list sorted best first: each pick pays a small penalty per earlier pick from the
/// same addon (`before`: those of earlier lists, by addon and kind), so one addon's links don't
/// fill every attempt. Every addon's own links stay in
/// order, so only the head of each competes: linear in the links, not quadratic.
fn spread(pool: Vec<Candidate>, before: &HashMap<(String, bool), u32>) -> Vec<Candidate> {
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
                let kind = (head.addon_url.clone(), is_torrent(&head.stream));
                let earlier = picked[i] + before.get(&kind).copied().unwrap_or(0);
                let value = head.score - 10.0 * earlier as f64;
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

    /// Real answers of Brazilian add-ons: a torrent hanging on one peer loses to a web source a
    /// step below in picture, subtitles in Portuguese are no Portuguese audio, and a flag that
    /// may be a Brazilian dub or a European one counts a little less than the sure one.
    #[test]
    fn real_brazilian_labels_rank_as_a_person_would() {
        let first = |quality: Quality, streams: Vec<Stream>| {
            let list = vec![found("a", 0, streams)];
            let prefs = Prefs::for_language(quality, "pt-BR");
            rank(&list, &History::default(), &prefs)[0].stream.clone()
        };
        let lonely = torrent(
            "Site 1080p\n🔀 Dual (🇧🇷 PT-BR)\n🎞️ BluRay\n📦 11.59 GB · 👥 1",
            "lonely",
        );
        let healthy = torrent(
            "Site 1080p\n🔀 Dual (🇧🇷 PT-BR)\n🎞️ BluRay\n📦 2.87 GB · 👥 60",
            "healthy",
        );
        let web = http("Site 720p\n🇧🇷 Dublado", "https://x/web");
        let pick = first(Quality::Best, vec![lonely, web.clone()]);
        assert_eq!(pick.url.as_deref(), Some("https://x/web"));
        let pick = first(Quality::Best, vec![web, healthy]);
        assert_eq!(pick.info_hash.as_deref(), Some("healthy"));

        let subbed = http("Site · Legendado PT-BR · Full HD", "https://x/sub");
        let dubbed = http("Site · Dublado · Full HD", "https://x/dub");
        let pick = first(Quality::Fhd, vec![subbed, dubbed]);
        assert_eq!(pick.url.as_deref(), Some("https://x/dub"));
        let either = http("Site 1080p\n🇵🇹 Portugal PT", "https://x/pt");
        let brazil = http("Site 1080p\n🇧🇷 Dublado", "https://x/br");
        let plain = http("Site 1080p", "https://x/plain");
        let pick = first(Quality::Fhd, vec![either.clone(), brazil]);
        assert_eq!(pick.url.as_deref(), Some("https://x/br"));
        let pick = first(Quality::Fhd, vec![plain, either]);
        assert_eq!(pick.url.as_deref(), Some("https://x/pt"));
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

    /// What ends the wait for slower add-ons, and how soon.
    #[test]
    fn an_answer_is_worth_what_its_best_link_is() {
        let prefs = Prefs::for_language(Quality::Fhd, "pt-BR");
        let of = |label: &str, prefs: &Prefs, history: &History| {
            let f = found(
                "a",
                0,
                vec![http("CAM", "https://x/cam"), http(label, "https://x/1")],
            );
            worth(&f, history, prefs, |_| true)
        };
        let none = History::default();
        assert_eq!(of("Site 1080p Dublado", &prefs, &none), Worth::Best);
        // The original audio, or a step below in picture: better may come.
        assert_eq!(of("Site 1080p", &prefs, &none), Worth::Good);
        assert_eq!(of("Site 720p Dublado", &prefs, &none), Worth::Good);
        assert_eq!(of("Site HDCAM 1080p Dublado", &prefs, &none), Worth::Usable);
        let english = Prefs::for_language(Quality::Fhd, "en");
        assert_eq!(of("Site 1080p", &english, &none), Worth::Best);
        // A word for the picture, not its pixels.
        assert_eq!(of("Site Full HD Dublado", &prefs, &none), Worth::Good);
        // Another release than the last episode's.
        let binge = Prefs {
            binge: Some(Binge::default()),
            ..prefs.clone()
        };
        assert_eq!(of("Site 1080p Dublado", &binge, &none), Worth::Good);
        // It mostly fails here.
        let mut history = History::default();
        let broken = AddonStat {
            fail: 3.0,
            ..Default::default()
        };
        history.addons.insert(addon_key("a", false), broken);
        assert_eq!(of("Site 1080p Dublado", &prefs, &history), Worth::Usable);
        // Tried already, or a torrent.
        let f = found("a", 0, vec![http("Site 1080p Dublado", "https://x/1")]);
        assert_eq!(worth(&f, &none, &prefs, |_| false), Worth::Nothing);
        let f = found("a", 0, vec![torrent("1080p Dublado 👤 90", "h")]);
        assert_eq!(worth(&f, &none, &prefs, |_| true), Worth::Good);
    }

    /// What a label says of its subtitles is no word on its sound, for anybody.
    #[test]
    fn subtitles_are_no_audio() {
        let points = |language: &str, label: &str| {
            let prefs = Prefs::for_language(Quality::Fhd, language);
            language_points(&label.to_lowercase(), &prefs)
        };
        for label in [
            "Site · Legendado PT-BR · 1080p",
            "Serie.S01E02.LEG.PTBR",
            "[RD⚡] 1080p 🇬🇧 📝 🇧🇷 / 🇪🇸",
            "1080p\nSubs / 🇧🇷 / 🇪🇸",
            "Áudio: Inglês | Legendas: Português",
            "Legendas: Português | Áudio: Inglês",
        ] {
            assert_eq!(points("pt-BR", label), 0.0, "{label}");
            assert_eq!(points("en", label), 0.0, "{label}");
        }
        assert_eq!(points("it", "Show S01E05 1080p WEB-DL ENG SUB ITA"), 0.0);
        assert_eq!(points("fr", "🇫🇷 VOSTFR 1080p"), 6.0);
        assert_eq!(points("en", "🇫🇷 VOSTFR 1080p"), 0.0);
        // The sound is still read beside them.
        assert_eq!(points("pt-BR", "Áudio: Português | Legendas: Inglês"), 15.0);
        assert_eq!(points("pt-BR", "Dublado e Legendado 1080p"), 15.0);
        assert_eq!(points("fr", "🇫🇷 MULTi VFF + VOSTFR"), 15.0);
        assert_eq!(points("en", "Site · Dublado · 1080p"), -30.0);
    }

    /// The sharpest picture was asked for: a healthy 4K torrent of a usual size goes first.
    #[test]
    fn a_healthy_4k_torrent_beats_a_web_step_down() {
        let k4 = torrent("Movie.2023.2160p.WEB-DL.HDR 👤 500 💾 25 GB", "k4");
        let web = http("Site 1080p WEB-DL", "https://x/web");
        let first = |quality: Quality| {
            let prefs = Prefs {
                quality,
                ..Prefs::default()
            };
            let list = [
                found("a", 0, vec![web.clone()]),
                found("b", 1, vec![k4.clone()]),
            ];
            rank(&list, &History::default(), &prefs)[0].stream.clone()
        };
        assert_eq!(first(Quality::Best).info_hash.as_deref(), Some("k4"));
        assert!(first(Quality::Fhd).url.is_some());
    }

    /// An add-on that writes the episode asked for proves nothing about the other labels: sources
    /// that number it another way stay as a last resort.
    #[test]
    fn an_echo_of_the_episode_asked_for_rules_nothing_out() {
        let prefs = Prefs {
            episode: Some((21, 159)),
            ..Prefs::default()
        };
        let echo = http("Site\n🌀 T21·E159 1080p", "https://x/echo");
        let other = torrent("Show S13E159 1080p 👤 40", "other");
        let list = vec![found("a", 0, vec![echo, other.clone()])];
        let ranked = rank(&list, &History::default(), &prefs);
        assert_eq!(ranked.len(), 2);
        assert_eq!(ranked[1].stream.info_hash.as_deref(), Some("other"));
        // A file named for the episode does rule the others out.
        let named = http("Show.S21E159.1080p", "https://x/named");
        let list = vec![found("a", 0, vec![named, other])];
        assert_eq!(rank(&list, &History::default(), &prefs).len(), 1);
    }

    /// A record from before the kinds were told apart stands for both only until one of them has
    /// its own: an add-on's good web links earn its torrents nothing.
    #[test]
    fn an_older_record_steps_back_once_the_kinds_are_told_apart() {
        let mut history = History::default();
        let good = AddonStat {
            ok: 3.0,
            fail: 0.0,
            avg_ms: 900.0,
        };
        history.addons.insert("a".into(), good);
        assert_eq!(history.addon("a", true), Some(&good));
        history.addons.insert(addon_key("a", false), good);
        assert_eq!(history.addon("a", true), None);
        assert_eq!(history.addon("a", false), Some(&good));
    }

    /// One server behind an add-on is down, another crawls: their neighbours don't pay for it.
    #[test]
    fn a_server_is_judged_apart_from_its_neighbours() {
        let source = |server: &str| {
            http(
                &format!("Site 1080p\nServidor {server}"),
                &format!("https://x/{server}"),
            )
        };
        let list = vec![found(
            "a",
            0,
            vec![
                source("Down"),
                source("Slow"),
                source("Fine"),
                source("New"),
            ],
        )];
        let mut history = History::default();
        let mut learn = |server: &str, ok: f64, fail: f64, avg_ms: f64| {
            let stat = AddonStat { ok, fail, avg_ms };
            let key = server_key("a", false, &format!("servidor {server}"));
            history.addons.insert(key, stat);
        };
        learn("down", 0.0, 2.0, 0.0);
        learn("slow", 1.0, 0.0, 16_000.0);
        learn("fine", 1.0, 0.0, 1_500.0);
        let addon = AddonStat {
            ok: 2.0,
            fail: 1.0,
            avg_ms: 5_000.0,
        };
        history.addons.insert(addon_key("a", false), addon);
        let order: Vec<String> = rank(&list, &history, &Prefs::default())
            .into_iter()
            .map(|c| c.servers[0].clone())
            .collect();
        assert_eq!(
            order,
            [
                "servidor fine",
                "servidor new",
                "servidor slow",
                "servidor down"
            ]
        );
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
    fn a_screen_that_shows_hdr_gets_it_between_sources_alike() {
        let on = |hdr: bool, one: &str, other: &str| {
            let (one, other) = (http(one, "https://x/sdr"), http(other, "https://x/hdr"));
            let list = vec![found("a", 0, vec![one, other])];
            let prefs = Prefs {
                quality: Quality::Best,
                hdr,
                ..Prefs::default()
            };
            hashes(&rank(&list, &History::default(), &prefs))[0].to_string()
        };
        let (sdr, hdr10) = ("Movie 2160p BluRay", "Movie 2160p WEB-DL HDR10+");
        assert_eq!(on(true, sdr, hdr10), "https://x/hdr");
        assert_eq!(on(false, sdr, hdr10), "https://x/sdr");
        // Dolby Vision alone counts for less: the desktop's player shows it, and a browser that
        // doesn't never gets this far (`browser_playable`).
        let (web, dv) = ("Movie 2160p WEB-DL", "Movie 2160p WEB-DL DV");
        assert_eq!(on(true, web, dv), "https://x/hdr");
        assert_eq!(on(false, web, dv), "https://x/sdr");
        // The sharper picture is still the better one.
        assert_eq!(on(true, sdr, "Movie 1080p HDR"), "https://x/sdr");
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

    /// More peers are never worse, and a crowd is still no better than a web source that plays.
    #[test]
    fn peers_count_by_how_many_torrents_open() {
        let points: Vec<f64> = (0..2000).map(|n| swarm_points(Some(n))).collect();
        assert!(points.windows(2).all(|w| w[0] <= w[1]));
        let unsaid = swarm_points(None);
        assert!(points[2] < unsaid && unsaid < points[6], "a third open");
        assert!(points[1999] <= 11.0);
        assert!(points[1999] < 14.0, "a web source's own");
    }

    fn seen(verdict: Verdict, height: u32, kbps: u32) -> Check {
        Check {
            verdict,
            facts: container::Facts {
                width: height * 16 / 9,
                height,
                secs: 6000.0,
                audio: vec![],
            },
            // 4 Mb/s.
            size: 3_000_000_000,
            kbps,
            first_ms: 500,
        }
    }

    #[test]
    fn what_a_look_saw_moves_a_source() {
        let p = Prefs::default();
        let first = |checks: &[(&str, Check)]| {
            let links = [
                http("1080p WEB-DL", "https://a/1"),
                http("1080p", "https://b/2"),
                http("720p", "https://c/3"),
            ];
            let history = History {
                checks: checks
                    .iter()
                    .map(|(url, c)| (url.to_string(), c.clone()))
                    .collect(),
                ..History::default()
            };
            let ranked = rank(&[found("addon", 0, links.into())], &history, &p);
            assert_eq!(ranked.len(), 3, "a look never drops one");
            let sure = sure(&ranked[0], &history, &p);
            (ranked[0].stream.url.clone().unwrap(), sure)
        };
        let of = |url: &str, sure: Sure| (url.to_string(), sure);
        assert_eq!(first(&[]), of("https://a/1", Sure::Unseen));
        for bad in [Verdict::Dead, Verdict::Silent, Verdict::Busy] {
            let one = ("https://a/1", seen(bad, 0, 0));
            assert_eq!(first(&[one]), of("https://b/2", Sure::Unseen), "{bad:?}");
        }
        let plays = seen(Verdict::Plays, 1080, 20_000);
        assert_eq!(
            first(&[("https://b/2", plays.clone())]),
            of("https://b/2", Sure::Settled)
        );
        // Sharp enough and too slow: another that may be neither goes first.
        let slow = seen(Verdict::Plays, 1080, 1500);
        assert_eq!(first(&[("https://a/1", slow)]).0, "https://b/2");
        // All say 1080p; two are 720p in truth.
        let less = seen(Verdict::Plays, 720, 20_000);
        assert_eq!(
            first(&[("https://a/1", less.clone()), ("https://b/2", plays)]),
            of("https://b/2", Sure::Settled)
        );
        // Seen, and not all that was asked for.
        let dead = seen(Verdict::Dead, 0, 0);
        let rest = [
            ("https://a/1", less),
            ("https://b/2", dead.clone()),
            ("https://c/3", dead),
        ];
        assert_eq!(first(&rest), of("https://a/1", Sure::Enough));
    }

    /// The file's own languages count for the person, never against.
    #[test]
    fn a_dub_found_in_the_file_counts() {
        let p = Prefs::for_language(Quality::Fhd, "pt-BR");
        let link = http("1080p", "https://a/1");
        let points = |audio: &[&str]| {
            let mut c = seen(Verdict::Plays, 1080, 20_000);
            c.facts.audio = audio.iter().map(|l| l.to_string()).collect();
            let from = Origin {
                check: Some(&c),
                ..Origin::default()
            };
            score(&link, &from, &p).unwrap()
        };
        assert_eq!(points(&["por"]), points(&[]) + 15.0);
        assert_eq!(points(&["eng", "pt-br"]), points(&["por"]));
        assert_eq!(points(&["rus"]), points(&[]));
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
                    servers: Vec::new(),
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
            let got: Vec<_> = spread(pool, &HashMap::new())
                .into_iter()
                .map(|c| c.stream.url)
                .collect();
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
