//! What a search shows first (R-DESC-4): how well each title answers what was typed, which one
//! or two stand out as the top result, and the order of the add-ons' rows.
//!
//! Add-ons answer a search one catalog at a time and say nothing about how the catalogs compare
//! (Cinemeta sends a name, a year and an order), so "breaking bad" used to show loose films
//! above the series. Three signals decide, none of them the kind of title:
//!
//! - **the name**: the same as what was typed, opening with it, holding it ([`Fit`]). Accents,
//!   punctuation and a leading article never count against a title, nor does how it writes a
//!   number or an "and" ("gladiator 2" is Gladiator II); a typo is forgiven only when nothing
//!   matches what was typed;
//! - **the add-on's own order** in its row: it knows other names of a title ("la casa de papel"
//!   gives Money Heist first) and usually puts the best known first;
//! - **how well known it is** ([`Renown`], from TMDB), when that could be asked.
//!
//! Pure on purpose (no network, no database): `search` gathers the answers and asks TMDB.
//! `tests/search_eval` holds real answers with the title a person would expect first, and says
//! how well this does on searches it was not written with: change a number here only with that
//! test open.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use crate::aggregate::Outcome;
use crate::search::SearchRow;
use crate::tmdb::{Renown, media, same_name_key};
use crate::types::MetaPreview;

/// Points for the name, by [`Fit`].
const NAME: f64 = 40.0;
/// Points for the add-on's order, when TMDB said how well known the titles are.
const PLACE: f64 = 20.0;
/// Points for how well known a title is.
const FAME: f64 = 40.0;
/// Points for the add-on's order when it is all there is to go by.
const PLACE_ALONE: f64 = 45.0;
/// Points at most for a name close to what was typed so far ("breaking b" is nearly "Breaking
/// Bad"): enough to settle a draw, never more. Given in quarters: a few letters more or less in
/// a long name say nothing.
const NEARNESS: f64 = 2.0;

/// How well known a title is taken to be when TMDB answered for others but not for it: most
/// titles are little known.
const FAME_UNKNOWN: f64 = 0.2;
/// TMDB counts a series' popularity several times higher than a film's of the same reach (every
/// episode adds to it), so it is divided by this before comparing the two.
const SERIES_POPULARITY: f64 = 4.0;

/// Points a title needs to stand out as the top result, with and without TMDB's word.
const CONVINCING: f64 = 50.0;
const CONVINCING_ALONE: f64 = 55.0;
/// How well known a title has to be to stand out when the words typed are only somewhere in
/// its name ("potter").
const KNOWN_BY_A_WORD: f64 = 0.5;
/// A film and a series this close are both the answer (Fargo), with and without TMDB's word.
const TIE: f64 = 9.0;
const TIE_ALONE: f64 = 19.5;
/// Two namesakes this close in how well known they are count as equally known.
const EQUALLY_KNOWN: f64 = 0.1;
/// Without TMDB's word only this many of a row can stand out: a title the add-on puts further
/// down, whatever its name, is one it thinks little of.
const FIRST_OF_A_ROW: usize = 2;

/// Titles of each kind (films, the rest) TMDB is asked about: the ones that could end up first.
const ASK_PER_KIND: usize = 4;

/// How a title's name answers what was typed, from "not at all" up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Fit {
    /// Nothing in common: the add-on knows it by another name, or guessed.
    Unlike,
    /// Every word typed is in the name, not together.
    Scattered,
    /// What was typed is inside the name ("clone wars").
    Inside,
    /// Opens with it, once a typo is forgiven.
    OpensNearly,
    /// Known by another name: first in its row, and the next ones continue its own name.
    OtherName,
    /// Opens with it in the middle of a word (still typing).
    Typing,
    /// Opens with it ("Harry Potter and…"), or its subtitle does ("Star Wars: The Clone Wars").
    Opens,
    /// The same, once a typo is forgiven.
    SameNearly,
    /// The same but for a leading article.
    SameButArticle,
    Same,
}

impl Fit {
    fn points(self) -> f64 {
        NAME * match self {
            Fit::Unlike => 0.0,
            Fit::Scattered => 0.3,
            Fit::Inside => 0.45,
            Fit::OpensNearly => 0.5,
            Fit::OtherName | Fit::Typing => 0.55,
            Fit::Opens => 0.6,
            Fit::SameNearly => 0.9,
            Fit::SameButArticle => 0.96,
            Fit::Same => 1.0,
        }
    }

    /// The whole name was typed.
    fn whole(self) -> bool {
        self >= Fit::SameNearly
    }
}

/// Articles a title may open with, in the languages the app speaks and the common ones around
/// them: nobody types them reliably.
const ARTICLES: [&str; 21] = [
    "the", "a", "an", "o", "os", "as", "um", "uma", "el", "la", "los", "las", "un", "una", "le",
    "les", "une", "der", "die", "das", "il",
];

/// Words that only say a number follows: "The Godfather Part II" is typed "the godfather 2".
const PARTS: [&str; 12] = [
    "part", "parte", "partie", "teil", "chapter", "capitulo", "chapitre", "kapitel", "vol",
    "volume", "episode", "episodio",
];

/// Numbers as titles write them, from 1: the roman one, then the word in the app's languages.
const NUMBERS: [&[&str]; 10] = [
    &["i", "one", "um", "uno", "un", "eins"],
    &["ii", "two", "dois", "dos", "deux", "zwei"],
    &["iii", "three", "tres", "trois", "drei"],
    &["iv", "four", "quatro", "cuatro", "quatre", "vier"],
    &["v", "five", "cinco", "cinq", "funf"],
    &["vi", "six", "seis", "sechs"],
    &["vii", "seven", "sete", "siete", "sept", "sieben"],
    &["viii", "eight", "oito", "ocho", "huit", "acht"],
    &["ix", "nine", "nove", "nueve", "neuf", "neun"],
    &["x", "ten", "dez", "diez", "dix", "zehn"],
];

/// "And" in the app's languages ("&" is read as the English one).
const ANDS: [&str; 5] = ["and", "e", "y", "et", "und"];

/// The digits for a word that is a number: in roman from II on; right after a [`PARTS`] word also
/// a 1, or written out.
fn number(word: &str, after_part: bool) -> Option<String> {
    if word.bytes().all(|b| b.is_ascii_digit()) {
        return Some(word.to_owned());
    }
    let is_it = |names: &&[&str]| names[0] == word || (after_part && names.contains(&word));
    let n = NUMBERS.iter().position(is_it)? + 1;
    (n > 1 || after_part).then(|| n.to_string())
}

/// A name as it is compared: its words in lower case, without accents or punctuation.
#[derive(Debug, Clone, Default)]
struct Name {
    words: Vec<String>,
    /// Where its subtitle starts among the words ("Star Wars: | The Clone Wars").
    subtitle: Option<usize>,
}

fn words(text: &str) -> Vec<String> {
    text.replace('&', " and ")
        // Joined letters are typed apart.
        .replace(['æ', 'Æ'], "ae")
        .replace(['œ', 'Œ'], "oe")
        .replace(['ß', 'ẞ'], "ss")
        // Inside a word, not between two: "It's" is typed "its".
        .replace(['\'', '’'], "")
        .split(|c: char| !c.is_alphanumeric())
        .map(same_name_key)
        .filter(|w| !w.is_empty())
        .collect()
}

/// The words after a leading article (all of them when there is nothing else).
fn bare(words: &[String]) -> &[String] {
    match words.split_first() {
        Some((first, rest)) if !rest.is_empty() && ARTICLES.contains(&first.as_str()) => rest,
        _ => words,
    }
}

impl Name {
    fn new(name: &str) -> Self {
        let marks = [": ", " - ", " – "];
        let split = marks.iter().filter_map(|m| name.rfind(m)).max();
        Self {
            words: words(name),
            subtitle: split.map(|at| words(&name[..at]).len()),
        }
    }

    /// The one spelling the ways of writing a name come to: "Gladiator II" ends in "2", and so do
    /// "Dune: Part Two" and "Kill Bill: Vol. 2"; "e" between two words is "and". Compared besides
    /// the name itself, never instead: "american v" may be the start of "American Vandal". The
    /// subtitle is left to the name itself ("2" doesn't open "Dune: Part Two").
    fn respelled(&self) -> Name {
        let mut words: Vec<String> = Vec::with_capacity(self.words.len());
        for (i, word) in self.words.iter().enumerate() {
            // The first word is the name's own ("V for Vendetta", "Part of Me").
            let after_part = i > 1 && PARTS.contains(&self.words[i - 1].as_str());
            let number = (i > 0).then(|| number(word, after_part)).flatten();
            let between = i > 0 && i + 1 < self.words.len();
            if number.is_some() && after_part {
                words.pop();
            }
            words.push(match number {
                Some(n) => n,
                None if between && ANDS.contains(&word.as_str()) => "and".to_owned(),
                None => word.clone(),
            });
        }
        Name {
            words,
            subtitle: None,
        }
    }

    fn bare(&self) -> &[String] {
        bare(&self.words)
    }

    /// Without spaces, so "spiderman" is "Spider-Man" and "mash" is "M*A*S*H".
    fn joined(words: &[String]) -> String {
        words.concat()
    }

    fn fit(&self, typed: &Name) -> Fit {
        let whole = Self::joined(&self.words);
        let (typed_whole, typed_bare) = (Self::joined(&typed.words), Self::joined(typed.bare()));
        if whole.is_empty() || typed_whole.is_empty() {
            return Fit::Unlike;
        }
        if whole == typed_whole {
            return Fit::Same;
        }
        if Self::joined(self.bare()) == typed_bare {
            return Fit::SameButArticle;
        }
        let subtitle = self.subtitle.map_or(&[][..], |at| &self.words[at..]);
        let opens = [
            (&self.words[..], &typed_whole),
            (self.bare(), &typed_bare),
            (bare(subtitle), &typed_bare),
        ]
        .into_iter()
        .filter(|(name, typed)| Self::joined(name).starts_with(typed.as_str()))
        .map(|(name, typed)| {
            // It ends where one of the name's words does.
            let mut end = 0;
            let at_word = name.iter().any(|w| {
                end += w.len();
                end == typed.len()
            });
            if at_word { Fit::Opens } else { Fit::Typing }
        })
        .max();
        if let Some(fit) = opens {
            return fit;
        }
        let typed = typed.bare();
        // The last word may still be half typed.
        let (last, done) = typed.split_last().expect("not empty");
        let together = |at: &[String]| {
            at.len() == typed.len() && at[..done.len()] == *done && at[done.len()].starts_with(last)
        };
        if self.words.windows(typed.len()).any(together) {
            return Fit::Inside;
        }
        let here = |w: &String| self.words.contains(w);
        if typed.len() > 1
            && done.iter().all(here)
            && self.words.iter().any(|w| w.starts_with(last.as_str()))
        {
            return Fit::Scattered;
        }
        Fit::Unlike
    }

    /// [`Self::fit`] in the second spelling, which `typed` already is in. A number is typed whole:
    /// "saw 1" is not the start of "Saw X".
    fn fit_respelled(&self, typed: &Name) -> Fit {
        let fit = self.respelled().fit(typed);
        let number = |w: &String| w.ends_with(|c: char| c.is_ascii_digit());
        if fit == Fit::Typing && typed.words.last().is_some_and(number) {
            return Fit::Unlike;
        }
        fit
    }

    /// The fit once a slip or two of the keyboard is forgiven (none in a short word: "dark" and
    /// "bark" are two names).
    fn fit_with_typos(&self, typed: &Name) -> Fit {
        let (name, typed) = (Self::joined(self.bare()), Self::joined(typed.bare()));
        let (name, typed): (Vec<char>, Vec<char>) =
            (name.chars().collect(), typed.chars().collect());
        let slips = match typed.len() {
            0..5 => return Fit::Unlike,
            5..9 => 1,
            _ => 2,
        };
        // Distances from what was typed to every opening of the name; the last is the whole.
        let to_openings = distances(&typed, &name);
        if to_openings.last().is_some_and(|d| *d <= slips) {
            Fit::SameNearly
        } else if to_openings.iter().any(|d| *d <= slips) {
            Fit::OpensNearly
        } else {
            Fit::Unlike
        }
    }

    /// Whether `other` continues this name or shares its opening ("Money Heist" and "Money
    /// Heist: Korea"): two real words in common, or all of the shorter one.
    fn same_family(&self, other: &Name) -> bool {
        let (a, b) = (self.bare(), other.bare());
        let common = a.iter().zip(b).take_while(|(x, y)| x == y).count();
        let real = |words: &[String]| words.iter().filter(|w| w.chars().count() >= 4).count();
        real(&a[..common]) >= 2 || (common == a.len().min(b.len()) && real(&a[..common]) >= 1)
    }
}

/// Edit distances (a swap of two neighbours counts as one slip) from `a` to every opening of
/// `b`, from the empty one to all of it.
fn distances(a: &[char], b: &[char]) -> Vec<usize> {
    let mut before: Vec<usize> = Vec::new();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut next = Vec::with_capacity(b.len() + 1);
        next.push(i);
        for j in 1..=b.len() {
            let change = row[j - 1] + usize::from(a[i - 1] != b[j - 1]);
            let mut best = change.min(row[j] + 1).min(next[j - 1] + 1);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                best = best.min(before[j - 2] + 1);
            }
            next.push(best);
        }
        before = std::mem::replace(&mut row, next);
    }
    row
}

/// A title as TMDB is asked about it and answers: its kind and the add-on's id.
pub type TitleKey = (String, String);

/// What TMDB said about the titles it was asked for.
pub type Known = HashMap<TitleKey, Renown>;

fn key(m: &MetaPreview) -> TitleKey {
    (m.kind.clone(), m.id.clone())
}

fn is_film(m: &MetaPreview) -> bool {
    m.kind == "movie"
}

/// The first year of a release line ("2008–2013", "2014-").
fn year(m: &MetaPreview) -> Option<u16> {
    m.release_info.as_deref()?.get(..4)?.parse().ok()
}

/// The same title from two add-ons: the same id, or the same name and year. A film and a series
/// never are; other kinds can be (an anime catalog and Cinemeta's series).
fn same_title(a: &MetaPreview, b: &MetaPreview) -> bool {
    if is_film(a) != is_film(b) {
        return false;
    }
    a.id == b.id || {
        let (x, y) = (Name::new(&a.name), Name::new(&b.name));
        let years_agree = match (year(a), year(b)) {
            // Add-ons differ by a year on premieres around New Year.
            (Some(p), Some(q)) => p.abs_diff(q) <= 1,
            _ => a.kind == b.kind,
        };
        years_agree && !x.words.is_empty() && Name::joined(x.bare()) == Name::joined(y.bare())
    }
}

/// One title of one row, measured against what was typed.
#[derive(Debug, Clone, Copy)]
struct Entry<'a> {
    row: usize,
    /// Its place in the row, from 0.
    at: usize,
    meta: &'a MetaPreview,
    fit: Fit,
    fame: Option<f64>,
    score: f64,
}

fn titles(row: &SearchRow) -> &[MetaPreview] {
    match &row.result.outcome {
        Outcome::Ok { data } => data,
        Outcome::Err { .. } => &[],
    }
}

fn fame(m: &MetaPreview, r: &Renown) -> f64 {
    let popularity = if is_film(m) {
        r.popularity
    } else {
        r.popularity / SERIES_POPULARITY
    };
    // 1 → 0.15, 10 → 0.52, 100 → 1: what matters is how many times better known, not by how much.
    ((1.0 + popularity.max(0.0)).log10() / 2.0).min(1.0)
}

/// Every title of every row with its score, in the rows' order.
fn measure<'a>(query: &str, rows: &'a [SearchRow], known: &Known) -> Vec<Entry<'a>> {
    let typed = Name::new(query);
    let typed_respelled = typed.respelled();
    let typed_len = Name::joined(typed.bare()).chars().count() as f64;
    // Whether some name opens with what was typed: as it is written, in either spelling, and
    // whether one is just that once respelled.
    let (mut as_written, mut opened, mut once_respelled) = (false, false, false);
    let mut entries: Vec<Entry> = Vec::new();
    let mut lengths: Vec<f64> = Vec::new();
    let mut names: Vec<Vec<Name>> = Vec::new();
    for (row, r) in rows.iter().enumerate() {
        for (at, meta) in titles(r).iter().enumerate() {
            let renown = known.get(&key(meta));
            let all: Vec<Name> = std::iter::once(meta.name.as_str())
                .chain(
                    renown
                        .into_iter()
                        .flat_map(|r| r.names.iter().map(String::as_str)),
                )
                .map(Name::new)
                .collect();
            let (fit, best) = all
                .iter()
                .map(|n| (n.fit(&typed), n))
                // Among equals the first: the add-on's own name.
                .rev()
                .max_by_key(|(fit, _)| *fit)
                .expect("a title has a name");
            let respelled = all.iter().map(|n| n.fit_respelled(&typed_respelled));
            let respelled = respelled.max().unwrap_or(Fit::Unlike);
            as_written |= fit >= Fit::Typing;
            opened |= fit.max(respelled) >= Fit::Typing;
            once_respelled |= respelled.whole();
            lengths.push(Name::joined(best.bare()).chars().count().max(1) as f64);
            entries.push(Entry {
                row,
                at,
                meta,
                fit: fit.max(respelled),
                fame: renown.map(|r| fame(meta, r)),
                score: 0.0,
            });
            names.push(all);
        }
    }
    // Something matches as typed: no typo to forgive ("ghost" is not a slip for "Ghosts").
    if entries.iter().all(|e| e.fit < Fit::Inside) {
        for (e, names) in entries.iter_mut().zip(&names) {
            let forgiven = names.iter().map(|n| n.fit_with_typos(&typed)).max();
            e.fit = e.fit.max(forgiven.unwrap_or(Fit::Unlike));
        }
    }
    let typed_whole = Name::joined(typed_respelled.bare());
    // What was typed before its number: the "star wars" of "star wars 3".
    let is_number = |w: &String| w.bytes().all(|b| b.is_ascii_digit());
    let at = typed_respelled.words.iter().skip(1).position(is_number);
    let saga = at.map(|at| Name::joined(bare(&typed_respelled.words[..=at])));
    for i in 0..entries.len() {
        if entries[i].at > 0 || entries[i].fit != Fit::Unlike {
            continue;
        }
        // The sequel that was typed is there: the first film, whose name the others continue, is
        // no other name of it. When a title is written as typed that is only sure of the names
        // the typed one goes on from ("rocky iv" from "Rocky") and of the other parts ("Star
        // Wars: Episode IV" for "star wars 3"): another film is called "Cidade de Deus" too, and
        // City of God still is what most people mean by it.
        let same_saga = names[i].iter().any(|n| {
            let name = Name::joined(n.respelled().bare());
            !name.is_empty()
                && (typed_whole.starts_with(&name)
                    || saga.as_ref().is_some_and(|s| name.starts_with(s)))
        });
        if (opened && same_saga) || (once_respelled && !as_written) {
            continue;
        }
        let next = (i + 1..entries.len()).take(2);
        let continued = next
            .filter(|j| entries[*j].row == entries[i].row)
            .any(|j| names[i][0].same_family(&names[j][0]));
        if continued {
            entries[i].fit = Fit::OtherName;
        }
    }
    let measured = !known.is_empty();
    for (e, length) in entries.iter_mut().zip(lengths) {
        let place = 1.0 / (1.0 + 0.7 * e.at as f64);
        let nearness = if e.fit >= Fit::Typing {
            ((typed_len / length).min(1.0) * 4.0).floor() / 4.0 * NEARNESS
        } else {
            0.0
        };
        e.score = e.fit.points()
            + nearness
            + if measured {
                place * PLACE + e.fame.unwrap_or(FAME_UNKNOWN) * FAME
            } else {
                place * PLACE_ALONE
            };
    }
    entries
}

/// Best first; equal scores keep the rows' order, which is the person's.
fn best_first(a: &Entry, b: &Entry) -> Ordering {
    b.score
        .total_cmp(&a.score)
        .then(a.row.cmp(&b.row))
        .then(a.at.cmp(&b.at))
}

/// The titles worth asking TMDB about: of each kind, the few that could end up first.
pub fn worth_asking(query: &str, rows: &[SearchRow]) -> Vec<MetaPreview> {
    let mut entries = measure(query, rows, &Known::new());
    entries.retain(|e| media(&e.meta.kind).is_some());
    entries.sort_by(best_first);
    let mut seen = HashSet::new();
    let (mut films, mut others) = (0, 0);
    entries
        .into_iter()
        .filter(|e| seen.insert(key(e.meta)))
        .filter(|e| {
            let n = if is_film(e.meta) {
                &mut films
            } else {
                &mut others
            };
            *n += 1;
            *n <= ASK_PER_KIND
        })
        .map(|e| e.meta.clone())
        .collect()
}

/// The titles that stand out: none when nothing convinces, two when a film and a series answer
/// equally well.
fn stand_out<'a>(query: &str, entries: &[Entry<'a>], measured: bool) -> Vec<Entry<'a>> {
    let several_words = Name::new(query).words.len() > 1;
    let convincing = |e: &&Entry| {
        let enough = if measured {
            CONVINCING
        } else {
            CONVINCING_ALONE
        };
        let by_name = match e.fit {
            Fit::Unlike => false,
            Fit::Scattered => e.fame.is_some_and(|f| f >= KNOWN_BY_A_WORD),
            Fit::Inside => several_words || e.fame.is_some_and(|f| f >= KNOWN_BY_A_WORD),
            // Only the start of its name was typed: a title nobody knows is no answer to that
            // ("tom hanks" and a documentary about him).
            Fit::OpensNearly | Fit::Typing | Fit::Opens => {
                !measured || e.fame.is_some_and(|f| f > FAME_UNKNOWN)
            }
            _ => true,
        };
        by_name && e.score >= enough && (measured || e.at < FIRST_OF_A_ROW)
    };
    let mut good: Vec<&Entry> = entries.iter().filter(convincing).collect();
    good.sort_by(|a, b| best_first(a, b));
    let Some(first) = good.first().copied().copied() else {
        return Vec::new();
    };
    let ties = |e: &&Entry| {
        is_film(e.meta) != is_film(first.meta)
            && (e.fit.whole() || !first.fit.whole())
            && first.score - e.score <= if measured { TIE } else { TIE_ALONE }
    };
    let Some(second) = good.iter().copied().find(ties).copied() else {
        return vec![first];
    };
    // Two namesakes: the better known first, the newer when they draw or nobody could say.
    let gap = second.fame.unwrap_or(FAME_UNKNOWN) - first.fame.unwrap_or(FAME_UNKNOWN);
    let second_leads = if gap.abs() < EQUALLY_KNOWN {
        year(second.meta) > year(first.meta)
    } else {
        gap > 0.0
    };
    if second_leads && first.fit.whole() && second.fit.whole() {
        vec![second, first]
    } else {
        vec![first, second]
    }
}

/// `t` as the first add-on that has it (in the person's order) sends it. Two films can share a
/// name and a year, so in its own row only `t` itself is it, and in another the one with its id
/// comes before a namesake.
fn first_copy<'a>(t: &Entry<'a>, entries: &[Entry<'a>]) -> Entry<'a> {
    let is_it = |e: &&Entry| {
        if e.row == t.row {
            e.at == t.at
        } else {
            same_title(e.meta, t.meta)
        }
    };
    let first = entries.iter().find(is_it).unwrap_or(t);
    let mut same_row = entries.iter().filter(|e| e.row == first.row).filter(is_it);
    *same_row.find(|e| e.meta.id == t.meta.id).unwrap_or(first)
}

/// Puts what a person most likely wants first: the top result (none, one, or a film and a series
/// that tie) and the rows in the order of their best title. The rows themselves stay as their
/// add-ons sent them; rows with nothing in them go last.
pub fn arrange(
    query: &str,
    rows: Vec<SearchRow>,
    known: &Known,
) -> (Vec<MetaPreview>, Vec<SearchRow>) {
    let entries = measure(query, &rows, known);
    // The same title from several add-ons is one result: shown as the first of them (in the
    // person's order) has it.
    let top: Vec<MetaPreview> = stand_out(query, &entries, !known.is_empty())
        .iter()
        .map(|t| first_copy(t, &entries).meta.clone())
        .collect();
    let best = |row: usize| {
        let of_row = entries.iter().filter(|e| e.row == row);
        of_row.map(|e| e.score).fold(f64::NEG_INFINITY, f64::max)
    };
    // Which top result it holds (the first, the second, neither), then its best title.
    let rank: Vec<(usize, f64)> = rows
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let holds = |t: &MetaPreview| titles(r).iter().any(|m| same_title(m, t));
            (top.iter().position(holds).unwrap_or(top.len()), best(i))
        })
        .collect();
    let mut rows: Vec<(usize, SearchRow)> = rows.into_iter().enumerate().collect();
    // Stable: rows that draw keep the person's order.
    rows.sort_by(|(a, _), (b, _)| {
        let (a, b) = (rank[*a], rank[*b]);
        a.0.cmp(&b.0).then(b.1.total_cmp(&a.1))
    });
    (top, rows.into_iter().map(|(_, r)| r).collect())
}

#[cfg(test)]
mod tests;
