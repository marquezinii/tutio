//! "Skip intro", "Skip recap" and "Skip credits": where those parts of a video are, and the
//! scene that may come after the credits.
//!
//! Three sources, merged by [`merge`]:
//! - **the file's own chapters** (mpv's `chapter-list` on the desktop): exact for this very file
//!   and local, nothing leaves the device. A chapter counts only when its whole title is one of
//!   a short list of names ([`chapter_kind`]): "Opening" yes, "Operation Overlord" no.
//!   Android has none: Media3 1.9 reads no Matroska or MP4 chapters (only MP3's ID3 ones).
//! - **AniSkip** (api.aniskip.com), community times for anime, by MyAnimeList id and episode.
//!   Asked only for add-on ids that name an anime (`mal:<id>:<ep>`, `kitsu:<id>:<ep>`, see
//!   [`anime_episode`]), never for anything else, and only while the setting
//!   [`keys::ANISKIP`](crate::keys::ANISKIP) is on. A Kitsu id is turned into a MyAnimeList one
//!   through Kitsu's public mappings. The requests carry the ids in their address and nothing
//!   else (no add-on headers, no account); answers are cached in the response cache.
//! - **IntroDB** ([`introdb`]), community times for the films and episodes with an IMDb id, under
//!   the same setting and with the same care: only the title's numbers are sent. Not in the
//!   browser ([`SkipTimes::without_introdb`]), where it answers no page but its own.
//!
//! Any failure (offline, a slow or broken answer) only means no button.

pub mod introdb;

use std::sync::Mutex;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::addon::AddonClient;
use crate::error::{Error, Result};
use crate::keys;
use crate::store::Store;
use crate::types::{lenient_vec, or_default};

/// What a segment holds; the button names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SkipKind {
    Intro,
    Recap,
    Credits,
    /// A scene after the credits, or between two runs of them: to be told about, never skipped.
    Scene,
}

/// A part of the video to offer skipping, in seconds of the file.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Segment {
    pub kind: SkipKind,
    pub start: f64,
    pub end: f64,
    /// Certain enough to skip without asking: from the file's chapters, from AniSkip, or sent to
    /// IntroDB by more than one person.
    pub sure: bool,
}

/// One entry of mpv's `chapter-list`.
#[derive(Debug, Clone, Deserialize)]
pub struct Chapter {
    #[serde(default)]
    pub title: Option<String>,
    pub time: f64,
}

// ---- add-on ids ------------------------------------------------------------------------------

/// An anime episode as AniSkip's neighbours know it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Anime {
    /// MyAnimeList's id: AniSkip's own.
    Mal { id: u64, episode: u32 },
    /// Kitsu's id (the anime-kitsu add-on): needs Kitsu's mapping to MyAnimeList first.
    Kitsu { id: u64, episode: u32 },
}

/// The anime episode an add-on's video id names, or `None` for every other id (IMDb's `tt…`,
/// other catalogs, anything malformed): those never reach AniSkip or Kitsu. `mal:<id>:<ep>` and
/// `kitsu:<id>:<ep>`; a bare `mal:<id>` / `kitsu:<id>` only for a movie, which AniSkip counts as
/// episode 1.
pub fn anime_episode(kind: &str, video_id: &str) -> Option<Anime> {
    let parts: Vec<&str> = video_id.split(':').collect();
    fn number(s: &str) -> Option<&str> {
        (!s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())).then_some(s)
    }
    let id: u64 = number(parts.get(1)?)?.parse().ok().filter(|&n| n > 0)?;
    let episode: u32 = match parts.len() {
        2 if kind == "movie" => 1,
        3 => number(parts[2])?.parse().ok()?,
        _ => return None,
    };
    match parts[0] {
        "mal" => Some(Anime::Mal { id, episode }),
        "kitsu" => Some(Anime::Kitsu { id, episode }),
        _ => None,
    }
}

// ---- chapters --------------------------------------------------------------------------------

const INTRO_NAMES: &[&str] = &[
    "opening",
    "op",
    "intro",
    "introduction",
    "opening credits",
    "opening titles",
    "opening theme",
    "opening song",
    "intro song",
    "theme song",
    "abertura",
    "apertura",
    "vorspann",
    "générique de début",
    "generique de debut",
];
/// The names above that also go to the scene before the opening: in a file that names its
/// opening otherwise ("OP"), that is what they are.
const OPENING_OR_SCENE: &[&str] = &["intro", "introduction"];
const RECAP_NAMES: &[&str] = &[
    "recap",
    "previously",
    "previously on",
    "resumo",
    "recapitulação",
    "recapitulacao",
    "anteriormente",
    "resumen",
    "recapitulación",
    "recapitulacion",
    "récapitulatif",
    "recapitulatif",
    "précédemment",
    "precedemment",
    "rückblick",
    "ruckblick",
    "was bisher geschah",
    "zusammenfassung",
];
const CREDITS_NAMES: &[&str] = &[
    "ending",
    "ed",
    "credits",
    "end credits",
    "ending credits",
    "closing credits",
    "ending theme",
    "ending song",
    "outro",
    "créditos",
    "creditos",
    "créditos finais",
    "creditos finais",
    "encerramento",
    "créditos finales",
    "creditos finales",
    "générique de fin",
    "generique de fin",
    "abspann",
    "nachspann",
];
/// The next episode's preview, after the credits: skipped with them, and only near the end
/// (a "preview" early on is something else).
const PREVIEW_NAMES: &[&str] = &[
    "preview",
    "next episode preview",
    "next episode",
    "next time",
    "prévia",
    "previa",
    "próximo episódio",
    "proximo episodio",
    "avance",
    "aperçu",
    "apercu",
    "vorschau",
];

/// A chapter's title lowercased, punctuation to spaces, a trailing number dropped ("OP 2",
/// "OP2", "Ending - 1" → "op", "ed", "ending").
fn normalize(title: &str) -> String {
    let lower = title.to_lowercase();
    let mut words: Vec<String> = lower
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect();
    while words.len() > 1
        && words
            .last()
            .is_some_and(|w| w.bytes().all(|b| b.is_ascii_digit()))
    {
        words.pop();
    }
    if let [only] = words.as_mut_slice() {
        for short in ["op", "ed"] {
            if let Some(rest) = only.strip_prefix(short)
                && !rest.is_empty()
                && rest.bytes().all(|b| b.is_ascii_digit())
            {
                *only = short.to_owned();
            }
        }
    }
    words.join(" ")
}

/// What a chapter titled `title` is, judged by its whole (normalized) title against short
/// lists of names in the app's languages; `None` for anything else. Previews come back as
/// credits; [`from_chapters`] keeps them only near the end.
pub fn chapter_kind(title: &str) -> Option<(SkipKind, bool)> {
    let t = normalize(title);
    if INTRO_NAMES.contains(&t.as_str()) {
        Some((SkipKind::Intro, false))
    } else if RECAP_NAMES.contains(&t.as_str()) {
        Some((SkipKind::Recap, false))
    } else if CREDITS_NAMES.contains(&t.as_str()) {
        Some((SkipKind::Credits, false))
    } else if PREVIEW_NAMES.contains(&t.as_str()) {
        Some((SkipKind::Credits, true))
    } else {
        None
    }
}

/// Shorter than this is no part worth a button (and likely a marker, not a span).
const MIN_SEGMENT: f64 = 5.0;

/// The longest believable part of each kind, in seconds; and no part may be half the title.
fn max_len(kind: SkipKind) -> f64 {
    match kind {
        SkipKind::Intro => 5.0 * 60.0,
        SkipKind::Recap => 10.0 * 60.0,
        SkipKind::Credits => 15.0 * 60.0,
        SkipKind::Scene => 10.0 * 60.0,
    }
}

fn believable(kind: SkipKind, start: f64, end: f64, duration: f64) -> bool {
    let len = end - start;
    start.is_finite()
        && end.is_finite()
        && start >= 0.0
        && len >= MIN_SEGMENT
        && len <= max_len(kind)
        && len <= duration / 2.0
}

/// The parts the file's own chapters name. A chapter runs to the next one (the last to the end);
/// one chapter alone says nothing; the credits and the preview after them are one part. "Intro"
/// next to an "OP" is the scene before it, and no part at all.
pub fn from_chapters(chapters: &[Chapter], duration: f64) -> Vec<Segment> {
    if !duration.is_finite() || duration <= 0.0 || chapters.len() < 2 {
        return Vec::new();
    }
    let mut sorted: Vec<&Chapter> = chapters.iter().filter(|c| c.time.is_finite()).collect();
    sorted.sort_by(|a, b| a.time.total_cmp(&b.time));
    let either = |c: &Chapter| {
        let name = c.title.as_deref().map(normalize);
        name.is_some_and(|n| OPENING_OR_SCENE.contains(&n.as_str()))
    };
    let kind_of = |c: &Chapter| c.title.as_deref().and_then(chapter_kind);
    let names_its_opening = sorted
        .iter()
        .any(|c| kind_of(c).is_some_and(|(k, _)| k == SkipKind::Intro) && !either(c));
    let mut out: Vec<Segment> = Vec::new();
    for (i, c) in sorted.iter().enumerate() {
        let Some((kind, preview)) = kind_of(c) else {
            continue;
        };
        if preview && c.time < duration / 2.0 || names_its_opening && either(c) {
            continue;
        }
        let start = c.time.max(0.0);
        let end = sorted.get(i + 1).map_or(duration, |n| n.time).min(duration);
        match out.last_mut() {
            Some(last)
                if kind == SkipKind::Credits
                    && last.kind == kind
                    && (start - last.end).abs() <= 1.0 =>
            {
                last.end = end;
            }
            _ => out.push(Segment {
                kind,
                start,
                end,
                sure: true,
            }),
        }
    }
    out.retain(|s| believable(s.kind, s.start, s.end, duration));
    out
}

// ---- AniSkip ---------------------------------------------------------------------------------

/// One AniSkip time as kept in the cache (the API's answer, reduced).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AniSkipTime {
    /// `op`, `ed`, `mixed-op`, `mixed-ed` or `recap`.
    pub kind: String,
    pub start: f64,
    pub end: f64,
    /// Length of the release it was measured on.
    pub length: f64,
}

#[derive(Deserialize)]
struct SkipTimesResponse {
    #[serde(default)]
    found: bool,
    #[serde(default, deserialize_with = "lenient_vec")]
    results: Vec<SkipResult>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SkipResult {
    interval: Interval,
    skip_type: String,
    /// Unknown (0) is no length, and [`pick_aniskip`] passes over the time.
    #[serde(default, deserialize_with = "or_default")]
    episode_length: f64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Interval {
    start_time: f64,
    end_time: f64,
}

/// AniSkip's v2 `skip-times` answer: its times (none when `found` is false). Times are in
/// seconds (not stated by the API's documentation; its answers line up with episode lengths).
pub fn parse_aniskip(body: &[u8]) -> serde_json::Result<Vec<AniSkipTime>> {
    let r: SkipTimesResponse = serde_json::from_slice(body)?;
    if !r.found {
        return Ok(Vec::new());
    }
    Ok(r.results
        .into_iter()
        .map(|s| AniSkipTime {
            kind: s.skip_type,
            start: s.interval.start_time,
            end: s.interval.end_time,
            length: s.episode_length,
        })
        .collect())
}

/// How far a time's release may be from the file playing, in seconds. Times are positions:
/// a release a minute longer (a different cut, a sponsor card) would put them in the wrong
/// place, so only near-identical lengths count.
pub const LENGTH_TOLERANCE: f64 = 10.0;

/// The parts AniSkip's times give for a file of `duration` seconds: per kind, the time measured
/// on the release closest in length, within [`LENGTH_TOLERANCE`]. `mixed-op`/`mixed-ed` (an
/// opening or ending playing over the story) only when there is no plain `op`/`ed`: skipping
/// them skips some of the episode.
pub fn pick_aniskip(times: &[AniSkipTime], duration: f64) -> Vec<Segment> {
    if !duration.is_finite() || duration <= 0.0 {
        return Vec::new();
    }
    let best = |types: &[&str]| -> Option<&AniSkipTime> {
        times
            .iter()
            .filter(|t| types.contains(&t.kind.as_str()))
            .filter(|t| t.length > 0.0 && (t.length - duration).abs() <= LENGTH_TOLERANCE)
            .min_by(|a, b| {
                (a.length - duration)
                    .abs()
                    .total_cmp(&(b.length - duration).abs())
            })
    };
    let mut out = Vec::new();
    for (kind, plain, mixed) in [
        (SkipKind::Recap, "recap", None),
        (SkipKind::Intro, "op", Some("mixed-op")),
        (SkipKind::Credits, "ed", Some("mixed-ed")),
    ] {
        let found = best(&[plain]).or_else(|| mixed.and_then(|m| best(&[m])));
        if let Some(t) = found {
            let start = t.start.max(0.0);
            let end = t.end.min(duration);
            if believable(kind, start, end, duration) {
                out.push(Segment {
                    kind,
                    start,
                    end,
                    sure: true,
                });
            }
        }
    }
    out
}

/// The file's chapters win: they are exact for this file. The community's times (AniSkip's or
/// IntroDB's) fill only the kinds the chapters don't have, and never a part that overlaps one
/// already chosen, but for the scene after the credits ([`with_scene`]). Ordered by start.
pub fn merge(chapters: Vec<Segment>, community: Vec<Segment>) -> Vec<Segment> {
    let (scene, community): (Vec<_>, Vec<_>) = community
        .into_iter()
        .partition(|s| s.kind == SkipKind::Scene);
    let mut out = chapters;
    for s in community {
        let kind_known = out.iter().any(|c| c.kind == s.kind);
        let overlaps = out.iter().any(|c| s.start < c.end && c.start < s.end);
        if !kind_known && !overlaps {
            out.push(s);
        }
    }
    out.sort_by(|a, b| a.start.total_cmp(&b.start));
    // Two chapters of different kinds can't overlap, but keep the rule whole.
    let mut kept: Vec<Segment> = Vec::new();
    for s in out {
        if kept.last().is_none_or(|k| s.start >= k.end) {
            kept.push(s);
        }
    }
    with_scene(kept, scene.into_iter().next())
}

/// The scene after the credits in its place among the parts. Credits often run to the end of the
/// file, over it, whoever gave them: what it takes of them is no longer credits, so skipping them
/// stops where the scene starts and not a second later. What is left of the credits on either side
/// counts from [`MIN_SEGMENT`] up; a scene that leaves none, or that is over an intro, is a
/// mistake and goes away itself.
fn with_scene(parts: Vec<Segment>, scene: Option<Segment>) -> Vec<Segment> {
    let Some(scene) = scene else { return parts };
    let mut out = Vec::with_capacity(parts.len() + 2);
    for p in &parts {
        if scene.end <= p.start || p.end <= scene.start {
            out.push(p.clone());
            continue;
        }
        let around = [(p.start, scene.start), (scene.end, p.end)];
        let left = around.iter().filter(|(a, b)| b - a >= MIN_SEGMENT);
        let before = out.len();
        out.extend(left.map(|&(start, end)| Segment {
            start,
            end,
            ..p.clone()
        }));
        if p.kind != SkipKind::Credits || out.len() == before {
            return parts;
        }
    }
    out.push(scene);
    out.sort_by(|a, b| a.start.total_cmp(&b.start));
    out
}

/// The setting (one for AniSkip and IntroDB) is on unless set to `"0"`.
pub fn aniskip_enabled(value: Option<&str>) -> bool {
    value != Some("0")
}

// ---- cache -----------------------------------------------------------------------------------

/// Times found are kept a month (the response cache's own limit, so in practice until it is
/// pruned or Settings clears it): submissions for an episode rarely change.
pub const TIMES_MAX_AGE: i64 = 30 * 24 * 3600;
/// "No times for this episode yet" is believed a day: new episodes get theirs within days.
pub const NO_TIMES_MAX_AGE: i64 = 24 * 3600;
// A Kitsu → MyAnimeList mapping never changes: it is believed as long as the cache keeps it
// (the cache prunes entries after 30 days and Settings can clear it, so in practice Kitsu is
// asked once a month per anime watched).
/// "Kitsu knows no MyAnimeList id for this anime" is believed a week.
pub const NO_MAPPING_MAX_AGE: i64 = 7 * 24 * 3600;

fn times_key(mal: u64, episode: u32) -> String {
    format!("aniskip|{mal}|{episode}")
}

fn mapping_key(kitsu: u64) -> String {
    format!("kitsu-mal|{kitsu}")
}

fn cached(store: &Mutex<Store>, key: &str) -> Option<(String, i64)> {
    store.lock().ok()?.cache_get(key).ok().flatten()
}

fn remember(store: &Mutex<Store>, key: &str, value: &str) {
    if let Ok(s) = store.lock() {
        let _ = s.cache_put(key, value);
    }
}

// ---- client ----------------------------------------------------------------------------------

pub const ANISKIP_API: &str = "https://api.aniskip.com";
pub const KITSU_API: &str = "https://kitsu.app/api/edge";

/// Each request's time limit: the button is useless if it comes late.
const REQUEST_LIMIT: Duration = Duration::from_secs(5);
/// Both answers are a few kilobytes.
const MAX_BODY: usize = 256 * 1024;

/// AniSkip, Kitsu and IntroDB, through the app's HTTP client (its only header is Tutio's user
/// agent).
#[derive(Debug, Clone)]
pub struct SkipTimes {
    client: AddonClient,
    aniskip: String,
    kitsu: String,
    /// `None`: IntroDB is never asked.
    introdb: Option<String>,
}

impl SkipTimes {
    pub fn new(client: AddonClient) -> Self {
        Self {
            client,
            aniskip: ANISKIP_API.to_owned(),
            kitsu: KITSU_API.to_owned(),
            introdb: Some(introdb::API.to_owned()),
        }
    }

    /// In a browser: IntroDB answers only its own page there, so asking would tell it what plays
    /// and bring nothing back.
    pub fn without_introdb(mut self) -> Self {
        self.introdb = None;
        self
    }

    /// Another server (tests).
    pub fn with_introdb(mut self, base: &str) -> Self {
        self.introdb = Some(base.trim_end_matches('/').to_owned());
        self
    }

    /// Other servers (tests).
    pub fn with_bases(mut self, aniskip: &str, kitsu: &str) -> Self {
        self.aniskip = aniskip.trim_end_matches('/').to_owned();
        self.kitsu = kitsu.trim_end_matches('/').to_owned();
        self
    }

    /// The status and body of a GET, read under [`MAX_BODY`].
    async fn get(&self, url: &str) -> Result<(u16, Vec<u8>)> {
        let res = self
            .client
            .http()
            .get(url)
            .timeout(REQUEST_LIMIT)
            .send()
            .await
            .map_err(|e| Error::http(url.to_owned(), e))?;
        let status = res.status().as_u16();
        let body = crate::addon::read_capped(res, url, MAX_BODY).await?;
        Ok((status, body))
    }

    /// MyAnimeList's id for a Kitsu anime (`None`: Kitsu has none).
    pub async fn mal_for_kitsu(&self, kitsu: u64) -> Result<Option<u64>> {
        let url = format!(
            "{}/anime/{kitsu}/mappings?filter%5BexternalSite%5D=myanimelist%2Fanime",
            self.kitsu
        );
        let (status, body) = self.get(&url).await?;
        match status {
            200 => parse_kitsu_mappings(&body).map_err(|e| Error::Parse(url, e)),
            404 => Ok(None),
            s => Err(Error::Status(url, s)),
        }
    }

    /// AniSkip's times for an episode (empty: none yet). All lengths are asked
    /// (`episodeLength=0`): [`pick_aniskip`] chooses for the file playing, and one cache entry
    /// serves every release.
    pub async fn times(&self, mal: u64, episode: u32) -> Result<Vec<AniSkipTime>> {
        let url = format!(
            "{}/v2/skip-times/{mal}/{episode}?types=op&types=ed&types=mixed-op&types=mixed-ed&types=recap&episodeLength=0",
            self.aniskip
        );
        let (status, body) = self.get(&url).await?;
        match status {
            200 => parse_aniskip(&body).map_err(|e| Error::Parse(url, e)),
            // Its "not found" answer: `{"found":false,…,"statusCode":404}`.
            404 => Ok(Vec::new()),
            s => Err(Error::Status(url, s)),
        }
    }

    /// The MyAnimeList id for `anime`, from the cache or Kitsu.
    async fn mal_id(&self, store: &Mutex<Store>, anime: Anime) -> Option<u64> {
        let kitsu = match anime {
            Anime::Mal { id, .. } => return Some(id),
            Anime::Kitsu { id, .. } => id,
        };
        let key = mapping_key(kitsu);
        if let Some((v, age)) = cached(store, &key) {
            match v.parse::<u64>() {
                Ok(id) => return Some(id),
                Err(_) if age <= NO_MAPPING_MAX_AGE => return None,
                _ => {}
            }
        }
        match self.mal_for_kitsu(kitsu).await {
            Ok(found) => {
                remember(
                    store,
                    &key,
                    &found.map(|n| n.to_string()).unwrap_or_default(),
                );
                found
            }
            Err(e) => {
                tracing::debug!(error = %e, "kitsu mapping unavailable");
                None
            }
        }
    }

    /// AniSkip's times for an episode, from the cache or the network; empty on any failure.
    async fn episode_times(
        &self,
        store: &Mutex<Store>,
        mal: u64,
        episode: u32,
    ) -> Vec<AniSkipTime> {
        let key = times_key(mal, episode);
        if let Some((v, age)) = cached(store, &key)
            && let Ok(times) = serde_json::from_str::<Vec<AniSkipTime>>(&v)
        {
            let limit = if times.is_empty() {
                NO_TIMES_MAX_AGE
            } else {
                TIMES_MAX_AGE
            };
            if age <= limit {
                return times;
            }
        }
        match self.times(mal, episode).await {
            Ok(times) => {
                if let Ok(json) = serde_json::to_string(&times) {
                    remember(store, &key, &json);
                }
                times
            }
            Err(e) => {
                tracing::debug!(error = %e, "aniskip unavailable");
                Vec::new()
            }
        }
    }

    /// IntroDB's times for a title, from the cache or the network; none on any failure, which is
    /// not remembered.
    async fn introdb_times(&self, store: &Mutex<Store>, title: introdb::Title) -> introdb::Times {
        let Some(base) = &self.introdb else {
            return introdb::Times::default();
        };
        let key = title.cache_key();
        if let Some((v, age)) = cached(store, &key)
            && let Ok(times) = serde_json::from_str::<introdb::Times>(&v)
        {
            let limit = if times.is_empty() {
                NO_TIMES_MAX_AGE
            } else {
                TIMES_MAX_AGE
            };
            if age <= limit {
                return times;
            }
        }
        let url = title.url(base);
        let answer = match self.get(&url).await {
            Ok((200, body)) => introdb::parse(&body).map_err(|e| Error::Parse(url, e)),
            Ok((s, _)) => Err(Error::Status(url, s)),
            Err(e) => Err(e),
        };
        match answer {
            Ok(times) => {
                if let Ok(json) = serde_json::to_string(&times) {
                    remember(store, &key, &json);
                }
                times
            }
            Err(e) => {
                tracing::debug!(error = %e, "introdb unavailable");
                introdb::Times::default()
            }
        }
    }

    /// The parts to offer skipping in the file playing: its chapters, plus the community's times
    /// when the setting allows it (AniSkip's for an anime episode, IntroDB's for an IMDb id). An
    /// empty id names no title: the chapters alone, at once. The store's lock is taken only around
    /// cache reads and writes, never across a request.
    pub async fn segments(
        &self,
        store: &Mutex<Store>,
        kind: &str,
        video_id: &str,
        chapters: &[Chapter],
        duration: f64,
    ) -> Vec<Segment> {
        let own = from_chapters(chapters, duration);
        let enabled = store
            .lock()
            .ok()
            .and_then(|s| s.setting(keys::ANISKIP).ok().flatten())
            .is_none_or(|v| aniskip_enabled(Some(&v)));
        let ask = enabled && duration > 0.0;
        let anime = ask.then(|| anime_episode(kind, video_id)).flatten();
        let title = ask.then(|| introdb::title_of(kind, video_id)).flatten();
        let community = match (anime, title) {
            (Some(anime), _) => match self.mal_id(store, anime).await {
                Some(mal) => {
                    let episode = match anime {
                        Anime::Mal { episode, .. } | Anime::Kitsu { episode, .. } => episode,
                    };
                    pick_aniskip(&self.episode_times(store, mal, episode).await, duration)
                }
                None => Vec::new(),
            },
            (None, Some(title)) => {
                let film = matches!(title, introdb::Title::Film { .. });
                introdb::pick(&self.introdb_times(store, title).await, film, duration)
            }
            (None, None) => Vec::new(),
        };
        merge(own, community)
    }
}

#[derive(Deserialize)]
struct Mappings {
    #[serde(default, deserialize_with = "lenient_vec")]
    data: Vec<Mapping>,
}

#[derive(Deserialize)]
struct Mapping {
    attributes: MappingAttributes,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MappingAttributes {
    external_site: String,
    external_id: String,
}

/// The MyAnimeList id in Kitsu's mappings of an anime (JSON:API), if any.
pub fn parse_kitsu_mappings(body: &[u8]) -> serde_json::Result<Option<u64>> {
    let m: Mappings = serde_json::from_slice(body)?;
    Ok(m.data
        .into_iter()
        .filter(|d| d.attributes.external_site == "myanimelist/anime")
        .filter_map(|d| d.attributes.external_id.trim().parse().ok())
        .find(|&n: &u64| n > 0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use wiremock::matchers::{method, path, query_param};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn ch(title: &str, time: f64) -> Chapter {
        Chapter {
            title: Some(title.to_owned()),
            time,
        }
    }

    fn seg(kind: SkipKind, start: f64, end: f64) -> Segment {
        Segment {
            kind,
            start,
            end,
            sure: true,
        }
    }

    #[test]
    fn only_anime_ids_name_an_episode() {
        assert_eq!(
            anime_episode("series", "mal:21:1"),
            Some(Anime::Mal { id: 21, episode: 1 })
        );
        assert_eq!(
            anime_episode("anime", "kitsu:1376:12"),
            Some(Anime::Kitsu {
                id: 1376,
                episode: 12
            })
        );
        // A film is its episode 1; a series without an episode is no episode.
        assert_eq!(
            anime_episode("movie", "kitsu:5"),
            Some(Anime::Kitsu { id: 5, episode: 1 })
        );
        assert_eq!(anime_episode("series", "kitsu:5"), None);
        for id in [
            "tt0944947:1:2",
            "tt1375666",
            "tmdb:1399:1:1",
            "anilist:21:1",
            "mal:0:1",
            "mal:x:1",
            "mal:21:",
            "mal:21:1:2",
            "mal::1",
            "mal:21:-1",
            "kitsu:1376:1.5",
            "",
        ] {
            assert_eq!(anime_episode("series", id), None, "{id}");
        }
    }

    #[test]
    fn chapter_names_match_whole_titles_only() {
        for (title, kind) in [
            ("Opening", SkipKind::Intro),
            ("OP", SkipKind::Intro),
            ("OP2", SkipKind::Intro),
            ("Opening 1", SkipKind::Intro),
            ("  intro  ", SkipKind::Intro),
            ("Abertura", SkipKind::Intro),
            ("Vorspann", SkipKind::Intro),
            ("Générique de début", SkipKind::Intro),
            ("Recap", SkipKind::Recap),
            ("Previously on…", SkipKind::Recap),
            ("Resumo", SkipKind::Recap),
            ("Rückblick", SkipKind::Recap),
            ("Ending", SkipKind::Credits),
            ("ED", SkipKind::Credits),
            ("ED 2", SkipKind::Credits),
            ("End Credits", SkipKind::Credits),
            ("Créditos", SkipKind::Credits),
            ("Générique de fin", SkipKind::Credits),
            ("Abspann", SkipKind::Credits),
        ] {
            assert_eq!(chapter_kind(title), Some((kind, false)), "{title}");
        }
        assert_eq!(chapter_kind("Preview"), Some((SkipKind::Credits, true)));
        for title in [
            "Operation Overlord",
            "Opening Night",
            "The Ending",
            "Chapter 1",
            "Part A",
            "Episode",
            "Prologue",
            "Edward",
            "Intro to the case",
            "Credits Roll Over the City",
            "Générique",
            "01",
            "",
        ] {
            assert_eq!(chapter_kind(title), None, "{title}");
        }
    }

    #[test]
    fn chapters_give_their_spans_within_believable_lengths() {
        let d = 1440.0;
        let chapters = [
            ch("Prologue", 0.0),
            ch("Opening", 92.0),
            ch("Part A", 182.0),
            ch("Part B", 700.0),
            ch("Ending", 1320.0),
            ch("Preview", 1410.0),
        ];
        assert_eq!(
            from_chapters(&chapters, d),
            vec![
                seg(SkipKind::Intro, 92.0, 182.0),
                // The credits and the preview after them are one part, to the end.
                seg(SkipKind::Credits, 1320.0, 1440.0),
            ]
        );
        // Out of order, as some files list them.
        let mut shuffled = chapters.to_vec();
        shuffled.reverse();
        assert_eq!(from_chapters(&shuffled, d), from_chapters(&chapters, d));
        // One chapter alone, an unknown length, a tiny or a huge "intro" say nothing.
        assert!(from_chapters(&[ch("Opening", 0.0)], d).is_empty());
        assert!(from_chapters(&chapters, 0.0).is_empty());
        assert!(from_chapters(&[ch("Intro", 0.0), ch("Story", 3.0)], d).is_empty());
        assert!(from_chapters(&[ch("Intro", 0.0), ch("Story", 400.0)], d).is_empty());
        assert!(from_chapters(&[ch("Story", 0.0), ch("Credits", 100.0)], d).is_empty());
        // A preview early on is not the next episode's.
        assert!(from_chapters(&[ch("Preview", 0.0), ch("Story", 60.0)], d).is_empty());
        // Untitled chapters are skipped over.
        let untitled = [
            Chapter {
                title: None,
                time: 0.0,
            },
            ch("Recap", 10.0),
            ch("Story", 70.0),
        ];
        assert_eq!(
            from_chapters(&untitled, d),
            vec![seg(SkipKind::Recap, 10.0, 70.0)]
        );
    }

    /// In a file that names its opening, "Intro" is the scene before it: part of the episode.
    #[test]
    fn the_scene_before_the_opening_is_never_skipped() {
        let d = 1440.0;
        for opening in ["OP", "Opening", "Opening Credits", "Abertura"] {
            let chapters = [
                ch("Intro", 0.0),
                ch(opening, 95.0),
                ch("Part A", 185.0),
                ch("Ending", 1320.0),
            ];
            assert_eq!(
                from_chapters(&chapters, d),
                vec![
                    seg(SkipKind::Intro, 95.0, 185.0),
                    seg(SkipKind::Credits, 1320.0, 1440.0),
                ],
                "{opening}"
            );
        }
        // Also with something between the two.
        let apart = [
            ch("Introduction", 0.0),
            ch("Recap", 60.0),
            ch("OP", 120.0),
            ch("Part A", 210.0),
        ];
        assert_eq!(
            from_chapters(&apart, d),
            vec![
                seg(SkipKind::Recap, 60.0, 120.0),
                seg(SkipKind::Intro, 120.0, 210.0),
            ]
        );
        // With no other name for it, "Intro" is the opening.
        let alone = [ch("Story", 0.0), ch("Intro", 60.0), ch("Story", 150.0)];
        assert_eq!(
            from_chapters(&alone, d),
            vec![seg(SkipKind::Intro, 60.0, 150.0)]
        );
    }

    /// AniSkip's real answer for MyAnimeList 21, episode 1 (fetched 2026-12-20).
    fn one_piece_1() -> serde_json::Value {
        json!({"found":true,"results":[
            {"interval":{"startTime":28.783,"endTime":118.783},"skipType":"op","skipId":"bf98fb07-c8f8-4399-baa4-1579f03b7e90","episodeLength":1500.04},
            {"interval":{"startTime":1387.996,"endTime":1500},"skipType":"ed","skipId":"b60b5bf4-7fc9-40e9-b178-71d2a4f0e6c9","episodeLength":1500.146},
            {"interval":{"startTime":132.773,"endTime":201.296},"skipType":"recap","skipId":"x","episodeLength":1500.0},
            {"interval":{"startTime":0,"endTime":134},"skipType":"mixed-op","skipId":"y","episodeLength":1500.0},
            {"interval":{"startTime":1401,"endTime":1435},"skipType":"mixed-ed","skipId":"z","episodeLength":1500.0}
        ],"message":"Successfully found skip times","statusCode":200})
    }

    #[test]
    fn aniskip_answers_are_read_and_not_found_is_empty() {
        let times = parse_aniskip(one_piece_1().to_string().as_bytes()).unwrap();
        assert_eq!(times.len(), 5);
        assert_eq!(
            times[0],
            AniSkipTime {
                kind: "op".into(),
                start: 28.783,
                end: 118.783,
                length: 1500.04
            }
        );
        let none =
            br#"{"found":false,"results":[],"message":"No skip times found","statusCode":404}"#;
        assert!(parse_aniskip(none).unwrap().is_empty());
        assert!(parse_aniskip(b"<html>").is_err());
        // A time that can't be read costs itself, and one of unknown length is never picked.
        let odd = json!({"found":true,"results":[
            {"interval":{"startTime":"1","endTime":2.0},"skipType":"op","episodeLength":1400.0},
            {"interval":{"startTime":10.0,"endTime":100.0},"skipType":"op","episodeLength":null},
            {"interval":{"startTime":20.0,"endTime":110.0},"skipType":"ed","episodeLength":1400.0}
        ]});
        let times = parse_aniskip(odd.to_string().as_bytes()).unwrap();
        assert_eq!(times.len(), 2);
        assert_eq!(times[0].length, 0.0);
        let empty = br#"{"found":true,"results":null}"#;
        assert!(parse_aniskip(empty).unwrap().is_empty());
    }

    #[test]
    fn aniskip_times_fit_only_a_release_of_the_same_length() {
        let times = parse_aniskip(one_piece_1().to_string().as_bytes()).unwrap();
        // Plain op/ed win over the mixed ones; the recap comes along.
        assert_eq!(
            pick_aniskip(&times, 1500.0),
            vec![
                seg(SkipKind::Recap, 132.773, 201.296),
                seg(SkipKind::Intro, 28.783, 118.783),
                seg(SkipKind::Credits, 1387.996, 1500.0),
            ]
        );
        // Within the tolerance, yes; past it, the file is another cut and nothing fits.
        assert_eq!(pick_aniskip(&times, 1500.0 + LENGTH_TOLERANCE).len(), 3);
        assert!(pick_aniskip(&times, 1500.0 + LENGTH_TOLERANCE + 0.5).is_empty());
        assert!(pick_aniskip(&times, 0.0).is_empty());
        // Only mixed times: used, since nothing better exists.
        let mixed: Vec<AniSkipTime> = times
            .iter()
            .filter(|t| t.kind.starts_with("mixed"))
            .cloned()
            .collect();
        assert_eq!(
            pick_aniskip(&mixed, 1500.0),
            vec![
                seg(SkipKind::Intro, 0.0, 134.0),
                seg(SkipKind::Credits, 1401.0, 1435.0)
            ]
        );
        // The closest length wins; an unknown length never counts.
        let two = vec![
            AniSkipTime {
                kind: "op".into(),
                start: 10.0,
                end: 100.0,
                length: 1508.0,
            },
            AniSkipTime {
                kind: "op".into(),
                start: 12.0,
                end: 102.0,
                length: 1501.0,
            },
            AniSkipTime {
                kind: "ed".into(),
                start: 1300.0,
                end: 1400.0,
                length: 0.0,
            },
        ];
        assert_eq!(
            pick_aniskip(&two, 1500.0),
            vec![seg(SkipKind::Intro, 12.0, 102.0)]
        );
    }

    #[test]
    fn chapters_win_and_aniskip_fills_the_rest_without_overlaps() {
        let own = vec![seg(SkipKind::Intro, 90.0, 180.0)];
        let community = vec![
            seg(SkipKind::Recap, 0.0, 60.0),
            seg(SkipKind::Intro, 30.0, 120.0),
            seg(SkipKind::Credits, 1300.0, 1400.0),
        ];
        assert_eq!(
            merge(own, community),
            vec![
                seg(SkipKind::Recap, 0.0, 60.0),
                seg(SkipKind::Intro, 90.0, 180.0),
                seg(SkipKind::Credits, 1300.0, 1400.0),
            ]
        );
        // A community recap overlapping the file's intro is left out.
        assert_eq!(
            merge(
                vec![seg(SkipKind::Intro, 0.0, 90.0)],
                vec![seg(SkipKind::Recap, 60.0, 120.0)]
            ),
            vec![seg(SkipKind::Intro, 0.0, 90.0)]
        );
    }

    #[test]
    fn a_scene_after_the_credits_takes_its_place_among_them() {
        use SkipKind::{Credits, Intro, Scene};
        let credits = |start, end| seg(Credits, start, end);
        let scene = |start, end| seg(Scene, start, end);
        for (own, scene, expected) in [
            // Inside the credits (a file's last chapter runs to the end): they split.
            (
                credits(7000.0, 7600.0),
                scene(7500.0, 7560.0),
                vec![
                    credits(7000.0, 7500.0),
                    scene(7500.0, 7560.0),
                    credits(7560.0, 7600.0),
                ],
            ),
            // Too little left after it to be worth a part.
            (
                credits(7000.0, 7600.0),
                scene(7500.0, 7597.0),
                vec![credits(7000.0, 7500.0), scene(7500.0, 7597.0)],
            ),
            // Over their last or first seconds: skipping them never lands inside the scene.
            (
                credits(7000.0, 7502.0),
                scene(7500.0, 7560.0),
                vec![credits(7000.0, 7500.0), scene(7500.0, 7560.0)],
            ),
            (
                credits(7000.0, 7600.0),
                scene(6950.0, 7010.0),
                vec![scene(6950.0, 7010.0), credits(7010.0, 7600.0)],
            ),
            // Before or after them: as they are.
            (
                credits(8155.0, 8574.0),
                scene(8107.0, 8155.0),
                vec![scene(8107.0, 8155.0), credits(8155.0, 8574.0)],
            ),
            (
                credits(7038.0, 7540.0),
                scene(7540.0, 7580.0),
                vec![credits(7038.0, 7540.0), scene(7540.0, 7580.0)],
            ),
            // The whole of the credits, or an intro: no scene.
            (
                credits(7000.0, 7600.0),
                scene(7003.0, 7598.0),
                vec![credits(7000.0, 7600.0)],
            ),
            (
                seg(Intro, 60.0, 120.0),
                scene(100.0, 200.0),
                vec![seg(Intro, 60.0, 120.0)],
            ),
        ] {
            assert_eq!(merge(vec![own.clone()], vec![scene.clone()]), expected);
            // The same when the community gave both.
            assert_eq!(merge(Vec::new(), vec![own, scene]), expected);
        }
        // Without credits it is still there to be seen on the timeline.
        assert_eq!(
            merge(Vec::new(), vec![scene(7540.0, 7580.0)]),
            vec![scene(7540.0, 7580.0)]
        );
    }

    #[test]
    fn kitsu_mappings_give_the_myanimelist_id() {
        let body = json!({"data":[
            {"id":"66893","type":"mappings","attributes":{"externalSite":"hulu","externalId":"50019061"}},
            {"id":"64108","type":"mappings","attributes":{"externalSite":"myanimelist/anime","externalId":"1"}}
        ],"meta":{"count":2}});
        assert_eq!(
            parse_kitsu_mappings(body.to_string().as_bytes()).unwrap(),
            Some(1)
        );
        let none = json!({"data":[{"attributes":{"externalSite":"anidb","externalId":"23"}}]});
        assert_eq!(
            parse_kitsu_mappings(none.to_string().as_bytes()).unwrap(),
            None
        );
        assert_eq!(parse_kitsu_mappings(br#"{"data":[]}"#).unwrap(), None);
        // One mapping without its id doesn't hide the good one after it.
        let odd = json!({"data":[
            {"attributes":{"externalSite":"myanimelist/anime","externalId":null}},
            {"attributes":{"externalSite":"myanimelist/anime","externalId":""}},
            {"attributes":{"externalSite":"myanimelist/anime","externalId":"21"}}
        ]});
        assert_eq!(
            parse_kitsu_mappings(odd.to_string().as_bytes()).unwrap(),
            Some(21)
        );
    }

    #[test]
    fn the_setting_is_on_unless_turned_off() {
        assert!(aniskip_enabled(None));
        assert!(aniskip_enabled(Some("1")));
        assert!(!aniskip_enabled(Some("0")));
    }

    fn store() -> Mutex<Store> {
        Mutex::new(Store::open_in_memory().unwrap())
    }

    async fn servers() -> (MockServer, SkipTimes) {
        let server = MockServer::start().await;
        let uri = server.uri();
        let skip = SkipTimes::new(AddonClient::default())
            .with_bases(&uri, &format!("{uri}/kitsu"))
            .with_introdb(&format!("{uri}/introdb/"));
        (server, skip)
    }

    #[tokio::test]
    async fn a_kitsu_episode_goes_through_the_mapping_once_and_is_cached() {
        let (server, skip) = servers().await;
        Mock::given(method("GET"))
            .and(path("/kitsu/anime/7442/mappings"))
            .and(query_param("filter[externalSite]", "myanimelist/anime"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"data":[
                {"attributes":{"externalSite":"myanimelist/anime","externalId":"21"}}
            ]})))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/v2/skip-times/21/1"))
            .and(query_param("episodeLength", "0"))
            .respond_with(ResponseTemplate::new(200).set_body_json(one_piece_1()))
            .expect(1)
            .mount(&server)
            .await;
        let store = store();
        for _ in 0..2 {
            let got = skip
                .segments(&store, "series", "kitsu:7442:1", &[], 1500.0)
                .await;
            assert_eq!(got.len(), 3);
            assert_eq!(got[0], seg(SkipKind::Intro, 28.783, 118.783));
        }
    }

    #[tokio::test]
    async fn no_network_for_other_ids_or_with_the_setting_off() {
        let (server, skip) = servers().await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(200).set_body_json(one_piece_1()))
            .expect(0)
            .mount(&server)
            .await;
        let store = store();
        let chapters = [ch("Opening", 0.0), ch("Story", 90.0)];
        // The file's chapters still count, alone too (no id).
        for id in ["tmdb:1399:1:1", ""] {
            assert_eq!(
                skip.segments(&store, "series", id, &chapters, 1500.0).await,
                vec![seg(SkipKind::Intro, 0.0, 90.0)]
            );
        }
        store
            .lock()
            .unwrap()
            .set_setting(keys::ANISKIP, "0")
            .unwrap();
        for (kind, id) in [
            ("series", "mal:21:1"),
            ("series", "tt0944947:1:1"),
            ("movie", "tt0371746"),
        ] {
            assert!(
                skip.segments(&store, kind, id, &[], 1500.0)
                    .await
                    .is_empty()
            );
        }
    }

    /// IntroDB's stand-in: `query` answers `body`, and is asked exactly `times` times.
    async fn introdb_answers(
        server: &MockServer,
        query: &[(&str, &str)],
        answer: ResponseTemplate,
        times: u64,
    ) {
        let mut mock = Mock::given(method("GET")).and(path("/introdb/segments"));
        for (k, v) in query {
            mock = mock.and(query_param(*k, *v));
        }
        mock.respond_with(answer).expect(times).mount(server).await;
    }

    fn json_body(body: &str) -> ResponseTemplate {
        ResponseTemplate::new(200).set_body_raw(body.to_owned(), "application/json")
    }

    #[tokio::test]
    async fn introdb_is_asked_once_for_a_film_and_for_an_episode() {
        use introdb::tests::{BREAKING_BAD_1X2, IRON_MAN};
        let (server, skip) = servers().await;
        introdb_answers(
            &server,
            &[("imdb_id", "tt0371746"), ("is_movie", "true")],
            json_body(IRON_MAN),
            1,
        )
        .await;
        introdb_answers(
            &server,
            &[("imdb_id", "tt0903747"), ("season", "1"), ("episode", "2")],
            json_body(BREAKING_BAD_1X2),
            1,
        )
        .await;
        let store = store();
        // The file's own chapter has the credits running over the scene, to the end.
        let chapters = [ch("Story", 0.0), ch("End Credits", 7040.0)];
        for _ in 0..2 {
            let film = skip
                .segments(&store, "movie", "tt0371746", &chapters, 7585.0)
                .await;
            assert_eq!(
                film,
                vec![
                    seg(SkipKind::Credits, 7040.0, 7540.0),
                    Segment {
                        sure: false,
                        ..seg(SkipKind::Scene, 7540.0, 7580.0)
                    },
                    seg(SkipKind::Credits, 7580.0, 7585.0),
                ]
            );
            let episode = skip
                .segments(&store, "series", "tt0903747:1:2", &[], 2906.0)
                .await;
            assert_eq!(episode[0], seg(SkipKind::Intro, 314.5, 331.0));
            assert_eq!(episode.len(), 2);
        }
        assert_eq!(server.received_requests().await.unwrap().len(), 2);
    }

    #[tokio::test]
    async fn introdb_without_times_is_asked_again_a_day_later_and_a_failure_right_away() {
        let (server, skip) = servers().await;
        let q = [("imdb_id", "tt0000001")];
        introdb_answers(&server, &q, json_body(introdb::tests::NOBODY_TIMED), 2).await;
        let q = [("imdb_id", "tt0000002")];
        introdb_answers(&server, &q, ResponseTemplate::new(500), 2).await;
        let q = [("imdb_id", "tt0000003")];
        introdb_answers(&server, &q, json_body("<html>"), 2).await;
        let store = store();
        for _ in 0..2 {
            for id in ["tt1:1:1", "tt2:1:1", "tt3:1:1"] {
                assert!(
                    skip.segments(&store, "series", id, &[], 2700.0)
                        .await
                        .is_empty()
                );
            }
        }
        // Nobody had timed it: believed for a day.
        let key = "introdb|tt0000001|1|1";
        let age = |secs: i64| {
            let s = store.lock().unwrap();
            let sql = "UPDATE cache SET fetched_at = fetched_at - ?1 WHERE key = ?2";
            s.conn.execute(sql, rusqlite::params![secs, key]).unwrap();
        };
        age(NO_TIMES_MAX_AGE - 60);
        skip.segments(&store, "series", "tt1:1:1", &[], 2700.0)
            .await;
        age(120);
        skip.segments(&store, "series", "tt1:1:1", &[], 2700.0)
            .await;
    }

    #[tokio::test]
    async fn a_browser_never_asks_introdb() {
        let (server, skip) = servers().await;
        introdb_answers(&server, &[], json_body(introdb::tests::IRON_MAN), 0).await;
        let skip = skip.without_introdb();
        assert!(
            skip.segments(&store(), "movie", "tt0371746", &[], 7585.0)
                .await
                .is_empty()
        );
    }

    #[tokio::test]
    async fn failures_mean_no_button_and_are_not_cached() {
        let (server, skip) = servers().await;
        Mock::given(method("GET"))
            .and(path("/v2/skip-times/21/2"))
            .respond_with(ResponseTemplate::new(500))
            .expect(2)
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/v2/skip-times/21/3"))
            .respond_with(ResponseTemplate::new(200).set_delay(Duration::from_secs(8)))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/v2/skip-times/21/4"))
            .respond_with(ResponseTemplate::new(404).set_body_json(
                json!({"found":false,"results":[],"message":"No skip times found","statusCode":404}),
            ))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/kitsu/anime/9/mappings"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"data":[]})))
            .expect(1)
            .mount(&server)
            .await;
        let store = store();
        for _ in 0..2 {
            assert!(
                skip.segments(&store, "series", "mal:21:2", &[], 1500.0)
                    .await
                    .is_empty()
            );
            // Not found is remembered (a day); a Kitsu anime without a MyAnimeList id too.
            assert!(
                skip.segments(&store, "series", "mal:21:4", &[], 1500.0)
                    .await
                    .is_empty()
            );
            assert!(
                skip.segments(&store, "series", "kitsu:9:1", &[], 1500.0)
                    .await
                    .is_empty()
            );
        }
        // A slow answer is given up on within the request limit.
        let started = std::time::Instant::now();
        assert!(
            skip.segments(&store, "series", "mal:21:3", &[], 1500.0)
                .await
                .is_empty()
        );
        assert!(started.elapsed() < Duration::from_secs(7));
    }
}
