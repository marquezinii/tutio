//! Offline evaluation of what a search shows first (R-DESC-4): real answers of Cinemeta, frozen
//! in `answers.json`, and for each search the title a person would expect on top.
//!
//! `cargo test -p tutio-core --test search_eval -- --nocapture` prints every search with what
//! used to come first, what comes first with TMDB and what comes first without it. The tests
//! fail when an expected title stops coming first: change a number in `relevance.rs` only with
//! this open, and add a search here before making the rule treat it differently.
//!
//! Two sets, and only one of them measures anything:
//!
//! - `answers.json`, 86 searches. The rule's numbers were chosen looking at these, so passing
//!   them all says only that nothing regressed;
//! - `fresh.json`, 63 searches whose expected titles were written down before they were sampled,
//!   scored once the rule was done. On 2026-12-21 the expected title came first in 58 of 62 with
//!   TMDB and in 46 without it (shown, alone or beside a namesake, in 56), against 31 before the
//!   rule. The 63rd, "seven", isn't scored: it was written down as "Se7en" and Cinemeta says
//!   "Seven". "jurassic" counts as wrong for the same reason (a colon in the name). Don't tune
//!   with these: a new idea needs new searches.
//!
//! A sequel typed by its number ("gladiator 2") and an "and" of another language are neither here
//! nor there: their rows are written by hand in `src/relevance/tests.rs`.
//!
//! In both files `titles` is id → [name, year, TMDB popularity], `searches` the first eight
//! films and series Cinemeta gave for each, in its order. The popularity is the copy of TMDB's
//! number that Cinemeta keeps (the build has no TMDB token to sample with): `null` when it has
//! none, which stands for "TMDB didn't answer in time", 0 when TMDB has no such title. A few are
//! old (The Last of Us still has the number from before its first episode).

use std::collections::HashMap;

use serde::Deserialize;
use tutio_core::Addon;
use tutio_core::aggregate::{AddonResult, CatalogRef, Outcome};
use tutio_core::relevance::{Known, arrange, worth_asking};
use tutio_core::search::SearchRow;
use tutio_core::tmdb::Renown;
use tutio_core::types::MetaPreview;

#[derive(Deserialize)]
struct Answers {
    titles: HashMap<String, (String, String, Option<f64>)>,
    searches: Vec<Search>,
}

#[derive(Deserialize)]
struct Search {
    q: String,
    movie: Vec<String>,
    series: Vec<String>,
    /// In `fresh.json`: the titles expected (none: nothing should stand out).
    #[serde(default)]
    want: Vec<String>,
    /// In `fresh.json`: Cinemeta didn't send the expected title, so no order could show it.
    #[serde(default)]
    absent: bool,
}

/// The official Brazilian and original titles TMDB would add for a few of them (written by
/// hand: they aren't in Cinemeta's answers), for an app in Portuguese.
const OTHER_NAMES: &[(&str, &[&str])] = &[
    ("tt13443470", &["Wandinha", "Wednesday"]),
    ("tt10919420", &["Round 6", "오징어 게임"]),
    ("tt0099785", &["Esqueceram de Mim", "Home Alone"]),
    ("tt0068646", &["O Poderoso Chefão", "The Godfather"]),
    (
        "tt0071562",
        &["O Poderoso Chefão: Parte II", "The Godfather Part II"],
    ),
    ("tt0317248", &["Cidade de Deus"]),
    ("tt0861739", &["Tropa de Elite"]),
    ("tt2560140", &["Ataque dos Titãs", "進撃の巨人"]),
    (
        "tt0120737",
        &[
            "O Senhor dos Anéis: A Sociedade do Anel",
            "The Lord of the Rings: The Fellowship of the Ring",
        ],
    ),
    (
        "tt0167260",
        &[
            "O Senhor dos Anéis: O Retorno do Rei",
            "The Lord of the Rings: The Return of the King",
        ],
    ),
    (
        "tt0167261",
        &[
            "O Senhor dos Anéis: As Duas Torres",
            "The Lord of the Rings: The Two Towers",
        ],
    ),
    (
        "tt7631058",
        &[
            "O Senhor dos Anéis: Os Anéis de Poder",
            "The Lord of the Rings: The Rings of Power",
        ],
    ),
];

/// What a person typing it would expect.
struct Want {
    q: &'static str,
    /// Any of these may be first (none: nothing should stand out).
    first: &'static [&'static str],
    /// The other kind's answer when both should show (a real draw).
    also: Option<&'static str>,
    /// Without TMDB it isn't found: nothing stands out, or another title does.
    needs_tmdb: bool,
}

const fn want(q: &'static str, first: &'static [&'static str]) -> Want {
    Want {
        q,
        first,
        also: None,
        needs_tmdb: false,
    }
}
const fn needs_tmdb(q: &'static str, first: &'static [&'static str]) -> Want {
    Want {
        q,
        first,
        also: None,
        needs_tmdb: true,
    }
}
const fn draw(q: &'static str, first: &'static [&'static str], also: &'static str) -> Want {
    Want {
        q,
        first,
        also: Some(also),
        needs_tmdb: false,
    }
}

const LOTR: &[&str] = &["tt0120737", "tt0167260", "tt0167261"];

const WANTED: &[Want] = &[
    // The request that started this: the series, not loose films.
    want("breaking bad", &["tt0903747"]),
    want("the office", &["tt0386676"]),
    want("dark", &["tt5753856"]),
    want("friends", &["tt0108778"]),
    want("lost", &["tt0411008"]),
    want("house", &["tt0412142"]),
    want("game of thrones", &["tt0944947"]),
    want("wednesday", &["tt13443470"]),
    want("the walking dead", &["tt1520211"]),
    want("sherlock", &["tt1475582"]),
    want("euphoria", &["tt8772296"]),
    want("westworld", &["tt0475784"]),
    want("the bear", &["tt14452776"]),
    want("chernobyl", &["tt7366338"]),
    want("squid game", &["tt10919420"]),
    want("attack on titan", &["tt2560140"]),
    want("stranger things", &["tt4574334"]),
    want("one piece", &["tt11737520", "tt0388629"]),
    want("the last of us", &["tt3581920"]),
    want("naruto", &["tt0409591", "tt0988824"]),
    want("you", &["tt7335184"]),
    want("from", &["tt9813792"]),
    want("silo", &["tt14688458"]),
    want("24", &["tt0285331"]),
    want("the crown", &["tt4786824"]),
    want("succession", &["tt7660850"]),
    want("shameless", &["tt1586680"]),
    want("the 100", &["tt2661044"]),
    // The film.
    want("harry potter", &["tt0241527"]),
    want("star wars", &["tt0076759"]),
    want("the matrix", &["tt0133093"]),
    want("matrix", &["tt0133093"]),
    want("home alone", &["tt0099785"]),
    want("interstellar", &["tt0816692"]),
    want("godfather", &["tt0068646"]),
    want("it", &["tt1396484"]),
    want("up", &["tt1049413"]),
    want("ghost", &["tt0099653"]),
    want("psycho", &["tt0054215"]),
    want("1917", &["tt8579674"]),
    want("scream", &["tt0117571", "tt11245972"]),
    want("avatar", &["tt0499549"]),
    want("wonder woman", &["tt0451279"]),
    want("planet of the apes", &["tt0063442", "tt0133152"]),
    want("mission impossible", &["tt0117060"]),
    want("lord of the rings", LOTR),
    want("spider-man", &["tt22084616", "tt0145487"]),
    want("winter soldier", &["tt1843866"]),
    // A real draw: both.
    draw("fargo", &["tt0116282", "tt2802850"], "tt2802850"),
    draw(
        "batman",
        &["tt1877830", "tt0096895", "tt0372784"],
        "tt0059968",
    ),
    want("teen wolf", &["tt1567432", "tt0090142"]),
    want("hannibal", &["tt2243973", "tt0212985"]),
    // Still typing.
    want("breaking b", &["tt0903747"]),
    want("break", &["tt0903747"]),
    want("game of", &["tt0944947"]),
    want("harry pot", &["tt0241527"]),
    want("stranger", &["tt4574334"]),
    // No article, no accent, no hyphen, no punctuation.
    want("office", &["tt0386676"]),
    want("last of us", &["tt3581920"]),
    needs_tmdb("100", &["tt2661044"]),
    want("amélie", &["tt0211915"]),
    want("amelie", &["tt0211915"]),
    want("pokémon", &["tt0168366"]),
    want("pokemon", &["tt0168366"]),
    want("spiderman", &["tt22084616", "tt0145487"]),
    want("mash", &["tt0066026"]),
    // Typos and words out of order.
    want("breking bad", &["tt0903747"]),
    want("strnger things", &["tt4574334"]),
    needs_tmdb("bad breaking", &["tt0903747"]),
    // Known by another name.
    want("la casa de papel", &["tt6468322"]),
    want("esqueceram de mim", &["tt0099785"]),
    want("o poderoso chefão", &["tt0068646"]),
    want("senhor dos anéis", LOTR),
    want("o senhor dos aneis", LOTR),
    want("round 6", &["tt10919420"]),
    needs_tmdb("wandinha", &["tt13443470"]),
    want("shingeki no kyojin", &["tt2560140"]),
    want("cidade de deus", &["tt0317248"]),
    want("tropa de elite", &["tt0861739"]),
    // A part of the name.
    want("rings of power", &["tt7631058"]),
    want("clone wars", &["tt0458290", "tt1185834"]),
    needs_tmdb("potter", &["tt0241527"]),
    want("knight", &["tt0468569", "tt27497448"]),
    // A person: nothing stands out (without TMDB, a documentary with that name does).
    needs_tmdb("tom hanks", &[]),
    // Either is a fair guess.
    want("wolf", &["tt0111742", "tt14466338", "tt14257582"]),
    want("dahmer", &["tt13207736", "tt0285728"]),
];

struct World {
    answers: Answers,
}

impl World {
    fn load() -> Self {
        Self::of(include_str!("answers.json"))
    }

    fn of(json: &str) -> Self {
        let answers = serde_json::from_str(json).unwrap();
        Self { answers }
    }

    fn search(&self, q: &str) -> &Search {
        let found = self.answers.searches.iter().find(|s| s.q == q);
        found.unwrap_or_else(|| panic!("{q}: not in answers.json"))
    }

    fn title(&self, kind: &str, id: &str) -> MetaPreview {
        let (name, year, _) = &self.answers.titles[id];
        serde_json::from_value(serde_json::json!({
            "id": id, "type": kind, "name": name, "releaseInfo": year
        }))
        .unwrap()
    }

    /// The rows as Cinemeta sends them today: films, then series.
    fn rows(&self, q: &str) -> Vec<SearchRow> {
        let s = self.search(q);
        [("movie", &s.movie), ("series", &s.series)]
            .into_iter()
            .map(|(kind, ids)| row(kind, ids.iter().map(|id| self.title(kind, id)).collect()))
            .collect()
    }

    /// What TMDB says about the titles the rule asks for, and only those.
    fn known(&self, q: &str, rows: &[SearchRow]) -> Known {
        worth_asking(q, rows)
            .into_iter()
            .filter_map(|m| {
                let popularity = self.answers.titles[&m.id].2?;
                let names = OTHER_NAMES.iter().find(|(id, _)| *id == m.id);
                let names = names.map_or(Vec::new(), |(_, n)| {
                    n.iter().map(|n| (*n).to_owned()).collect()
                });
                Some(((m.kind, m.id), Renown { popularity, names }))
            })
            .collect()
    }

    fn name(&self, id: &str) -> String {
        let (name, year, _) = &self.answers.titles[id];
        format!("{} ({})", name, year.get(..4).unwrap_or("?"))
    }
}

fn row(kind: &str, data: Vec<MetaPreview>) -> SearchRow {
    let addon: Addon = serde_json::from_value(serde_json::json!({
        "transportUrl": "https://v3-cinemeta.strem.io/manifest.json",
        "enabled": true,
        "manifest": {"id": "cinemeta", "name": "Cinemeta", "types": ["movie", "series"]}
    }))
    .unwrap();
    SearchRow {
        catalog: CatalogRef {
            transport_url: addon.transport_url.clone(),
            addon_name: addon.manifest.name.clone(),
            kind: kind.into(),
            id: "top".into(),
            name: "Search".into(),
        },
        result: AddonResult {
            addon_name: addon.manifest.name,
            addon_url: addon.transport_url,
            outcome: Outcome::Ok { data },
        },
    }
}

fn ids(top: &[MetaPreview]) -> Vec<&str> {
    top.iter().map(|m| m.id.as_str()).collect()
}

/// The verdict on one search: what is wrong with it, if anything. Without TMDB nothing says
/// which of two namesakes is better known, so it is enough that the expected one shows.
fn judge(want: &Want, top: &[&str], rows: &[SearchRow], tmdb: bool) -> Result<(), String> {
    let first = top.first().copied();
    let ok = if tmdb {
        first.map_or(want.first.is_empty(), |id| want.first.contains(&id))
    } else {
        want.needs_tmdb || top.iter().any(|id| want.first.contains(id))
    };
    if !ok {
        return Err(format!("{first:?} is first"));
    }
    if let Some(also) = want.also
        && !top.contains(&also)
    {
        return Err(format!("{also} should show too"));
    }
    // The rows follow: the first one holds the top result.
    if let (Some(id), Some(Outcome::Ok { data })) = (first, rows.first().map(|r| &r.result.outcome))
        && !data.iter().any(|m| m.id == id)
    {
        return Err("the first row doesn't hold the top result".into());
    }
    Ok(())
}

fn evaluate(tmdb: bool) -> Vec<String> {
    let world = World::load();
    let mut wrong = Vec::new();
    let (mut before, mut first, mut waived) = (0, 0, 0);
    println!("\n{} TMDB\n", if tmdb { "With" } else { "Without" });
    for w in WANTED {
        let rows = world.rows(w.q);
        let search = world.search(w.q);
        let used_to = search.movie.first().or(search.series.first()).unwrap();
        before += usize::from(w.first.contains(&used_to.as_str()));
        let known = if tmdb {
            world.known(w.q, &rows)
        } else {
            Known::new()
        };
        let (top, rows) = arrange(w.q, rows, &known);
        let top = ids(&top);
        let verdict = judge(w, &top, &rows, tmdb);
        let leads = top
            .first()
            .map_or(w.first.is_empty(), |id| w.first.contains(id));
        let shows = leads || top.iter().any(|id| w.first.contains(id));
        first += usize::from(leads);
        waived += usize::from(!shows);
        let shown: Vec<String> = top.iter().map(|id| world.name(id)).collect();
        println!(
            "{} {:<20} {:<62} was {}",
            if verdict.is_ok() { "  " } else { "✗ " },
            w.q,
            if shown.is_empty() {
                "-".into()
            } else {
                shown.join(" + ")
            },
            world.name(used_to),
        );
        if let Err(why) = verdict {
            wrong.push(format!("{}: {why}", w.q));
        }
    }
    println!(
        "\nOf {}: {first} first, {} beside another, {waived} not shown (the first film, as before: {before})",
        WANTED.len(),
        WANTED.len() - first - waived,
    );
    wrong
}

#[test]
fn the_expected_title_comes_first() {
    let wrong = evaluate(true);
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// TMDB off, resting or too slow: the names and the add-on's order still find it, or show it
/// beside another when nothing says which is meant.
#[test]
fn without_tmdb_the_expected_title_still_shows() {
    let wrong = evaluate(false);
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Every frozen search has an expectation, and the other way round.
#[test]
fn every_frozen_search_is_judged() {
    let world = World::load();
    let mut frozen: Vec<&str> = world
        .answers
        .searches
        .iter()
        .map(|s| s.q.as_str())
        .collect();
    let mut wanted: Vec<&str> = WANTED.iter().map(|w| w.q).collect();
    frozen.sort_unstable();
    wanted.sort_unstable();
    assert_eq!(frozen, wanted);
}

/// TMDB's popularity changes every day: with every number up to twice or half what it was
/// when frozen, nearly all of the searches still find the expected title (96.7% when written;
/// what moves is mostly the order of two that nearly draw).
#[test]
fn another_day_on_tmdb_changes_little() {
    let world = World::load();
    const DAYS: u32 = 40;
    let mut right = 0;
    for w in WANTED {
        let mut days = 0;
        for day in 0..DAYS {
            let rows = world.rows(w.q);
            let mut known = world.known(w.q, &rows);
            for ((_, id), r) in &mut known {
                // A fixed factor from ½ to 2 per title and day (FNV-1a).
                let seed = id.bytes().chain(day.to_le_bytes());
                let hash = seed.fold(0x811c_9dc5_u32, |h, b| {
                    (h ^ u32::from(b)).wrapping_mul(0x0100_0193)
                });
                r.popularity *= 2f64.powf(f64::from(hash % 2001) / 1000.0 - 1.0);
            }
            let (top, _) = arrange(w.q, rows, &known);
            let first = top.first().map(|m| m.id.as_str());
            days += u32::from(first.map_or(w.first.is_empty(), |id| w.first.contains(&id)));
        }
        if days < DAYS {
            println!("  {:<20} {days} of {DAYS} days", w.q);
        }
        right += days;
    }
    let share = f64::from(right) / f64::from(DAYS * WANTED.len() as u32);
    println!(
        "Another day on TMDB: {:.1}% still as expected",
        share * 100.0
    );
    assert!(share >= 0.95, "{share}");
}

/// How often the expected title is first, and how often it is shown at all, on the searches the
/// rule wasn't written with.
fn fresh(tmdb: bool) -> (usize, usize, usize) {
    let world = World::of(include_str!("fresh.json"));
    let (mut first, mut shown, mut before, mut judged) = (0, 0, 0, 0);
    println!("\nFresh, {} TMDB\n", if tmdb { "with" } else { "without" });
    for s in &world.answers.searches {
        if s.absent {
            println!("   {:<24} not among Cinemeta's answers", s.q);
            continue;
        }
        judged += 1;
        let used_to = s.movie.first().or(s.series.first());
        before += usize::from(used_to.map_or(s.want.is_empty(), |id| s.want.contains(id)));
        let rows = world.rows(&s.q);
        let known = if tmdb {
            world.known(&s.q, &rows)
        } else {
            Known::new()
        };
        let (top, _) = arrange(&s.q, rows, &known);
        let top = ids(&top);
        let is_wanted = |id: &&str| s.want.iter().any(|w| w == id);
        let leads = top.first().map_or(s.want.is_empty(), is_wanted);
        first += usize::from(leads);
        shown += usize::from(leads || top.iter().any(is_wanted));
        if !leads {
            let names: Vec<String> = top.iter().map(|id| world.name(id)).collect();
            let wanted: Vec<String> = s.want.iter().map(|id| world.name(id)).collect();
            println!(
                "✗  {:<24} {:<60} expected {}",
                s.q,
                names.join(" + "),
                wanted.join(" or ")
            );
        }
    }
    println!("\n{first} of {judged} first, {shown} shown (the first film, as before: {before})");
    (first, shown, judged)
}

/// The floors are what was measured the one time it was scored, not a goal.
#[test]
fn searches_the_rule_never_saw() {
    let (first, _, judged) = fresh(true);
    assert_eq!(judged, 62);
    assert!(first >= 58, "{first} first with TMDB");
    let (first, shown, _) = fresh(false);
    assert!(
        first >= 46 && shown >= 56,
        "{first} first, {shown} shown without TMDB"
    );
}
