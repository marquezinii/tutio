//! The "For you" page out of a [`Taste`] and the titles at hand: what is left out, the order,
//! the rows, and the reason each one gives (R-DESC-5, R-DESC-7, R-DESC-8). Pure, like the rest of
//! `taste`.
//!
//! A reason is a fact of this profile, checked here before it is said: a title it really
//! finished, someone who really is in two titles it liked, three crime series it really
//! watched. When no fact holds, there is no row: a few good rows beat a wall of thin ones.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use super::{Evidence, Facts, How, Taste, alike, genres, is_series, kind_of};
use crate::types::MetaPreview;

/// Below this many liked titles the page has nothing to go by: it asks for a few first.
pub const COLD_BELOW: usize = 2;
/// Below this many it works, and says it is still getting to know the person.
pub const THIN_BELOW: usize = 6;
/// Rows on the page, the honest "popular" one of a thin history apart.
const MAX_ROWS: usize = 6;
/// Rows that say the same kind of thing ("Because you watched …").
const MAX_ALIKE_ROWS: usize = 3;
const MAX_ITEMS: usize = 18;
/// The best matches given: the first opens the page, the next takes its place when the
/// person says no.
const MAX_BEST: usize = 5;
/// From this likeness on, "Because you finished …" holds.
const ALIKE: f64 = 0.46;
/// What a title must score to be suggested at all.
const FLOOR: f64 = 0.0;
/// Liked titles (and refused ones) each candidate is compared with, the strongest first.
const COMPARED: usize = 80;

/// A title that could be suggested.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    pub meta: MetaPreview,
    #[serde(default)]
    pub facts: Facts,
    /// How well known it is, 0 to 1 (its place in the lists that had it, or TMDB's votes).
    #[serde(default)]
    pub fame: f64,
    /// The profile's titles TMDB recommends it after (their ids).
    #[serde(default)]
    pub after: Vec<String>,
}

impl Candidate {
    /// Joins another copy of the same title: what one doesn't know, the other may.
    pub fn join(&mut self, other: Candidate) {
        self.facts.fill(&other.facts);
        self.fame = self.fame.max(other.fame);
        for id in other.after {
            if !self.after.contains(&id) {
                self.after.push(id);
            }
        }
        let (a, b) = (&mut self.meta, other.meta);
        a.poster = a.poster.take().or(b.poster);
        a.background = a.background.take().or(b.background);
        a.logo = a.logo.take().or(b.logo);
        a.description = a.description.take().or(b.description);
        a.imdb_rating = a.imdb_rating.take().or(b.imdb_rating);
        a.moviedb_id = a.moviedb_id.take().or(b.moviedb_id);
        a.release_info = a.release_info.take().or(b.release_info);
        if a.genres.is_empty() {
            a.genres = b.genres;
        }
    }
}

/// One of the profile's titles, by name.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Named {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub name: String,
}

/// What a reason may say the profile did with a title: it really watched it, or picked it.
/// Never one it only started, saved, left or refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Did {
    Finished,
    Watched,
    Episodes,
    Liked,
}

impl Did {
    pub fn of(how: How) -> Option<Self> {
        match how {
            How::Finished => Some(Self::Finished),
            How::Watched => Some(Self::Watched),
            How::Episodes => Some(Self::Episodes),
            How::Liked => Some(Self::Liked),
            How::Started | How::Saved | How::Left | How::Refused => None,
        }
    }
}

/// Why something is suggested: a fact of the profile the interface puts into words.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", tag = "why")]
pub enum Reason {
    /// "Because you finished Dark".
    #[serde(rename_all = "camelCase")]
    Title {
        how: Did,
        id: String,
        #[serde(rename = "type")]
        kind: String,
        name: String,
        poster: Option<String>,
        /// Episodes watched, for "you watched 12 episodes of …".
        episodes: u32,
    },
    /// "With Pedro Pascal" or "Directed by Greta Gerwig", and the liked titles they are in.
    #[serde(rename_all = "camelCase")]
    Person {
        name: String,
        /// They direct what is suggested, rather than act in it.
        directs: bool,
        titles: Vec<Named>,
    },
    /// "Crime series from the 2010s, like the ones you finish".
    #[serde(rename_all = "camelCase")]
    Genre {
        genre: String,
        #[serde(rename = "type")]
        kind: String,
        decade: Option<u16>,
        /// All of them were played to the end here ("finish", not just "watch").
        finished: bool,
        /// How many the profile watched.
        count: usize,
    },
    /// "In Korean, like 3 titles you watched".
    #[serde(rename_all = "camelCase")]
    Origin { language: String, count: usize },
    /// "Popular on your add-ons": no taste in it, and said so.
    Popular,
    /// "38 min left": only said on Tonight, like the ones below ([`super::tonight`]).
    #[serde(rename_all = "camelCase")]
    Unfinished { minutes: u32 },
    /// The next episode of a series it is watching.
    Next,
    /// "You saved it 3 weeks ago"; `at` in Unix seconds, `None` when that date says nothing.
    #[serde(rename_all = "camelCase")]
    Saved { at: Option<i64> },
    /// "Nothing like Dark or Narcos", the last titles it watched.
    #[serde(rename_all = "camelCase")]
    Unlike { titles: Vec<Named> },
}

/// A title and why.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Match {
    pub meta: MetaPreview,
    pub reason: Reason,
    /// The genres it has in common with what the reason names.
    pub shares: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    pub reason: Reason,
    /// The genres its titles have in common with the reason's title.
    pub shares: Vec<String>,
    pub items: Vec<MetaPreview>,
}

/// How much the page has to go by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Knows {
    /// Too little: ask for a few titles first.
    Cold,
    /// A little, and the page says so.
    Thin,
    Enough,
}

impl Knows {
    pub fn of(taste: &Taste) -> Self {
        match taste.known {
            n if n < COLD_BELOW => Knows::Cold,
            n if n < THIN_BELOW => Knows::Thin,
            _ => Knows::Enough,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    pub knows: Knows,
    /// Titles the profile likes that it goes by.
    pub known: usize,
    pub best: Vec<Match>,
    pub rows: Vec<Row>,
}

/// What a profile already has something to do with: never suggested. By id, and by name, kind
/// and year for the same film under another add-on's id.
#[derive(Debug, Default)]
pub struct Known {
    ids: HashSet<String>,
    names: HashMap<String, Option<u16>>,
}

fn name_key(name: &str, kind: &str) -> String {
    format!("{}|{}", kind_of(kind), crate::tmdb::same_name_key(name))
}

impl Known {
    /// A title of the profile's: seen, in progress, in the library or a list, or one it gave
    /// its opinion of.
    pub fn add(&mut self, id: &str, name: &str, kind: &str, year: Option<u16>) {
        self.ids.insert(id.to_owned());
        self.names.insert(name_key(name, kind), year);
    }

    pub fn has(&self, meta: &MetaPreview, year: Option<u16>) -> bool {
        if self.ids.contains(&meta.id)
            || meta
                .moviedb_id
                .as_ref()
                .is_some_and(|id| self.ids.contains(&format!("tmdb:{id}")))
        {
            return true;
        }
        match (self.names.get(&name_key(&meta.name, &meta.kind)), year) {
            // The same name is the same title only in the same year (a remake isn't).
            (Some(Some(a)), Some(b)) => a.abs_diff(b) <= 1,
            _ => false,
        }
    }
}

/// A candidate with its score and the liked title it is most like.
pub(super) struct Scored<'a> {
    pub(super) c: &'a Candidate,
    pub(super) score: f64,
    nearest: Option<(usize, f64)>,
}

/// Scores a candidate: the taste's own pull, plus being like (or recommended after) particular
/// titles the profile liked, which is what keeps two tastes in one profile apart, less being
/// like the ones it turned down.
pub(super) fn score<'a>(
    c: &'a Candidate,
    taste: &Taste,
    evidence: &[Evidence],
    liked: &[usize],
    refused: &[usize],
) -> Scored<'a> {
    let mut near: Vec<(usize, f64, f64)> = liked
        .iter()
        .map(|&i| {
            let e = &evidence[i];
            let same_kind = kind_of(&e.kind) == kind_of(&c.meta.kind);
            let like = alike(&e.facts, &c.facts) * if same_kind { 1.0 } else { 0.85 };
            (i, like, like * e.weight.min(1.2))
        })
        .collect();
    near.sort_by(|a, b| b.2.total_cmp(&a.2));
    near.truncate(3);
    let close = near.iter().map(|n| n.2).sum::<f64>() / near.len().max(1) as f64;
    let unlike = refused
        .iter()
        .map(|&i| {
            let like = alike(&evidence[i].facts, &c.facts);
            (like - 0.35).max(0.0) * -evidence[i].weight
        })
        .fold(0.0, f64::max);
    let after: f64 = c
        .after
        .iter()
        .filter_map(|id| evidence.iter().find(|e| e.id == *id && e.liked()))
        .map(|e| e.weight)
        .sum();
    let rated = if c.meta.imdb_rating.is_some() || !c.after.is_empty() {
        0.0
    } else {
        -0.1
    };
    Scored {
        score: 0.55 * taste.fit(&c.facts, &c.meta.kind)
            + 1.3 * close
            + 0.8 * (1.0 - (-after).exp())
            + 0.35 * c.fame
            + rated
            - 1.6 * unlike,
        nearest: near.first().map(|n| (n.0, n.1)),
        c,
    }
}

/// The liked and the refused titles worth comparing with, strongest first.
pub(super) fn compared(evidence: &[Evidence]) -> (Vec<usize>, Vec<usize>) {
    let pick = |keep: &dyn Fn(&Evidence) -> bool| -> Vec<usize> {
        evidence
            .iter()
            .enumerate()
            .filter(|(_, e)| keep(e) && !e.facts.is_empty())
            .map(|(i, _)| i)
            .take(COMPARED)
            .collect()
    };
    (pick(&|e| e.liked()), pick(&|e| e.weight <= -0.15))
}

/// The `max` of `candidates` that fit best, without the ones the profile already knows.
pub fn best_of(
    candidates: Vec<Candidate>,
    evidence: &[Evidence],
    taste: &Taste,
    known: &Known,
    max: usize,
) -> Vec<Candidate> {
    let (liked, refused) = compared(evidence);
    let mut all: Vec<(f64, Candidate)> = candidates
        .into_iter()
        .filter(|c| !known.has(&c.meta, c.facts.year))
        .map(|c| (score(&c, taste, evidence, &liked, &refused).score, c))
        .collect();
    all.sort_by(|a, b| {
        b.0.total_cmp(&a.0)
            .then_with(|| a.1.meta.id.cmp(&b.1.meta.id))
    });
    all.truncate(max);
    all.into_iter().map(|(_, c)| c).collect()
}

/// Titles of the profile worth asking (or showing) more like, best first: strong, really
/// watched or picked, of its main tastes, and not all alike.
pub fn seeds<'a>(evidence: &'a [Evidence], taste: &Taste, max: usize) -> Vec<&'a Evidence> {
    let mut all: Vec<(f64, &Evidence)> = evidence
        .iter()
        .filter(|e| e.liked() && Did::of(e.how).is_some() && !e.facts.genres.is_empty())
        .map(|e| {
            (
                e.weight + 0.5 * taste.fit(&e.facts, &e.kind).clamp(-1.0, 1.5),
                e,
            )
        })
        .collect();
    all.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.id.cmp(&b.1.id)));
    let mut out: Vec<&Evidence> = Vec::new();
    for (_, e) in all {
        if out.len() == max {
            break;
        }
        if out.iter().all(|o| alike(&o.facts, &e.facts) < 0.75) {
            out.push(e);
        }
    }
    out
}

fn title_reason(e: &Evidence) -> Option<Reason> {
    Some(Reason::Title {
        how: Did::of(e.how)?,
        id: e.id.clone(),
        kind: e.kind.clone(),
        name: e.name.clone(),
        poster: e.poster.clone(),
        episodes: e.episodes,
    })
}

/// The genres `a` and `b` share, the telling ones first.
fn shared(a: &Facts, b: &Facts) -> Vec<String> {
    let mut both: Vec<&String> = a.genres.iter().filter(|g| b.genres.contains(g)).collect();
    both.sort_by(|x, y| genres::common(x).total_cmp(&genres::common(y)));
    both.into_iter().take(3).cloned().collect()
}

/// The strongest true thing to say about why this title, if there is one.
pub(super) fn reason_for(
    s: &Scored<'_>,
    taste: &Taste,
    evidence: &[Evidence],
) -> Option<(Reason, Vec<String>)> {
    let facts = &s.c.facts;
    let because = |e: &Evidence| {
        let reason = title_reason(e).filter(|_| e.liked())?;
        Some((reason, shared(&e.facts, facts)))
    };
    // TMDB puts it after something they liked.
    let after = evidence
        .iter()
        .filter(|e| s.c.after.contains(&e.id))
        .find_map(because);
    if after.is_some() {
        return after;
    }
    // Someone from two titles they liked, for what they do in this one (both: what the profile
    // knows them for).
    let directors = facts.director.iter().map(|n| (n, true));
    let cast = facts.cast.iter().map(|n| (n, false));
    let person = directors
        .chain(cast)
        .filter_map(|(n, directs)| Some((taste.person(n)?, directs)))
        .filter(|(p, _)| p.titles.len() >= 2)
        .max_by(|(a, x), (b, y)| {
            a.liked
                .total_cmp(&b.liked)
                .then((*x == a.directs).cmp(&(*y == b.directs)))
        });
    if let Some((p, directs)) = person {
        return Some((person_reason(p, directs, evidence), Vec::new()));
    }
    let (i, like) = s.nearest?;
    let e = &evidence[i];
    if like >= ALIKE { because(e) } else { None }
}

fn person_reason(p: &super::Person, directs: bool, evidence: &[Evidence]) -> Reason {
    Reason::Person {
        name: p.name.clone(),
        directs,
        titles: p
            .titles
            .iter()
            .take(3)
            .map(|&i| Named {
                id: evidence[i].id.clone(),
                kind: evidence[i].kind.clone(),
                name: evidence[i].name.clone(),
            })
            .collect(),
    }
}

/// Two parts of the same story, by their names: "Harry Potter and the …", "Naruto" and
/// "Naruto: Shippuden". One of them on screen speaks for the rest.
pub(super) fn same_saga(a: &str, b: &str) -> bool {
    let words = |name: &str| -> Vec<String> {
        name.split(|c: char| c.is_whitespace() || c == ':')
            .map(crate::tmdb::same_name_key)
            .filter(|w| !w.is_empty() && w != "the")
            .collect()
    };
    let (a, b) = (words(a), words(b));
    let same: Vec<&String> = a
        .iter()
        .zip(&b)
        .take_while(|(x, y)| x == y)
        .map(|(x, _)| x)
        .collect();
    // "The Lord of the Flies" shares one word that says something with the Rings.
    let telling = same.iter().filter(|w| w.len() >= 3).count();
    telling >= 2 || (same.len() == 1 && a.len().min(b.len()) == 1 && a[0].len() >= 5)
}

/// Orders `scored` best first, but never several alike in a row: each next one gives up what
/// it repeats of the last few.
pub(super) fn varied<'a, 's>(
    mut left: Vec<(&'s Scored<'a>, f64)>,
    max: usize,
) -> Vec<&'s Scored<'a>> {
    left.sort_by(|a, b| {
        b.1.total_cmp(&a.1)
            .then_with(|| a.0.c.meta.id.cmp(&b.0.c.meta.id))
    });
    // Far down the list nothing can still win a place.
    left.truncate(max * 4);
    let mut out: Vec<&Scored<'a>> = Vec::new();
    while out.len() < max && !left.is_empty() {
        let (at, _) = left
            .iter()
            .enumerate()
            .map(|(i, (s, value))| {
                let repeats = out
                    .iter()
                    .rev()
                    .take(4)
                    .map(|o| {
                        let saga = same_saga(&o.c.meta.name, &s.c.meta.name);
                        alike(&o.c.facts, &s.c.facts) + if saga { 1.0 } else { 0.0 }
                    })
                    .fold(0.0, f64::max);
                (i, value - 0.35 * repeats)
            })
            .max_by(|a, b| a.1.total_cmp(&b.1).then_with(|| b.0.cmp(&a.0)))
            .expect("left is not empty");
        out.push(left.remove(at).0);
    }
    out
}

/// How well a candidate belongs in a row, `None` when it doesn't.
type Belongs<'e> = Box<dyn Fn(&Scored<'_>) -> Option<f64> + 'e>;

/// A row that could be on the page: who belongs to it, and how much it has to say.
struct Idea<'e> {
    reason: Reason,
    seed: Option<&'e Evidence>,
    strength: f64,
    /// The profile's titles it stands on: "action films" and "adventure films" are the same row
    /// said twice when both come from the same few films.
    basis: Vec<&'e str>,
    min: usize,
    belongs: Belongs<'e>,
}

fn ideas<'e>(evidence: &'e [Evidence], taste: &'e Taste) -> Vec<Idea<'e>> {
    let mut out: Vec<Idea<'e>> = Vec::new();
    for e in seeds(evidence, taste, 5) {
        let Some(reason) = title_reason(e) else {
            continue;
        };
        out.push(Idea {
            reason,
            seed: Some(e),
            strength: 1.1 * e.weight,
            basis: evidence
                .iter()
                .filter(|x| x.liked() && (x.id == e.id || alike(&x.facts, &e.facts) >= ALIKE))
                .map(|x| x.id.as_str())
                .collect(),
            min: 6,
            belongs: Box::new(move |s| {
                let after = s.c.after.contains(&e.id);
                let same_kind = kind_of(&e.kind) == kind_of(&s.c.meta.kind);
                let like = alike(&e.facts, &s.c.facts) * if same_kind { 1.0 } else { 0.85 };
                (after || like >= ALIKE).then_some(like + if after { 0.6 } else { 0.0 })
            }),
        });
    }
    for p in taste.top_people().into_iter().take(4) {
        out.push(Idea {
            reason: person_reason(p, p.directs, evidence),
            seed: None,
            strength: 0.45 + 0.2 * p.liked.min(3.0),
            basis: p.titles.iter().map(|&i| evidence[i].id.as_str()).collect(),
            min: 3,
            // "With" is not said of what they only direct, nor the other way round.
            belongs: Box::new(move |s| {
                let f = &s.c.facts;
                let there = if p.directs { &f.director } else { &f.cast };
                there.contains(&p.name).then_some(0.5)
            }),
        });
    }
    let watched: Vec<&Evidence> = evidence
        .iter()
        .filter(|e| e.liked() && e.how.watched())
        .collect();
    let all: f64 = watched.iter().map(|e| e.mass).sum();
    for genre in taste.top_genres().into_iter().take(5) {
        if taste.genre(genre) < 0.25 {
            continue;
        }
        for series in [false, true] {
            let of: Vec<&&Evidence> = watched
                .iter()
                .filter(|e| {
                    is_series(&e.kind) == series && e.facts.genres.iter().any(|g| g == genre)
                })
                .collect();
            // Three titles out of a hundred are an accident, not a habit.
            let share = of.iter().map(|e| e.mass).sum::<f64>() / all;
            if of.len() < 3 || share < 0.1 {
                continue;
            }
            // Mostly from one decade: worth saying, when it isn't just "recent".
            let mut decades: HashMap<u16, usize> = HashMap::new();
            for d in of.iter().filter_map(|e| e.facts.decade()) {
                *decades.entry(d).or_default() += 1;
            }
            let decade = decades
                .into_iter()
                .filter(|(_, n)| *n >= 3 && *n * 10 >= of.len() * 6)
                .map(|(d, _)| d)
                .max();
            for decade in [decade, None] {
                let counted: Vec<_> = of
                    .iter()
                    .filter(|e| decade.is_none() || e.facts.decade() == decade)
                    .collect();
                let genre = genre.to_owned();
                out.push(Idea {
                    reason: Reason::Genre {
                        genre: genre.clone(),
                        kind: if series { "series" } else { "movie" }.to_owned(),
                        decade,
                        finished: counted.iter().all(|e| e.how == How::Finished),
                        count: counted.len(),
                    },
                    seed: None,
                    strength: 0.45
                        + 0.35 * taste.genre(&genre)
                        + 0.02 * (counted.len().min(10) as f64)
                        + if decade.is_some() { 0.1 } else { 0.0 },
                    basis: counted.iter().map(|e| e.id.as_str()).collect(),
                    min: 8,
                    belongs: Box::new(move |s| {
                        let f = &s.c.facts;
                        (is_series(&s.c.meta.kind) == series
                            && f.genres.contains(&genre)
                            && (decade.is_none() || f.decade() == decade))
                            .then_some(0.4)
                    }),
                });
                if decade.is_none() {
                    break;
                }
            }
        }
    }
    let mut origins: HashMap<&str, usize> = HashMap::new();
    for o in watched.iter().filter_map(|e| e.facts.origin.as_deref()) {
        *origins.entry(o).or_default() += 1;
    }
    for (origin, count) in origins {
        if origin == "en" || count < 3 || taste.origin(origin) <= 0.45 {
            continue;
        }
        let origin = origin.to_owned();
        out.push(Idea {
            reason: Reason::Origin {
                language: origin.clone(),
                count,
            },
            seed: None,
            strength: 0.4 + 0.35 * taste.origin(&origin),
            basis: watched
                .iter()
                .filter(|e| e.facts.origin.as_deref() == Some(&origin))
                .map(|e| e.id.as_str())
                .collect(),
            min: 5,
            belongs: Box::new(move |s| {
                (s.c.facts.origin.as_deref() == Some(&origin)).then_some(0.4)
            }),
        });
    }
    out
}

/// How a reason's kind counts for variety: at most a few of each on one page.
fn family(reason: &Reason) -> usize {
    match reason {
        Reason::Title { .. } => 0,
        Reason::Person { .. } => 1,
        Reason::Genre { .. } => 2,
        Reason::Origin { .. } => 3,
        Reason::Popular
        | Reason::Unfinished { .. }
        | Reason::Next
        | Reason::Saved { .. }
        | Reason::Unlike { .. } => 4,
    }
}

/// The page for a profile: `evidence` from [`super::weigh`], `candidates` from wherever they
/// came, `known` what must not show. `this_year`: a film of next year can't be watched yet.
pub fn page(
    evidence: &[Evidence],
    taste: &Taste,
    candidates: &[Candidate],
    known: &Known,
    this_year: u16,
) -> Page {
    let knows = Knows::of(taste);
    let mut page = Page {
        knows,
        known: taste.known,
        best: Vec::new(),
        rows: Vec::new(),
    };
    if knows == Knows::Cold {
        return page;
    }
    let (liked, refused) = compared(evidence);
    let mut seen = HashSet::new();
    let scored: Vec<Scored<'_>> = candidates
        .iter()
        .filter(|c| c.facts.year.is_none_or(|y| y <= this_year))
        .filter(|c| !known.has(&c.meta, c.facts.year) && seen.insert(&c.meta.id))
        .map(|c| score(c, taste, evidence, &liked, &refused))
        .collect();
    let good: Vec<&Scored<'_>> = scored.iter().filter(|s| s.score > FLOOR).collect();

    // The opening: the best title there is something true to say about, with artwork if two
    // are about as good.
    let with_reason: Vec<(&Scored<'_>, f64)> = good
        .iter()
        .filter(|s| reason_for(s, taste, evidence).is_some())
        .map(|s| {
            let art = if s.c.meta.background.is_some() {
                0.15
            } else {
                0.0
            };
            (*s, s.score + art)
        })
        .collect();
    page.best = varied(with_reason, MAX_BEST)
        .into_iter()
        .filter_map(|s| {
            let (reason, shares) = reason_for(s, taste, evidence)?;
            Some(Match {
                meta: s.c.meta.clone(),
                reason,
                shares,
            })
        })
        .collect();

    // The one on show; the others may still be in a row.
    let mut used: HashSet<&str> = page
        .best
        .iter()
        .take(1)
        .map(|m| m.meta.id.as_str())
        .collect();
    let mut ideas = ideas(evidence, taste);
    let mut families = [0usize; 5];
    let mut rows_told: Vec<(usize, HashSet<&str>)> = Vec::new();
    let mut told: HashSet<&str> = HashSet::new();
    let mass: HashMap<&str, f64> = evidence.iter().map(|e| (e.id.as_str(), e.mass)).collect();
    while page.rows.len() < MAX_ROWS && !ideas.is_empty() {
        // The idea with the most to say now: a kind of reason already on the page says less.
        let at = ideas
            .iter()
            .enumerate()
            .map(|(i, idea)| {
                let again = families[family(&idea.reason)] as i32;
                // The part of the taste no row speaks for yet: with two tastes in one
                // profile, the quieter one gets its row before the louder one's third.
                let new: f64 = idea
                    .basis
                    .iter()
                    .filter(|id| !told.contains(*id))
                    .map(|id| mass[id])
                    .sum();
                let speaks = 0.35 + 0.65 * (1.0 - (-new / 2.5).exp());
                (i, idea.strength * 0.72f64.powi(again) * speaks)
            })
            .max_by(|a, b| a.1.total_cmp(&b.1).then_with(|| b.0.cmp(&a.0)))
            .map(|(i, _)| i)
            .expect("ideas is not empty");
        let idea = ideas.remove(at);
        let kind = family(&idea.reason);
        // Two titles of theirs may lead to two rows, however alike: each names another one.
        let said = rows_told
            .iter()
            .filter(|(k, _)| *k == kind && idea.seed.is_none())
            .map(|(_, basis)| idea.basis.iter().filter(|id| basis.contains(*id)).count())
            .max()
            .unwrap_or(0);
        if families[kind] == MAX_ALIKE_ROWS || said > 0 && said * 10 >= idea.basis.len() * 6 {
            continue;
        }
        let members: Vec<(&Scored<'_>, f64)> = good
            .iter()
            .filter(|s| !used.contains(s.c.meta.id.as_str()))
            .filter_map(|s| Some((*s, (idea.belongs)(s)? + 0.6 * s.score)))
            .collect();
        if members.len() < idea.min {
            continue;
        }
        let items = varied(members, MAX_ITEMS);
        used.extend(items.iter().map(|s| s.c.meta.id.as_str()));
        families[kind] += 1;
        told.extend(&idea.basis);
        rows_told.push((kind, idea.basis.into_iter().collect()));
        // What the row's titles really have in common with its seed: a genre most of them have.
        let shares = idea.seed.map_or_else(Vec::new, |e| {
            shared(&e.facts, &e.facts)
                .into_iter()
                .filter(|g| {
                    let with = items
                        .iter()
                        .filter(|s| s.c.facts.genres.contains(g))
                        .count();
                    with * 10 >= items.len() * 7
                })
                .take(2)
                .collect()
        });
        page.rows.push(Row {
            reason: idea.reason,
            shares,
            items: items.into_iter().map(|s| s.c.meta.clone()).collect(),
        });
    }
    // Right under the opening, another reason: the same words twice would read as one row.
    if let [first, second, ..] = page.rows.as_mut_slice()
        && page.best.first().is_some_and(|b| b.reason == first.reason)
    {
        std::mem::swap(first, second);
    }
    if knows == Knows::Thin {
        let popular: Vec<(&Scored<'_>, f64)> = scored
            .iter()
            .filter(|s| !used.contains(s.c.meta.id.as_str()) && s.score > -0.3)
            .map(|s| (s, s.c.fame))
            .collect();
        if popular.len() >= 6 {
            page.rows.push(Row {
                reason: Reason::Popular,
                shares: Vec::new(),
                items: varied(popular, MAX_ITEMS)
                    .into_iter()
                    .map(|s| s.c.meta.clone())
                    .collect(),
            });
        }
    }
    page
}

/// Titles to pick from when there is little to go by: well known, already out, and as unlike
/// each other as they come, so any taste finds something of its own.
pub fn starters(candidates: &[Candidate], this_year: u16, max: usize) -> Vec<MetaPreview> {
    let mut left: Vec<&Candidate> = candidates
        .iter()
        .filter(|c| c.meta.poster.is_some() && !c.facts.genres.is_empty())
        .filter(|c| c.meta.imdb_rating.is_some() || c.meta.moviedb_id.is_some())
        .filter(|c| c.facts.year.is_some_and(|y| y < this_year))
        .collect();
    left.sort_by(|a, b| {
        b.fame
            .total_cmp(&a.fame)
            .then_with(|| a.meta.id.cmp(&b.meta.id))
    });
    left.truncate(max * 8);
    let mut out: Vec<&Candidate> = Vec::new();
    // How many of the picked have each genre: the next one brings what is still missing.
    let mut met: HashMap<&str, usize> = HashMap::new();
    let mut series = 0usize;
    while out.len() < max && !left.is_empty() {
        let at = left
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let lead = c
                    .facts
                    .genres
                    .iter()
                    .max_by(|a, b| genres::common(b).total_cmp(&genres::common(a)));
                let crowd = lead.map_or(0, |g| met.get(g.as_str()).copied().unwrap_or(0));
                let half = if is_series(&c.meta.kind) {
                    series * 2 > out.len()
                } else {
                    (out.len() - series) * 2 > out.len()
                };
                let old = c.facts.year.is_some_and(|y| y < 1975);
                let value = c.fame
                    - 0.3 * crowd as f64
                    - if half { 0.15 } else { 0.0 }
                    - if old { 0.2 } else { 0.0 };
                (i, value)
            })
            .max_by(|a, b| a.1.total_cmp(&b.1).then_with(|| b.0.cmp(&a.0)))
            .map(|(i, _)| i)
            .expect("left is not empty");
        let c = left.remove(at);
        for g in &c.facts.genres {
            *met.entry(g).or_default() += 1;
        }
        series += usize::from(is_series(&c.meta.kind));
        out.push(c);
    }
    out.into_iter().map(|c| c.meta.clone()).collect()
}
