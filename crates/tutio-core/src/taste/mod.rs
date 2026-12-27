//! A profile's taste, worked out on the device from what the profile did (R-DESC-5). Pure: it
//! reads what the store kept (`store/taste.rs`) and what is known about each title, and turns
//! them into weights; `suggest` ranks titles and builds the page with them. No network, no
//! database and no clock in here: `crate::for_you` brings those in.
//!
//! What each thing a profile did says ([`weigh`]):
//!
//! | What happened | What it says |
//! |---|---|
//! | A film finished, a series watched for many episodes | Liked. More episodes count more, up to a ceiling: 200 episodes of one series are still one title |
//! | Watched again | Liked more |
//! | A film left before 15 %, a series left on its first episode, and not touched for weeks | Not for them |
//! | Started a few days ago | Nothing yet |
//! | In the library or a list, never started | A little: they meant to |
//! | Picked by hand ("titles you like") | Liked, as much as a finished one |
//! | "Not interested" | The strongest no |
//!
//! Recent things count more, old ones never vanish ([`fade`]). Many titles dated within the
//! same minutes were imported or marked in bulk: that date says nothing about when they were
//! watched, so it isn't believed, and all of them together never outweigh what was watched
//! since ([`UNDATED_MASS`]).

pub mod genres;
pub mod suggest;
pub mod tonight;

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};

use crate::autopick::episode_in_pack;
use crate::types::Meta;

/// Names of the cast read per title: the first ones are the leads.
const CAST: usize = 6;
/// Below this share of a film (or of a series' only episode) it was tried and dropped.
const LEFT_EARLY: f64 = 0.15;
/// Watched past this share counts as finished (`store::FINISHED_AT`, which this pure module
/// can't read; a test keeps them equal).
const FINISHED: f64 = 0.92;
/// Days without touching it before something left early says "not for me".
const DROPPED_AFTER: i64 = 21;
/// Days without touching it before one episode, or part of a film, says "didn't go on".
const IDLE_AFTER: i64 = 30;
/// This many titles dated within [`BULK_SECS`] of each other were not watched then: an import,
/// or marks made one after another.
const BULK_TITLES: usize = 6;
const BULK_SECS: i64 = 300;
/// How much all the titles without a believable date may count together, in finished titles,
/// when nothing else is known. What is watched since takes their place, down to half of it.
const UNDATED_MASS: f64 = 10.0;
/// What a title counts with no believable date, next to 1 for one watched today.
const UNDATED: f64 = 0.45;
/// Days in which the part of a weight that fades halves.
const HALF_LIFE: f64 = 180.0;
/// From this weight on, a title is one the profile likes.
pub const LIKED: f64 = 0.25;

const DAY: i64 = 24 * 3600;

/// What is known about a title that can say something about taste. Empty fields: not known.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Facts {
    /// Named as in [`genres`].
    pub genres: Vec<String>,
    pub cast: Vec<String>,
    pub director: Vec<String>,
    pub year: Option<u16>,
    /// The language of where it was made ("ko" for South Korea), as far as the add-on or TMDB
    /// says.
    pub origin: Option<String>,
    /// Episodes a series has (specials apart); 0 for a film or when not known.
    pub episodes: u32,
    /// How long it runs, as its page says: a film, or each episode of a series.
    pub minutes: Option<u32>,
}

impl Facts {
    /// Read from a title page or a catalog's item.
    pub fn of(meta: &Meta) -> Self {
        let first = |names: &[String], max: usize| names.iter().take(max).cloned().collect();
        Self {
            genres: genres::read_all(&meta.preview.genres),
            cast: first(&meta.cast, CAST),
            director: first(&meta.director, 2),
            year: year_of(meta.preview.release_info.as_deref()),
            origin: meta.country.as_deref().and_then(origin_of_country),
            episodes: meta
                .videos
                .iter()
                .filter(|v| v.season.unwrap_or(1) > 0)
                .count() as u32,
            minutes: meta.runtime.as_deref().and_then(minutes_of),
        }
    }

    /// Nothing here says anything about taste.
    pub fn is_empty(&self) -> bool {
        self.genres.is_empty() && self.cast.is_empty() && self.director.is_empty()
    }

    /// Fills in what this one doesn't know from `other`, the same title told by someone else.
    pub fn fill(&mut self, other: &Facts) {
        if self.genres.is_empty() {
            self.genres.clone_from(&other.genres);
        }
        if self.cast.is_empty() {
            self.cast.clone_from(&other.cast);
        }
        if self.director.is_empty() {
            self.director.clone_from(&other.director);
        }
        self.year = self.year.or(other.year);
        if self.origin.is_none() {
            self.origin.clone_from(&other.origin);
        }
        self.episodes = self.episodes.max(other.episodes);
        self.minutes = self.minutes.or(other.minutes);
    }

    pub fn decade(&self) -> Option<u16> {
        self.year.map(|y| y / 10 * 10)
    }
}

/// The first year of an add-on's `releaseInfo` ("2017", "2017–2020").
pub fn year_of(release_info: Option<&str>) -> Option<u16> {
    let year: u16 = release_info?.trim().get(..4)?.parse().ok()?;
    (1880..=2200).contains(&year).then_some(year)
}

/// Minutes from an add-on's `runtime`: "45 min", "1h 30min", "2h", "90". The same cases as the
/// interface's `runtimeMinutes` (`playback.svelte.ts`).
pub fn minutes_of(runtime: &str) -> Option<u32> {
    let text = runtime.trim().to_ascii_lowercase();
    // The number right before a letter, spaces or not between them.
    let before = |unit: char| -> Option<u32> {
        text.match_indices(unit).find_map(|(at, _)| {
            let head = text[..at].trim_end();
            let digits = head.bytes().rev().take_while(u8::is_ascii_digit).count();
            head[head.len() - digits..].parse().ok()
        })
    };
    let minutes = match (before('h'), before('m')) {
        (None, None) => text.parse().ok()?,
        (hours, minutes) => hours
            .unwrap_or(0)
            .checked_mul(60)?
            .checked_add(minutes.unwrap_or(0))?,
    };
    (minutes > 0).then_some(minutes)
}

/// Where a title comes from, as a language, from an add-on's list of countries (the first one
/// made it): countries that share a language are one taste ("Korean series", "in Spanish").
fn origin_of_country(countries: &str) -> Option<String> {
    let first = countries.split([',', '/', '|']).next()?.trim();
    let language = match first.to_ascii_lowercase().as_str() {
        "united states"
        | "usa"
        | "us"
        | "united states of america"
        | "united kingdom"
        | "uk"
        | "gb"
        | "canada"
        | "ca"
        | "australia"
        | "au"
        | "ireland"
        | "ie"
        | "new zealand"
        | "nz" => "en",
        "south korea" | "korea" | "kr" | "republic of korea" => "ko",
        "japan" | "jp" => "ja",
        "brazil" | "br" | "portugal" | "pt" => "pt",
        "spain" | "es" | "mexico" | "mx" | "argentina" | "ar" | "colombia" | "co" | "chile"
        | "cl" | "peru" | "pe" | "uruguay" | "uy" => "es",
        "france" | "fr" | "belgium" | "be" => "fr",
        "germany" | "de" | "austria" | "at" | "west germany" => "de",
        "italy" | "it" => "it",
        "china" | "cn" | "hong kong" | "hk" | "taiwan" | "tw" => "zh",
        "india" | "in" => "hi",
        "turkey" | "tr" | "türkiye" => "tr",
        "sweden" | "se" => "sv",
        "norway" | "no" => "no",
        "denmark" | "dk" => "da",
        "poland" | "pl" => "pl",
        "russia" | "ru" | "soviet union" => "ru",
        "israel" | "il" => "he",
        "thailand" | "th" => "th",
        "netherlands" | "nl" => "nl",
        _ => return None,
    };
    Some(language.to_owned())
}

/// What a profile said about a title on the Discover page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Opinion {
    /// Picked among "titles you like".
    Like,
    /// "Not interested".
    NotInterested,
}

/// A position kept for one video of a title.
#[derive(Debug, Clone, PartialEq)]
pub struct Reached {
    pub video: String,
    /// Share of the video, 0 to 1; `None` when its length isn't known.
    pub share: Option<f64>,
    pub at: i64,
}

/// Everything a profile did with one title, as the store kept it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TitleHistory {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub poster: Option<String>,
    /// When it went into the library or a list.
    pub saved_at: Option<i64>,
    /// Its seen marks: what (the title itself or an episode) and when.
    pub seen: Vec<(String, i64)>,
    pub reached: Vec<Reached>,
    pub opinion: Option<(Opinion, i64)>,
}

/// How a title is known to the profile (what a reason may say of it: [`suggest::Did`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum How {
    /// Played here to the end: a film, or every episode of a series.
    Finished,
    /// Marked as seen, by hand, by an import or on another device.
    Watched,
    /// Some episodes of a series, not all of them.
    Episodes,
    /// Begun and still open.
    Started,
    /// In the library or a list, never started.
    Saved,
    /// Picked by hand.
    Liked,
    /// Tried and left.
    Left,
    /// "Not interested".
    Refused,
}

impl How {
    /// The profile really watched it: what "the ones you watch" may count.
    pub fn watched(self) -> bool {
        matches!(self, Self::Finished | Self::Watched | Self::Episodes)
    }
}

/// One title and what it says about the profile.
#[derive(Debug, Clone, PartialEq)]
pub struct Evidence {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub poster: Option<String>,
    pub how: How,
    /// Episodes watched, for a series.
    pub episodes: u32,
    /// Above 0 liked, below 0 not; about 1 for something finished lately.
    pub weight: f64,
    /// What it counts in the sums: the weight, or less when a crowd without dates shares it.
    pub mass: f64,
    /// When, if the date is believable.
    pub at: Option<i64>,
    pub facts: Facts,
}

impl Evidence {
    pub fn liked(&self) -> bool {
        self.weight >= LIKED
    }
}

/// How much something from `at` still counts, between `floor` and 1.
fn fade(at: Option<i64>, now: i64, floor: f64) -> f64 {
    match at {
        Some(at) => {
            let days = (now - at).max(0) as f64 / DAY as f64;
            floor + (1.0 - floor) * 0.5f64.powf(days / HALF_LIFE)
        }
        None => UNDATED,
    }
}

/// The dates of one kind of thing (seen marks, positions, library), one per title, to tell the
/// ones that came in a crowd.
struct Dates(Vec<i64>);

impl Dates {
    fn new(dates: impl Iterator<Item = i64>) -> Self {
        let mut all: Vec<i64> = dates.collect();
        all.sort_unstable();
        Self(all)
    }

    /// The date, unless a crowd shares it.
    fn believable(&self, at: i64) -> Option<i64> {
        let from = self.0.partition_point(|d| *d < at - BULK_SECS);
        let to = self.0.partition_point(|d| *d <= at + BULK_SECS);
        (to - from < BULK_TITLES).then_some(at)
    }
}

fn is_series(kind: &str) -> bool {
    kind != "movie"
}

/// What each title in `history` says about the profile, strongest first. `facts` gives what is
/// known about a title; titles that say nothing yet are left out.
pub fn weigh<'a>(
    history: &[TitleHistory],
    facts: impl Fn(&str) -> Option<&'a Facts>,
    now: i64,
) -> Vec<Evidence> {
    let last_seen = |h: &TitleHistory| h.seen.iter().map(|(_, at)| *at).max();
    let last_reached = |h: &TitleHistory| h.reached.iter().map(|r| r.at).max();
    let seen_dates = Dates::new(history.iter().filter_map(last_seen));
    let reached_dates = Dates::new(history.iter().filter_map(last_reached));
    let saved_dates = Dates::new(history.iter().filter_map(|h| h.saved_at));

    let mut all: Vec<Evidence> = history
        .iter()
        .filter_map(|h| {
            let facts = facts(&h.id).cloned().unwrap_or_default();
            // The latest thing done with it that has a believable date.
            let seen_at = last_seen(h).and_then(|at| seen_dates.believable(at));
            let reached_at = last_reached(h).and_then(|at| reached_dates.believable(at));
            let at = seen_at.max(reached_at);
            let (how, base, episodes) = watching(h, facts.episodes, at, now);
            let saved = h.saved_at.map(|s| saved_dates.believable(s));
            let (how, weight, at) = match (h.opinion, how) {
                // What they said by hand decides, whatever they did.
                (Some((Opinion::NotInterested, on)), _) => {
                    (How::Refused, -fade(Some(on), now, 0.6), Some(on))
                }
                (Some((Opinion::Like, on)), how) => {
                    let watched = how.filter(|h| h.watched());
                    let weight = fade(Some(on), now, 0.6).max(base * fade(at, now, 0.35));
                    (watched.unwrap_or(How::Liked), weight, at.max(Some(on)))
                }
                (None, Some(how)) if base < 0.0 => {
                    // Kept in the library all the same: a softer no. Old ones fade further.
                    let base = if saved.is_some() { base * 0.5 } else { base };
                    (how, base * fade(at, now, 0.2), at)
                }
                (None, Some(how)) => {
                    let base = base + if saved.is_some() { 0.15 } else { 0.0 };
                    (how, base * fade(at, now, 0.35), at)
                }
                (None, None) => {
                    let on = saved?;
                    (How::Saved, 0.4 * fade(on, now, 0.35), on)
                }
            };
            (weight != 0.0).then(|| Evidence {
                id: h.id.clone(),
                kind: h.kind.clone(),
                name: h.name.clone(),
                poster: h.poster.clone(),
                how,
                episodes,
                weight,
                mass: weight,
                at,
                facts,
            })
        })
        .collect();

    // A long history imported yesterday must not drown what was watched since.
    let sum = |dated: bool| -> f64 {
        all.iter()
            .filter(|e| e.weight > 0.0 && e.at.is_some() == dated)
            .map(|e| e.weight)
            .sum()
    };
    let (dated, undated) = (sum(true), sum(false));
    let allowed = (UNDATED_MASS - dated).max(dated / 2.0);
    if undated > allowed {
        for e in all.iter_mut().filter(|e| e.at.is_none()) {
            e.mass *= allowed / undated;
        }
    }
    all.sort_by(|a, b| {
        b.weight
            .abs()
            .total_cmp(&a.weight.abs())
            .then_with(|| b.at.cmp(&a.at))
            .then_with(|| a.id.cmp(&b.id))
    });
    all
}

/// What the profile's watching of a title says: how it is known, the weight before time, and
/// the episodes watched. `None`: nothing watched (or only queued, at position 0).
fn watching(h: &TitleHistory, total: u32, at: Option<i64>, now: i64) -> (Option<How>, f64, u32) {
    // Undated: nobody can say it was left alone for long.
    let idle = at.map(|at| (now - at) / DAY);
    let done = |r: &Reached| r.share.is_some_and(|s| s >= FINISHED);
    // Past the first seconds, and the next episode the player queues at 0 isn't watched yet.
    let begun = |r: &&Reached| r.share.is_some_and(|s| s > 0.005);
    // Playing again something already marked as seen, a day or more after the mark.
    let again = h.reached.iter().filter(begun).any(|r| {
        !done(r)
            && h.seen
                .iter()
                .any(|(item, seen_at)| *item == r.video && r.at > seen_at + DAY)
    });
    let newest = h.reached.iter().filter(begun).max_by_key(|r| r.at);

    if !is_series(&h.kind) {
        let played_out = h.reached.iter().any(done);
        if played_out || !h.seen.is_empty() {
            let base = if again { 1.4 } else { 1.0 };
            let how = if played_out {
                How::Finished
            } else {
                How::Watched
            };
            return (Some(how), base, 0);
        }
        return match newest.and_then(|r| r.share) {
            Some(share) => (
                Some(if unfinished(share, idle) < 0.0 {
                    How::Left
                } else {
                    How::Started
                }),
                unfinished(share, idle),
                0,
            ),
            None => (None, 0.0, 0),
        };
    }

    let whole = h.seen.iter().any(|(item, _)| *item == h.id);
    let mut watched: Vec<&str> = h
        .seen
        .iter()
        .map(|(item, _)| item.as_str())
        .filter(|item| *item != h.id)
        .chain(
            h.reached
                .iter()
                .filter(|r| done(r))
                .map(|r| r.video.as_str()),
        )
        .collect();
    watched.sort_unstable();
    watched.dedup();
    let mut n = watched.len() as u32;
    if whole {
        // Marked as a whole: all of it, however long it is.
        n = n.max(total).max(8);
    }
    // Being at a later episode means that the ones before it were watched, even where their marks
    // didn't come (an import brings only the place): not something tried once and left.
    let further = |video: &str| {
        episode_in_pack(video).is_some_and(|(season, episode)| {
            season != Some(0) && (season.is_some_and(|s| s > 1) || episode > 1)
        })
    };
    let got_far = (h.reached.iter().filter(begun).map(|r| r.video.as_str()))
        .chain(watched.iter().copied())
        .any(further);
    if n == 0 {
        return match newest.and_then(|r| r.share) {
            Some(share) => {
                let base = unfinished(share, idle).min(0.3);
                let base = if got_far { base.max(0.0) } else { base };
                let how = if base < 0.0 { How::Left } else { How::Started };
                (Some(how), base, 0)
            }
            None => (None, 0.0, 0),
        };
    }
    let complete = whole || (total > 0 && n >= total);
    if complete {
        let base = (1.2 * (1.0 - (-f64::from(n) / 4.0).exp())).max(1.0);
        let base = if again { base * 1.2 } else { base };
        // "Finished" is for what was played here; marks alone say "watched".
        let how = if !whole && h.reached.iter().any(done) {
            How::Finished
        } else {
            How::Watched
        };
        return (Some(how), base, n);
    }
    // One episode of many and never again: they tried it and it wasn't for them.
    if n == 1 && !got_far && idle.is_some_and(|days| days >= IDLE_AFTER) {
        return (Some(How::Left), -0.4, n);
    }
    let base = 1.2 * (1.0 - (-f64::from(n) / 4.0).exp());
    (
        Some(How::Episodes),
        if again { base * 1.2 } else { base },
        n,
    )
}

/// The weight of something begun and not finished, not touched for `idle` days.
fn unfinished(share: f64, idle: Option<i64>) -> f64 {
    let Some(idle) = idle else {
        return if share < 0.5 { 0.0 } else { 0.3 };
    };
    if share < LEFT_EARLY {
        // A few minutes in: weeks later that is a no; before, nothing.
        if idle >= DROPPED_AFTER { -0.6 } else { 0.0 }
    } else if share < 0.5 {
        if idle >= IDLE_AFTER { -0.25 } else { 0.3 }
    } else if idle >= IDLE_AFTER {
        0.15
    } else {
        0.6
    }
}

/// Someone the profile keeps coming back to (or away from).
#[derive(Debug, Clone, PartialEq)]
pub struct Person {
    pub name: String,
    /// They direct the titles this counts, rather than act in them.
    pub directs: bool,
    /// The sum of what those titles count.
    pub liked: f64,
    pub refused: f64,
    /// The liked titles, as places in the evidence, strongest first.
    pub titles: Vec<usize>,
}

impl Person {
    /// How much a title with them gains. One title is a hint, two are a taste.
    fn pull(&self) -> f64 {
        let pull = 1.0 - (-0.7 * self.liked).exp();
        let pull = if self.titles.len() >= 2 {
            pull
        } else {
            0.3 * pull
        };
        pull - 0.4 * (1.0 - (-self.refused).exp())
    }
}

/// A profile's taste: for each thing a title can be, how much more (above 0) or less (below 0)
/// the profile goes for it than people in general.
#[derive(Debug, Clone, Default)]
pub struct Taste {
    genres: BTreeMap<String, f64>,
    decades: BTreeMap<u16, f64>,
    origins: BTreeMap<String, f64>,
    kinds: BTreeMap<String, f64>,
    /// By folded name (`tmdb::same_name_key`).
    people: HashMap<String, Person>,
    /// Titles it likes with something known about them.
    pub known: usize,
}

/// One dimension's sums: what was liked and what wasn't, per value.
#[derive(Default)]
struct Tally {
    values: BTreeMap<String, (f64, f64)>,
    liked: f64,
    refused: f64,
}

impl Tally {
    fn add<'a>(&mut self, values: impl Iterator<Item = &'a str>, mass: f64) {
        for v in values {
            let e = self.values.entry(v.to_owned()).or_default();
            if mass > 0.0 {
                e.0 += mass;
            } else {
                e.1 -= mass;
            }
        }
        if mass > 0.0 {
            self.liked += mass;
        } else {
            self.refused -= mass;
        }
    }

    /// Per value: how much more often than `common` says it shows up in what was liked (a log,
    /// so twice as often and half as often are the same distance from 0), less how much more
    /// often than the rest it was refused. `doubt`: titles' worth of "like everyone" mixed in,
    /// so two films don't make a taste.
    fn read(&self, doubt: f64, common: impl Fn(&str) -> f64) -> BTreeMap<String, f64> {
        let overall = (self.refused + 0.3) / (self.liked + self.refused + 3.0);
        self.values
            .iter()
            .map(|(value, (liked, refused))| {
                let usual = common(value);
                let share = (liked + doubt * usual) / (self.liked + doubt);
                let mut pull = (share / usual).ln().clamp(-1.2, 1.6);
                if pull < 0.0 {
                    // Rare here is mostly "not met yet", not "disliked".
                    pull *= 0.5;
                }
                let refusals = (refused + 2.0 * overall) / (liked + refused + 2.0);
                (value.clone(), pull - 2.2 * (refusals - overall).max(0.0))
            })
            .collect()
    }
}

fn common_decade(decade: &str) -> f64 {
    match decade {
        "2020" => 0.45,
        "2010" => 0.27,
        "2000" => 0.12,
        "1990" => 0.07,
        "1980" => 0.04,
        _ => 0.03,
    }
}

fn common_origin(origin: &str) -> f64 {
    match origin {
        "en" => 0.78,
        "ja" => 0.05,
        "fr" => 0.035,
        "ko" | "es" => 0.03,
        _ => 0.012,
    }
}

impl Taste {
    pub fn read(evidence: &[Evidence]) -> Self {
        let (mut genres, mut decades, mut origins, mut kinds) = (
            Tally::default(),
            Tally::default(),
            Tally::default(),
            Tally::default(),
        );
        let mut people: HashMap<String, Person> = HashMap::new();
        for (i, e) in evidence.iter().enumerate() {
            let f = &e.facts;
            if !f.genres.is_empty() {
                genres.add(f.genres.iter().map(String::as_str), e.mass);
            }
            if let Some(d) = f.decade() {
                decades.add(std::iter::once(d.to_string().as_str()), e.mass);
            }
            if let Some(o) = &f.origin {
                origins.add(std::iter::once(o.as_str()), e.mass);
            }
            kinds.add(std::iter::once(kind_of(&e.kind)), e.mass);
            let cast = f.cast.iter().map(|n| (n, false));
            let directors = f.director.iter().map(|n| (n, true));
            for (name, directs) in directors.chain(cast) {
                let person = people
                    .entry(crate::tmdb::same_name_key(name))
                    .or_insert_with(|| Person {
                        name: name.clone(),
                        directs,
                        liked: 0.0,
                        refused: 0.0,
                        titles: Vec::new(),
                    });
                if e.mass < 0.0 {
                    person.refused -= e.mass;
                } else if person.titles.last() != Some(&i) {
                    person.liked += e.mass;
                    if e.liked() {
                        person.titles.push(i);
                    }
                    // Someone who acts in one and directs another goes as an actor.
                    person.directs &= directs;
                }
            }
        }
        Self {
            genres: genres.read(3.0, genres::common),
            decades: decades
                .read(4.0, common_decade)
                .into_iter()
                .filter_map(|(d, pull)| Some((d.parse().ok()?, pull)))
                .collect(),
            origins: origins.read(3.0, common_origin),
            kinds: kinds.read(6.0, |_| 0.5),
            people,
            known: evidence
                .iter()
                .filter(|e| e.liked() && !e.facts.is_empty())
                .count(),
        }
    }

    /// How much a genre pulls (0 when nothing is known about it).
    pub fn genre(&self, genre: &str) -> f64 {
        self.genres.get(genre).copied().unwrap_or(0.0)
    }

    /// How much titles made in `origin`'s language pull.
    pub fn origin(&self, origin: &str) -> f64 {
        self.origins.get(origin).copied().unwrap_or(0.0)
    }

    /// How much films (`movie`) or series pull.
    pub fn kind(&self, kind: &str) -> f64 {
        self.kinds.get(kind_of(kind)).copied().unwrap_or(-0.5)
    }

    /// The decade this profile goes for more than people in general, if one stands out.
    pub fn top_decade(&self) -> Option<u16> {
        self.decades
            .iter()
            .filter(|(_, pull)| **pull > 0.3)
            .max_by(|a, b| a.1.total_cmp(b.1))
            .map(|(d, _)| *d)
    }

    /// The language other than English it goes for more than people in general.
    pub fn top_origin(&self) -> Option<&str> {
        self.origins
            .iter()
            .filter(|(o, pull)| *o != "en" && **pull > 0.3)
            .max_by(|a, b| a.1.total_cmp(b.1))
            .map(|(o, _)| o.as_str())
    }

    /// The genres that pull, strongest first.
    pub fn top_genres(&self) -> Vec<&str> {
        let mut all: Vec<(&str, f64)> = self
            .genres
            .iter()
            .filter(|(_, pull)| **pull > 0.1)
            .map(|(g, pull)| (g.as_str(), *pull))
            .collect();
        all.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(b.0)));
        all.into_iter().map(|(g, _)| g).collect()
    }

    /// The people behind two or more liked titles, strongest first.
    pub fn top_people(&self) -> Vec<&Person> {
        let mut all: Vec<&Person> = self
            .people
            .values()
            .filter(|p| p.titles.len() >= 2 && p.pull() > 0.2)
            .collect();
        all.sort_by(|a, b| {
            b.pull()
                .total_cmp(&a.pull())
                .then_with(|| a.name.cmp(&b.name))
        });
        all
    }

    pub fn person(&self, name: &str) -> Option<&Person> {
        self.people.get(&crate::tmdb::same_name_key(name))
    }

    /// How well a title with these facts fits, 0 for one that says nothing either way.
    pub fn fit(&self, facts: &Facts, kind: &str) -> f64 {
        let n = facts.genres.len().max(1) as f64;
        let genre: f64 = facts.genres.iter().map(|g| self.genre(g)).sum::<f64>() / n.sqrt();
        let person: f64 = facts
            .director
            .iter()
            .chain(&facts.cast)
            .filter_map(|p| self.person(p))
            .map(Person::pull)
            .sum::<f64>()
            .clamp(-0.6, 1.2);
        let decade = facts
            .decade()
            .and_then(|d| self.decades.get(&d))
            .copied()
            .unwrap_or(0.0);
        let origin = facts.origin.as_deref().map_or(0.0, |o| self.origin(o));
        let kind = self.kinds.get(kind_of(kind)).copied().unwrap_or(0.0);
        0.9 * genre.clamp(-2.0, 2.0) + 0.9 * person + 0.3 * decade + 0.45 * origin + 0.3 * kind
    }
}

/// Films, or anything with episodes.
fn kind_of(kind: &str) -> &'static str {
    if is_series(kind) { "series" } else { "movie" }
}

/// How alike two titles are, 0 to 1: their genres (rare ones shared count more than drama),
/// the people in both, where they come from, when.
pub fn alike(a: &Facts, b: &Facts) -> f64 {
    let weight = |g: &String| -genres::common(g).ln();
    let shared: f64 = a
        .genres
        .iter()
        .filter(|g| b.genres.contains(g))
        .map(weight)
        .sum();
    let all: f64 = a.genres.iter().map(weight).sum::<f64>()
        + b.genres
            .iter()
            .filter(|g| !a.genres.contains(g))
            .map(weight)
            .sum::<f64>();
    let genre = if all > 0.0 { shared / all } else { 0.0 };
    let people = a
        .cast
        .iter()
        .chain(&a.director)
        .filter(|p| b.cast.contains(p) || b.director.contains(p))
        .count();
    let origin = match (&a.origin, &b.origin) {
        // Sharing English says little; sharing Korean does.
        (Some(x), Some(y)) if x == y => {
            if x == "en" {
                0.4
            } else {
                1.0
            }
        }
        _ => 0.0,
    };
    let year = match (a.year, b.year) {
        (Some(x), Some(y)) => (1.0 - f64::from(x.abs_diff(y)) / 15.0).max(0.0),
        _ => 0.0,
    };
    0.55 * genre + 0.25 * (1.0 - 0.5f64.powi(people as i32)) + 0.1 * origin + 0.1 * year
}

#[cfg(test)]
mod tests;
