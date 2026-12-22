//! The people of the evaluation: what each one really likes (known to the test, never to the
//! code under test) and what they did in Tutio because of it.

use tutio_core::taste::{Opinion, Reached, TitleHistory};

use crate::catalogue::Title;

pub const NOW: i64 = 1_800_000_000;
const DAY: i64 = 24 * 3600;

pub struct Person {
    pub name: &'static str,
    /// How likely they are to like a title, 0 to 1.
    pub likes: fn(&Title) -> f64,
    /// Titles they liked that are in their history.
    pub watched: usize,
    /// Popular titles they sat through with somebody else and would not pick.
    pub company: usize,
    /// Titles they don't like that they tried and left.
    pub dropped: usize,
    pub extra: fn(&Drawn, &[Title]) -> Vec<TitleHistory>,
}

/// One drawing of a person: the same rules, other titles.
pub struct Drawn {
    pub seed: u64,
}

impl Drawn {
    /// A number from 0 to 1 that depends only on the drawing and what it is about.
    pub fn chance(&self, about: &str) -> f64 {
        // FNV-1a, with a final mix: the same numbers on every machine.
        let mut h = 0xcbf2_9ce4_8422_2325 ^ self.seed.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        for b in about.bytes() {
            h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
        }
        h ^= h >> 33;
        h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
        h ^= h >> 33;
        (h % 1_000_000) as f64 / 1_000_000.0
    }

    pub fn likes(&self, person: &Person, title: &Title) -> bool {
        self.chance(&format!("like {} {}", person.name, title.id)) < (person.likes)(title)
    }

    /// `max` of `titles`, the popular ones more often (they come in popularity order).
    fn some<'a>(&self, what: &str, titles: Vec<&'a Title>, max: usize) -> Vec<&'a Title> {
        let n = titles.len().max(1) as f64;
        let mut ranked: Vec<(f64, &Title)> = titles
            .into_iter()
            .enumerate()
            .map(|(i, t)| {
                let known = 1.0 - 0.6 * i as f64 / n;
                (
                    self.chance(&format!("{what} {}", t.id)).powf(1.0 / known),
                    t,
                )
            })
            .collect();
        ranked.sort_by(|a, b| b.0.total_cmp(&a.0));
        ranked.into_iter().take(max).map(|(_, t)| t).collect()
    }

    pub fn history(&self, person: &Person, all: &[Title]) -> Vec<TitleHistory> {
        let (liked, rest): (Vec<&Title>, Vec<&Title>) =
            all.iter().partition(|t| self.likes(person, t));
        let mut out: Vec<TitleHistory> = Vec::new();
        for (i, t) in self
            .some("watched", liked, person.watched)
            .into_iter()
            .enumerate()
        {
            let at = NOW - DAY * (2 + 11 * i as i64);
            out.push(finished(t, at, 4 + (self.chance(&t.id) * 20.0) as i64));
        }
        let popular: Vec<&Title> = rest.iter().take(150).copied().collect();
        for (i, t) in self
            .some("company", popular, person.company)
            .into_iter()
            .enumerate()
        {
            out.push(finished(t, NOW - DAY * (9 + 23 * i as i64), 3));
        }
        let strangers: Vec<&Title> = rest
            .into_iter()
            .filter(|t| !out.iter().any(|h| h.id == t.id))
            .collect();
        for (i, t) in self
            .some("dropped", strangers, person.dropped)
            .into_iter()
            .enumerate()
        {
            out.push(dropped(t, NOW - DAY * (30 + 17 * i as i64)));
        }
        for h in (person.extra)(self, all) {
            if !out.iter().any(|o| o.id == h.id) {
                out.push(h);
            }
        }
        out
    }
}

fn blank(t: &Title) -> TitleHistory {
    TitleHistory {
        id: t.id.clone(),
        kind: t.kind.clone(),
        name: t.name.clone(),
        ..TitleHistory::default()
    }
}

/// Watched to the end here: a film, or `episodes` of a series.
fn finished(t: &Title, at: i64, episodes: i64) -> TitleHistory {
    let mut h = blank(t);
    if t.kind == "movie" {
        h.seen.push((t.id.clone(), at));
    } else {
        for e in 0..episodes {
            let done = at - (episodes - 1 - e) * DAY;
            h.seen.push((format!("{}:1:{}", t.id, e + 1), done));
        }
    }
    let last = h.seen.last().expect("something watched").0.clone();
    h.reached.push(Reached {
        video: last,
        share: Some(0.97),
        at,
    });
    h
}

/// Tried for a few minutes and left.
fn dropped(t: &Title, at: i64) -> TitleHistory {
    let mut h = blank(t);
    let video = if t.kind == "movie" {
        t.id.clone()
    } else {
        format!("{}:1:1", t.id)
    };
    h.reached.push(Reached {
        video,
        share: Some(0.06),
        at,
    });
    h
}

/// Marked as seen, by an import or by hand.
fn marked(t: &Title, at: i64) -> TitleHistory {
    let mut h = blank(t);
    h.seen.push((t.id.clone(), at));
    h
}

fn nothing(_: &Drawn, _: &[Title]) -> Vec<TitleHistory> {
    Vec::new()
}

fn first(all: &[Title], keep: impl Fn(&Title) -> bool, max: usize) -> Vec<&Title> {
    all.iter().filter(|t| keep(t)).take(max).collect()
}

pub fn people() -> Vec<Person> {
    vec![
        Person {
            name: "Horror fan",
            likes: |t| match () {
                () if t.has("Horror") && !t.has("Comedy") => 0.8,
                () if t.has("Horror") => 0.5,
                () if t.has("Thriller") && t.has("Mystery") => 0.4,
                () => 0.03,
            },
            watched: 24,
            company: 3,
            dropped: 4,
            extra: nothing,
        },
        Person {
            name: "Family with children",
            likes: |t| match () {
                () if t.has("Horror") => 0.0,
                () if t.has("Family") => 0.85,
                () if t.has("Animation") && t.has("Adventure") => 0.7,
                () if t.kind == "series" && t.has("Crime") && t.year >= 2005 => 0.4,
                () => 0.02,
            },
            watched: 28,
            company: 3,
            dropped: 3,
            extra: nothing,
        },
        Person {
            // Whatever Tom Hanks is in, and not much else.
            name: "Follows one actor",
            likes: |t| match () {
                () if t.cast.iter().any(|p| p == "Tom Hanks") => 0.95,
                () if t.kind == "movie" && t.has("Biography") && t.has("Drama") => 0.3,
                () => 0.04,
            },
            watched: 14,
            company: 2,
            dropped: 2,
            extra: |_, all| {
                first(all, |t| t.cast.iter().any(|p| p == "Tom Hanks"), 4)
                    .into_iter()
                    .enumerate()
                    .map(|(i, t)| finished(t, NOW - DAY * (6 + 30 * i as i64), 1))
                    .collect()
            },
        },
        Person {
            name: "Mixed taste",
            likes: |t| match () {
                () if t.kind == "movie" && t.has("Sci-Fi") && t.year >= 1995 => 0.7,
                () if t.kind == "series" && t.country == "South Korea" => 0.8,
                () if t.has("Comedy") && (1985..2005).contains(&t.year) => 0.6,
                () => 0.04,
            },
            watched: 30,
            company: 4,
            dropped: 4,
            extra: nothing,
        },
        Person {
            // Years of comedies and romances came from Trakt last week, all at once; since
            // then, crime.
            name: "Imported history",
            likes: |t| match () {
                () if t.has("Crime") && t.kind == "series" => 0.75,
                () if t.has("Crime") && t.has("Mystery") => 0.65,
                () if t.has("Comedy") && t.year < 2012 => 0.35,
                () => 0.03,
            },
            watched: 12,
            company: 0,
            dropped: 2,
            extra: |drawn, all| {
                all.iter()
                    .filter(|t| t.has("Comedy") && t.year < 2012)
                    .filter(|t| drawn.chance(&format!("import {}", t.id)) < 0.6)
                    .take(160)
                    .enumerate()
                    .map(|(i, t)| marked(t, NOW - 7 * DAY + i as i64 % 40))
                    .collect()
            },
        },
        Person {
            name: "Drops everything romantic",
            likes: |t| match () {
                () if t.has("Romance") => 0.0,
                () if t.has("Comedy") && !t.has("Animation") => 0.6,
                () if t.has("Drama") && t.has("History") => 0.35,
                () => 0.06,
            },
            watched: 24,
            company: 0,
            dropped: 2,
            extra: |drawn, all| {
                all.iter()
                    .filter(|t| t.has("Romance") && t.has("Comedy"))
                    .filter(|t| drawn.chance(&format!("tried {}", t.id)) < 0.3)
                    .take(9)
                    .enumerate()
                    .map(|(i, t)| dropped(t, NOW - DAY * (25 + 12 * i as i64)))
                    .collect()
            },
        },
        Person {
            // 300 episodes of one sitcom in the background; what they choose is war and
            // history.
            name: "One long binge",
            likes: |t| match () {
                () if t.has("War") => 0.8,
                () if t.has("History") && t.has("Drama") => 0.65,
                () => 0.04,
            },
            watched: 14,
            company: 2,
            dropped: 2,
            extra: |_, all| {
                first(all, |t| t.has("Animation") && t.has("Comedy"), 1)
                    .into_iter()
                    .map(|t| finished(t, NOW - DAY, 300))
                    .collect()
            },
        },
        Person {
            // Four picks from the grid and nothing watched yet.
            name: "Just arrived",
            likes: |t| match () {
                () if t.has("Fantasy") && t.has("Adventure") => 0.8,
                () if t.has("Sci-Fi") && t.has("Adventure") => 0.6,
                () if t.has("Fantasy") => 0.45,
                () => 0.05,
            },
            watched: 0,
            company: 0,
            dropped: 0,
            extra: |drawn, all| {
                let fits: Vec<&Title> = all
                    .iter()
                    .filter(|t| t.has("Fantasy") && t.has("Adventure"))
                    .collect();
                drawn
                    .some("picked", fits, 4)
                    .into_iter()
                    .map(|t| TitleHistory {
                        opinion: Some((Opinion::Like, NOW - 60)),
                        ..blank(t)
                    })
                    .collect()
            },
        },
    ]
}
