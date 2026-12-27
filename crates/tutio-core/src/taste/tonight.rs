//! "Tonight" (R-DESC-16): out of what is at hand, the few titles that answer an evening, each
//! with a true reason. Pure, like the rest of `taste`: `crate::for_you::tonight` brings the
//! titles in.
//!
//! Two questions, both optional. **Time**: with a limit, only a title whose length is known gets
//! in; nobody's length is guessed. **Mood**: a rule over genres, nothing cleverer, so a title
//! without genres never passes for one. Then a few places, each saying something else:
//! something left half way, what fits the profile best, something it had saved, something unlike
//! what it watched lately.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use super::suggest::{self, Candidate, Known, Named, Reason, Scored};
use super::{Evidence, Facts, How, Taste, alike, is_series, kind_of};
use crate::types::MetaPreview;

/// Past the time asked for by this much still fits: it is the end credits.
pub const CREDITS: u32 = 5;
/// An "episode" longer than this is a whole miniseries, added up: nobody knows its episodes'.
const LONGEST_EPISODE: u32 = 150;
/// How much of a mood a title must have to be shown under it, 0 to 1.
const BELONGS: f64 = 0.4;
/// A title turned down by its likeness to others ("not interested") isn't brought up: the same
/// floor as the "popular" row's. Asked for by its mood, it only goes last.
const FLOOR: f64 = -0.3;
/// Below this likeness to each of the last titles watched, it is something different.
const UNLIKE: f64 = 0.22;
/// The last titles watched that "something different" is measured against.
const LATELY: usize = 5;
/// Rated this much, or this well known when nobody rates it, a different title is a good one.
const GOOD_RATING: f64 = 7.0;
const GOOD_FAME: f64 = 0.5;
/// What the evening itself adds, at most: of titles about as good, another goes first each day.
/// Who took none of them yesterday isn't told the same three again.
const TURN: f64 = 0.3;
/// How many of each place are given: the first is on show, the next ones take its place when the
/// person says "not this one".
const MAX_OF_A_KIND: usize = 4;
const MAX_MORE: usize = 9;

/// What somebody feels like. Each is a rule over genres ([`Mood::fit`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Mood {
    Laugh,
    Edge,
    Scared,
    Light,
    Moved,
    World,
    Learn,
}

/// The genres of a mood.
struct Rule {
    /// How much each of these makes a title belong; the strongest one counts.
    any: &'static [(&'static str, f64)],
    /// One of these and it doesn't, whatever else it is.
    never: &'static [&'static str],
    /// These make it more or less so.
    tint: &'static [(&'static str, f64)],
}

const UNSCRIPTED: [&str; 3] = ["Reality-TV", "Talk-Show", "Game-Show"];

impl Mood {
    pub const ALL: [Mood; 7] = [
        Mood::Laugh,
        Mood::Light,
        Mood::Edge,
        Mood::Scared,
        Mood::Moved,
        Mood::World,
        Mood::Learn,
    ];

    /// Whether a kids profile is offered it. Being scared isn't, nor what is made of crimes.
    pub fn for_kids(self) -> bool {
        !matches!(self, Mood::Scared | Mood::Edge)
    }

    /// The moods a profile can pick from, in the order they are shown.
    pub fn offered(kids: bool) -> Vec<Mood> {
        Self::ALL
            .into_iter()
            .filter(|m| !kids || m.for_kids())
            .collect()
    }

    /// The genres whose lists hold titles for it, the best first.
    pub fn genres(self) -> &'static [&'static str] {
        match self {
            Mood::Laugh => &["Comedy"],
            Mood::Edge => &["Thriller", "Mystery"],
            Mood::Scared => &["Horror"],
            Mood::Light => &["Comedy", "Family", "Animation", "Romance"],
            Mood::Moved => &["Drama", "Romance"],
            Mood::World => &["Sci-Fi", "Fantasy"],
            Mood::Learn => &["Documentary"],
        }
    }

    /// Its name in a cache key: the same word the interface sends.
    pub fn name(self) -> &'static str {
        match self {
            Mood::Laugh => "laugh",
            Mood::Edge => "edge",
            Mood::Scared => "scared",
            Mood::Light => "light",
            Mood::Moved => "moved",
            Mood::World => "world",
            Mood::Learn => "learn",
        }
    }

    fn rule(self) -> Rule {
        match self {
            Mood::Laugh => Rule {
                any: &[("Comedy", 1.0)],
                never: &["Horror", "War", "Thriller"],
                tint: &[("Drama", 0.6), ("Crime", 0.85), ("Mystery", 0.85)],
            },
            Mood::Edge => Rule {
                any: &[("Thriller", 1.0), ("Mystery", 0.85), ("Crime", 0.65)],
                never: &["Comedy", "Family", "Documentary", "Musical", "Music"],
                tint: &[("Romance", 0.6), ("Animation", 0.7), ("Horror", 0.7)],
            },
            Mood::Scared => Rule {
                any: &[("Horror", 1.0)],
                never: &["Family"],
                tint: &[("Comedy", 0.5), ("Animation", 0.6)],
            },
            Mood::Light => Rule {
                any: &[
                    ("Comedy", 1.0),
                    ("Family", 0.95),
                    ("Animation", 0.85),
                    ("Musical", 0.85),
                    ("Romance", 0.8),
                    ("Music", 0.6),
                    ("Adventure", 0.6),
                ],
                never: &["Horror", "War", "Thriller", "Crime", "Mystery"],
                tint: &[
                    ("Drama", 0.45),
                    ("Action", 0.7),
                    ("Biography", 0.7),
                    ("History", 0.7),
                    ("Sci-Fi", 0.8),
                ],
            },
            Mood::Moved => Rule {
                any: &[("Drama", 0.7)],
                never: &[
                    "Horror",
                    "Action",
                    "Sci-Fi",
                    "Thriller",
                    "Crime",
                    "Mystery",
                    "Documentary",
                ],
                tint: &[
                    ("Romance", 1.35),
                    ("Family", 1.35),
                    ("Biography", 1.2),
                    ("Music", 1.2),
                    ("War", 1.2),
                    ("Comedy", 0.65),
                    ("Fantasy", 0.8),
                ],
            },
            Mood::World => Rule {
                any: &[("Fantasy", 1.0), ("Sci-Fi", 1.0)],
                never: &["Documentary"],
                tint: &[("Horror", 0.5), ("Comedy", 0.8), ("Adventure", 1.1)],
            },
            Mood::Learn => Rule {
                any: &[("Documentary", 1.0)],
                never: &[],
                tint: &[("Comedy", 0.6), ("Music", 0.8)],
            },
        }
    }

    /// How much a title has of the mood, 0 to 1. `None`: it isn't one, or nobody says what it is.
    pub fn fit(self, facts: &Facts) -> Option<f64> {
        let has = |g: &str| facts.genres.iter().any(|x| x == g);
        let rule = self.rule();
        // Contestants and guests aren't a film or a series to sink into, whatever they are about.
        if rule.never.iter().chain(&UNSCRIPTED).any(|g| has(g)) {
            return None;
        }
        let lead = rule
            .any
            .iter()
            .filter(|(g, _)| has(g))
            .map(|(_, much)| *much)
            .fold(0.0, f64::max);
        let tint: f64 = rule
            .tint
            .iter()
            .filter(|(g, _)| has(g))
            .map(|(_, by)| by)
            .product();
        let much = (lead * tint).min(1.0);
        (much >= BELONGS).then_some(much)
    }
}

/// What the person asks for tonight.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Ask {
    /// The time they have, in minutes; `None` for as long as it takes.
    pub minutes: Option<u32>,
    pub mood: Option<Mood>,
    /// Which evening it is, by the person's own clock: the same one, the same answers.
    pub evening: i64,
}

impl Ask {
    /// Whether something this long fits, and how well it fills the evening (0 to 1): a film of
    /// 1h45 answers "2 hours" better than one of 1h10. `None` when it doesn't fit, or when there
    /// is a limit and nobody says how long it is.
    fn time(&self, minutes: Option<u32>, series: bool) -> Option<f64> {
        let Some(limit) = self.minutes else {
            return Some(0.0);
        };
        let long = minutes.filter(|m| *m > 0 && *m <= limit + CREDITS)?;
        // Of a series, as many episodes as fit are seen.
        let times = if series { (limit / long).max(1) } else { 1 };
        Some((f64::from(long * times) / f64::from(limit)).min(1.0))
    }

    /// A title's turn this evening, 0 to 1: nothing to do with what it is or who asks.
    fn turn(&self, id: &str) -> f64 {
        // FNV-1a, stirred once more: ids differ by a digit at the end.
        let bytes = self.evening.to_le_bytes().into_iter().chain(id.bytes());
        let mut n = bytes.fold(0xcbf2_9ce4_8422_2325_u64, |n, b| {
            (n ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
        });
        n = (n ^ (n >> 32)).wrapping_mul(0xd6e8_feb8_6659_fd93);
        (n >> 32) as f64 / f64::from(u32::MAX)
    }

    /// How well a title answers: what the profile's taste and others say of it, how much it has
    /// of the mood and how well it fills the time. `None` when it isn't an answer at all.
    fn value(&self, s: &Scored<'_>) -> Option<f64> {
        let c = s.c;
        let time = self.time(length(&c.meta.kind, &c.facts), is_series(&c.meta.kind))?;
        let mood = self.mood(&c.facts)?;
        let turn = TURN * self.turn(&c.meta.id);
        Some(s.score + 0.4 * mood + 0.2 * time + acclaim(&c.meta) + turn)
    }

    /// Whether a title has the mood asked for, whatever its length.
    pub fn wants(&self, facts: &Facts) -> bool {
        self.mood(facts).is_some()
    }

    /// Whether a title has the mood asked for, and how much of it.
    fn mood(&self, facts: &Facts) -> Option<f64> {
        self.mood.map_or(Some(0.0), |m| m.fit(facts))
    }
}

/// How long a film is, or one episode of a series.
pub fn length(kind: &str, facts: &Facts) -> Option<u32> {
    facts
        .minutes
        .filter(|m| !is_series(kind) || *m <= LONGEST_EPISODE)
}

/// A title of the library or a list the profile never started.
#[derive(Debug, Clone, PartialEq)]
pub struct Saved {
    pub title: Candidate,
    /// When it was saved, if the date is believable.
    pub at: Option<i64>,
}

/// Something in "Continue watching", the last one touched first.
#[derive(Debug, Clone, PartialEq)]
pub struct Open {
    pub title: Candidate,
    /// The minutes left of it; `None` for a next episode not begun yet.
    pub left: Option<u32>,
}

/// Everything at hand for an evening.
pub struct Table<'a> {
    pub evidence: &'a [Evidence],
    pub taste: &'a Taste,
    pub candidates: &'a [Candidate],
    pub saved: &'a [Saved],
    pub open: &'a [Open],
    pub known: &'a Known,
    pub this_year: u16,
}

/// What a title is there for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Place {
    /// What fits the profile best (with nothing to go by, what everybody knows).
    Safe,
    /// Left half way, or its next episode is waiting.
    Unfinished,
    /// In the library or a list, never started.
    Saved,
    /// Good, and unlike what was watched lately.
    Different,
    /// The next best ones.
    More,
}

/// One answer for tonight.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Pick {
    pub place: Place,
    pub meta: MetaPreview,
    pub reason: Reason,
    /// The genres it has in common with what the reason names.
    pub shares: Vec<String>,
    /// How long it takes: a film, an episode, or what is left of either. `None`: nobody says.
    pub minutes: Option<u32>,
}

/// A candidate that answers what was asked, and how well.
struct Fit<'t, 'a> {
    s: &'t Scored<'a>,
    value: f64,
}

/// What its rating adds: a safe bet is one other people liked too.
fn acclaim(meta: &MetaPreview) -> f64 {
    let rating: Option<f64> = meta.imdb_rating.as_deref().and_then(|r| r.parse().ok());
    rating.map_or(0.0, |r| ((r - 6.5) * 0.12).clamp(-0.35, 0.25))
}

/// Good by what others say of it: something unlike the profile's taste has only that to show.
fn good(c: &Candidate) -> bool {
    match c
        .meta
        .imdb_rating
        .as_deref()
        .and_then(|r| r.parse::<f64>().ok())
    {
        Some(rating) => rating >= GOOD_RATING,
        None => c.fame >= GOOD_FAME,
    }
}

/// A habit of the profile this title follows: a genre of film or series it watched three or more
/// of, or where it comes from. Said when no title nor person of theirs explains it.
fn habit(c: &Candidate, taste: &Taste, evidence: &[Evidence]) -> Option<Reason> {
    let watched: Vec<&Evidence> = evidence
        .iter()
        .filter(|e| e.liked() && e.how.watched())
        .collect();
    let genre = c
        .facts
        .genres
        .iter()
        .filter(|g| taste.genre(g) >= 0.25)
        .filter_map(|g| {
            let of: Vec<&&Evidence> = watched
                .iter()
                .filter(|e| kind_of(&e.kind) == kind_of(&c.meta.kind) && e.facts.genres.contains(g))
                .collect();
            // Three out of a hundred are an accident, not a habit.
            (of.len() >= 3 && of.len() * 10 >= watched.len()).then_some((g, of))
        })
        .max_by(|a, b| {
            let pull = |g: &str| taste.genre(g);
            pull(a.0).total_cmp(&pull(b.0)).then_with(|| b.0.cmp(a.0))
        });
    if let Some((genre, of)) = genre {
        return Some(Reason::Genre {
            genre: genre.clone(),
            kind: kind_of(&c.meta.kind).to_owned(),
            decade: None,
            finished: of.iter().all(|e| e.how == How::Finished),
            count: of.len(),
        });
    }
    let origin = c.facts.origin.as_deref().filter(|o| *o != "en")?;
    let count = watched
        .iter()
        .filter(|e| e.facts.origin.as_deref() == Some(origin))
        .count();
    (count >= 3 && taste.origin(origin) > 0.45).then(|| Reason::Origin {
        language: origin.to_owned(),
        count,
    })
}

/// The last titles the profile watched, the latest first.
fn lately(evidence: &[Evidence]) -> Vec<&Evidence> {
    let mut all: Vec<&Evidence> = evidence
        .iter()
        .filter(|e| e.at.is_some() && !e.facts.genres.is_empty())
        .filter(|e| e.how.watched() || e.how == How::Started)
        .collect();
    all.sort_by(|a, b| b.at.cmp(&a.at).then_with(|| a.id.cmp(&b.id)));
    all.truncate(LATELY);
    all
}

impl Table<'_> {
    /// Out already, new to the profile, not turned down: the candidates, each scored once.
    fn scored(&self, ask: &Ask) -> Vec<Scored<'_>> {
        let (liked, refused) = suggest::compared(self.evidence);
        let mut seen = HashSet::new();
        self.candidates
            .iter()
            .filter(|c| c.facts.year.is_none_or(|y| y <= self.this_year))
            .filter(|c| !self.known.has(&c.meta, c.facts.year) && seen.insert(&c.meta.id))
            .map(|c| suggest::score(c, self.taste, self.evidence, &liked, &refused))
            .filter(|s| s.score > FLOOR || ask.mood.is_some())
            .collect()
    }

    /// The saved titles, scored the same way.
    fn saved(&self) -> Vec<(Scored<'_>, Option<i64>)> {
        let (liked, refused) = suggest::compared(self.evidence);
        self.saved
            .iter()
            .filter(|s| s.title.facts.year.is_none_or(|y| y <= self.this_year))
            .map(|s| {
                let score = suggest::score(&s.title, self.taste, self.evidence, &liked, &refused);
                (score, s.at)
            })
            .collect()
    }

    /// What was left half way and not dropped.
    fn open(&self) -> impl Iterator<Item = &Open> {
        self.open.iter().filter(|o| {
            let said = self.evidence.iter().find(|e| e.id == o.title.meta.id);
            !said.is_some_and(|e| matches!(e.how, How::Left | How::Refused))
        })
    }
}

/// The answers for tonight, in the order they are shown: one of each [`Place`] first (three fit
/// on the screen), then the ones that take their place when the person turns one down.
pub fn picks(table: &Table<'_>, ask: &Ask) -> Vec<Pick> {
    let scored = table.scored(ask);
    let mut fits: Vec<Fit<'_, '_>> = scored
        .iter()
        .filter_map(|s| {
            let value = ask.value(s)?;
            Some(Fit { s, value })
        })
        .collect();
    fits.sort_by(|a, b| b.value.total_cmp(&a.value));

    let told = |s: &Scored<'_>| -> (Reason, Vec<String>) {
        suggest::reason_for(s, table.taste, table.evidence)
            .or_else(|| Some((habit(s.c, table.taste, table.evidence)?, Vec::new())))
            .unwrap_or((Reason::Popular, Vec::new()))
    };
    let pick = |place: Place, s: &Scored<'_>, (reason, shares): (Reason, Vec<String>)| Pick {
        place,
        meta: s.c.meta.clone(),
        reason,
        shares,
        minutes: length(&s.c.meta.kind, &s.c.facts),
    };

    // The best ones, never several alike in a row. One there is something to say about, with
    // artwork, goes before one about as good without.
    let best: Vec<(&Scored<'_>, f64)> = fits
        .iter()
        .take(60)
        .map(|f| {
            let reason = if told(f.s).0 == Reason::Popular {
                0.0
            } else {
                0.35
            };
            let art = if f.s.c.meta.background.is_some() {
                0.15
            } else {
                0.0
            };
            (f.s, f.value + reason + art)
        })
        .collect();
    let best = suggest::varied(best, 1 + MAX_MORE + MAX_OF_A_KIND);

    let recent = lately(table.evidence);
    let unlike: Vec<(&Scored<'_>, f64)> = if recent.len() < 2 {
        // One title isn't "lately".
        Vec::new()
    } else {
        fits.iter()
            .filter(|f| good(f.s.c))
            .filter_map(|f| {
                let like = recent
                    .iter()
                    .map(|e| alike(&e.facts, &f.s.c.facts))
                    .fold(0.0, f64::max);
                // The taste's own pull counts half: it is what it is unlike.
                let value = f.value - 0.5 * f.s.score + acclaim(&f.s.c.meta) - like;
                (like <= UNLIKE && !f.s.c.facts.genres.is_empty()).then_some((f.s, value))
            })
            .collect()
    };
    // Not the safe bet itself, which may well be one of them.
    let safe = best.first().map(|s| s.c.meta.id.as_str());
    let unlike = unlike
        .into_iter()
        .filter(|(s, _)| Some(s.c.meta.id.as_str()) != safe)
        .collect();
    let names: Vec<Named> = recent
        .iter()
        .take(2)
        .map(|e| Named {
            id: e.id.clone(),
            kind: e.kind.clone(),
            name: e.name.clone(),
        })
        .collect();
    let different: Vec<Pick> = suggest::varied(unlike, MAX_OF_A_KIND)
        .into_iter()
        .map(|s| {
            let reason = Reason::Unlike {
                titles: names.clone(),
            };
            pick(Place::Different, s, (reason, Vec::new()))
        })
        .collect();

    let saved = table.saved();
    let mut waiting: Vec<(&Scored<'_>, Option<i64>, f64)> = saved
        .iter()
        .filter_map(|(s, at)| Some((s, *at, ask.value(s)?)))
        .collect();
    waiting.sort_by(|a, b| {
        b.2.total_cmp(&a.2)
            .then_with(|| a.0.c.meta.id.cmp(&b.0.c.meta.id))
    });
    let waiting: Vec<Pick> = waiting
        .into_iter()
        .take(MAX_OF_A_KIND)
        .map(|(s, at, _)| pick(Place::Saved, s, (Reason::Saved { at }, Vec::new())))
        .collect();

    let open: Vec<Pick> = table
        .open()
        // The last minutes of something aren't an evening.
        .filter(|o| o.left.is_none_or(|m| m >= CREDITS))
        .filter_map(|o| {
            let c = &o.title;
            let minutes = o.left.or_else(|| length(&c.meta.kind, &c.facts));
            // One more episode, or the end of this one: what was asked is only whether it fits.
            ask.time(minutes, false)?;
            ask.mood(&c.facts)?;
            Some(Pick {
                place: Place::Unfinished,
                meta: c.meta.clone(),
                reason: match o.left {
                    Some(minutes) => Reason::Unfinished { minutes },
                    None => Reason::Next,
                },
                shares: Vec::new(),
                minutes,
            })
        })
        .take(MAX_OF_A_KIND)
        .collect();

    let mut used: HashSet<String> = HashSet::new();
    let mut ranked = best.into_iter().map(|s| (s, told(s)));
    let safe = ranked.next().map(|(s, why)| pick(Place::Safe, s, why));
    let more = ranked.map(|(s, why)| pick(Place::More, s, why));
    let mut places: Vec<std::vec::IntoIter<Pick>> =
        [safe.into_iter().collect(), open, waiting, different]
            .into_iter()
            .map(Vec::into_iter)
            .collect();
    let mut out: Vec<Pick> = Vec::new();
    // One of each, then the next best ones, then the others of each.
    let first: Vec<Pick> = places.iter_mut().filter_map(Iterator::next).collect();
    let rest: Vec<Pick> = places.into_iter().flatten().collect();
    // A title already in another place doesn't count towards how many more there are.
    let shown: HashSet<String> = first
        .iter()
        .chain(&rest)
        .map(|p| p.meta.id.clone())
        .collect();
    let more = more
        .filter(|p| !shown.contains(&p.meta.id))
        .take(MAX_MORE)
        .collect::<Vec<_>>();
    for p in first.into_iter().chain(more).chain(rest) {
        if used.insert(p.meta.id.clone()) {
            out.push(p);
        }
    }
    out
}

/// How likely a title of unknown length is to fit, to read first the pages that may answer.
fn odds(kind: &str, facts: &Facts, limit: u32) -> f64 {
    let short = ["Animation", "Family", "Comedy", "Horror", "Documentary"]
        .iter()
        .any(|g| facts.genres.iter().any(|x| x == g));
    match (is_series(kind), limit) {
        (true, 60..) => 1.0,
        (true, _) => {
            if short {
                0.9
            } else {
                0.6
            }
        }
        (false, 120..) => {
            if short {
                0.75
            } else {
                0.5
            }
        }
        (false, 90..) => {
            if short {
                0.4
            } else {
                0.12
            }
        }
        (false, _) => 0.03,
    }
}

/// The titles whose page would say whether they answer, best first, at most `max`: how long one
/// is when there is a limit, and what one nobody described is like. `asked`: read before,
/// whatever came of it.
pub fn unread(
    table: &Table<'_>,
    ask: &Ask,
    asked: impl Fn(&str) -> bool,
    max: usize,
) -> Vec<(String, String)> {
    let missing = |c: &Candidate| {
        let nameless = c.facts.genres.is_empty();
        let long = length(&c.meta.kind, &c.facts);
        // One nobody described may still have the mood.
        (nameless || ask.mood(&c.facts).is_some())
            && (long.is_none() && ask.minutes.is_some() || nameless && ask.mood.is_some())
            && !asked(&c.meta.id)
    };
    let value = |s: &Scored<'_>| {
        let c = s.c;
        let odds = ask.minutes.map_or(1.0, |l| odds(&c.meta.kind, &c.facts, l));
        s.score + 0.4 * ask.mood(&c.facts).unwrap_or(0.0) + acclaim(&c.meta) + 0.5 * odds.ln()
    };
    let best = |scored: &mut dyn Iterator<Item = &Scored<'_>>, most: usize| {
        let mut all: Vec<(f64, &str, &str)> = scored
            .filter(|s| missing(s.c))
            .map(|s| (value(s), s.c.meta.kind.as_str(), s.c.meta.id.as_str()))
            .collect();
        all.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.2.cmp(b.2)));
        all.into_iter()
            .take(most)
            .map(|(_, kind, id)| (kind.to_owned(), id.to_owned()))
            .collect::<Vec<_>>()
    };
    let (saved, scored) = (table.saved(), table.scored(ask));
    // Few are saved, and each may be the answer: they get a third of the questions.
    let mut out = best(&mut saved.iter().map(|(s, _)| s), max.div_ceil(3));
    out.extend(best(&mut scored.iter(), max - out.len()));
    out
}

#[cfg(test)]
mod tests;
