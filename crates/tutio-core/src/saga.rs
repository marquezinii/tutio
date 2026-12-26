//! A saga: the films that tell one story, in the order they came out, which ones a profile has
//! seen and which one comes next (R-DESC-12). Only the rules, pure: TMDB says which films they are
//! (`tmdb_service`'s `saga` asks it).

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::clock::date_secs;
use crate::tmdb::Listed;
use crate::types::MetaPreview;

/// The saga a film is part of, as a profile may see it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Saga {
    /// TMDB's name for it, in the app's language when it has one.
    pub name: String,
    /// Its films in order: two or more, all of them out.
    pub parts: Vec<MetaPreview>,
    /// The film it was asked about, by its id in `parts`; `None` when it isn't there (not out yet).
    pub current: Option<String>,
    /// The ids in `parts` the profile has seen.
    pub seen: Vec<String>,
    /// The one to watch next ([`next_of`]).
    pub next: Option<String>,
}

impl Saga {
    /// `parts` in order, the ones the profile may open. `None` with fewer than two different
    /// films: one alone is no saga.
    pub fn new(
        name: String,
        mut parts: Vec<MetaPreview>,
        current: Option<String>,
        seen: &HashSet<String>,
    ) -> Option<Self> {
        // Two of TMDB's films can have one IMDb id: the same page twice.
        let mut ids = HashSet::new();
        parts.retain(|p| ids.insert(p.id.clone()));
        if parts.len() < 2 {
            return None;
        }
        let order: Vec<&str> = parts.iter().map(|p| p.id.as_str()).collect();
        let current = current.filter(|c| ids.contains(c));
        let next = next_of(&order, current.as_deref(), seen).map(str::to_owned);
        let seen = order.iter().filter(|id| seen.contains(**id));
        let seen = seen.map(|id| (*id).to_owned()).collect();
        Some(Self {
            name,
            current,
            seen,
            next,
            parts,
        })
    }
}

/// A collection's films that are out by `now` (Unix seconds), in the order they came out; on the
/// same day, by TMDB's number. One without a date is only announced.
pub fn in_order(films: Vec<Listed>, now: i64) -> Vec<Listed> {
    let mut out: Vec<(i64, Listed)> = films
        .into_iter()
        .filter_map(|f| Some((date_secs(f.released()?)?, f)))
        .filter(|(released, _)| *released <= now)
        .collect();
    out.sort_by_key(|(released, f)| (*released, f.id));
    out.into_iter().map(|(_, f)| f).collect()
}

/// The film to watch after `current`: the first unseen one that follows it, else the first unseen
/// one it left behind. Never `current` itself; the first unseen of all when it isn't in `films`.
pub fn next_of<'a>(
    films: &[&'a str],
    current: Option<&str>,
    seen: &HashSet<String>,
) -> Option<&'a str> {
    let at = films.iter().position(|f| Some(*f) == current);
    let (before, after) = match at {
        Some(at) => (&films[..at], &films[at + 1..]),
        None => (&films[..0], films),
    };
    let mut order = after.iter().chain(before).copied();
    order.find(|f| !seen.contains(*f))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn film(id: u64, date: Option<&str>) -> Listed {
        Listed {
            id,
            title: Some(format!("Film {id}")),
            release_date: date.map(str::to_owned),
            ..Listed::default()
        }
    }

    /// 2026-12-24, midnight UTC.
    fn today() -> i64 {
        date_secs("2026-12-24").unwrap()
    }

    fn ordered(films: Vec<Listed>) -> Vec<u64> {
        in_order(films, today()).iter().map(|f| f.id).collect()
    }

    fn marks(ids: &[&str]) -> HashSet<String> {
        ids.iter().map(|id| (*id).to_owned()).collect()
    }

    /// TMDB lists a collection in no order of its own.
    #[test]
    fn films_go_by_the_day_they_came_out() {
        let films = vec![
            film(3, Some("1997-12-12")),
            film(1, Some("1990-11-16")),
            film(2, Some("1992-11-19")),
        ];
        assert_eq!(ordered(films), [1, 2, 3]);
        // The same day (two parts shown together): TMDB's number, so the order never changes.
        let films = vec![film(9, Some("2003-01-01")), film(4, Some("2003-01-01"))];
        assert_eq!(ordered(films), [4, 9]);
    }

    /// Announced films are left out, dated or not; one that comes out today is there.
    #[test]
    fn only_films_that_are_out() {
        let films = vec![
            film(1, Some("2020-01-01")),
            film(2, None),
            film(3, Some("")),
            film(4, Some("2026-12-24")),
            film(5, Some("2026-12-25")),
            film(6, Some("2027")),
        ];
        assert_eq!(ordered(films), [1, 4]);
    }

    #[test]
    fn the_next_one_follows_the_film_on_screen() {
        let films = ["a", "b", "c", "d"];
        let next = |current, seen: &[&str]| next_of(&films, Some(current), &marks(seen));
        assert_eq!(next("a", &[]), Some("b"));
        assert_eq!(next("b", &["a", "b"]), Some("c"));
        // One seen out of order is passed over.
        assert_eq!(next("b", &["b", "c"]), Some("d"));
        // Nothing left ahead: the first one left behind.
        assert_eq!(next("d", &["a", "d"]), Some("b"));
        assert_eq!(next("c", &["d"]), Some("a"));
        // The film on screen is never its own next.
        assert_eq!(next("c", &["a", "b", "d"]), None);
        assert_eq!(next("a", &["a", "b", "c", "d"]), None);
    }

    /// The page of a film that isn't out yet: catching up starts at the beginning.
    #[test]
    fn without_the_film_on_screen_the_first_unseen_one_is_next() {
        let films = ["a", "b", "c"];
        assert_eq!(next_of(&films, None, &marks(&["a"])), Some("b"));
        assert_eq!(next_of(&films, Some("x"), &marks(&[])), Some("a"));
        assert_eq!(next_of(&[], Some("x"), &marks(&[])), None);
    }

    fn part(id: &str) -> MetaPreview {
        film(1, None).preview("movie", id).unwrap()
    }

    fn saga(ids: &[&str], current: &str, seen: &[&str]) -> Option<Saga> {
        let parts = ids.iter().map(|id| part(id)).collect();
        Saga::new("Saga".into(), parts, Some(current.into()), &marks(seen))
    }

    #[test]
    fn a_film_alone_is_no_saga() {
        assert_eq!(saga(&[], "a", &[]), None);
        assert_eq!(saga(&["a"], "a", &[]), None);
        // Nor the same film twice.
        assert_eq!(saga(&["a", "a"], "a", &[]), None);
        let two = saga(&["a", "b", "a"], "a", &[]).unwrap();
        let ids: Vec<&str> = two.parts.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["a", "b"]);
    }

    /// Marks on other titles, and a film that isn't in it, say nothing here.
    #[test]
    fn it_only_speaks_of_its_own_films() {
        let s = saga(&["a", "b", "c"], "b", &["c", "a", "elsewhere"]).unwrap();
        assert_eq!(s.current.as_deref(), Some("b"));
        assert_eq!(s.seen, ["a", "c"]);
        assert_eq!(s.next, None);
        let s = saga(&["a", "b"], "elsewhere", &[]).unwrap();
        assert_eq!(s.current, None);
        assert_eq!(s.next.as_deref(), Some("a"));
    }
}
