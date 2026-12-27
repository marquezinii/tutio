//! Is "For you" better than a generic list? Several made-up people, each with a taste the code
//! doesn't know, over a frozen catalogue: what the page shows them first, against the most
//! popular titles and against the most popular titles of their favourite genre
//! (docs/descobrir.md).
//!
//! `cargo test -p tutio-core --test taste_eval -- --nocapture` prints the tables; the asserts
//! fail when a change makes the page worse than it was.

mod catalogue;
mod people;

use std::collections::{BTreeMap, HashMap, HashSet};

use catalogue::Title;
use people::{Drawn, NOW, Person};
use tutio_core::for_you;
use tutio_core::for_you::tonight::Wish;
use tutio_core::taste::suggest::{self, Did, Known, Page, Reason};
use tutio_core::taste::tonight::{self, Mood, Table};
use tutio_core::taste::{Evidence, Facts, How, Taste, TitleHistory, alike, weigh};

/// Titles somebody looks at before deciding whether the page knows them.
const FIRST: usize = 20;
/// Cards of a row on screen before scrolling it.
const ON_SCREEN: usize = 6;
const DRAWS: u64 = 12;
const YEAR: u16 = 2026;

/// What one drawing of a person gives.
struct Run<'a> {
    history: Vec<TitleHistory>,
    evidence: Vec<Evidence>,
    page: Page,
    /// The first titles of the page, in the order they are seen.
    ours: Vec<&'a Title>,
    popular: Vec<&'a Title>,
    genre: Vec<&'a Title>,
}

fn run<'a>(person: &Person, drawn: &Drawn, all: &'a [Title]) -> Run<'a> {
    let history = drawn.history(person, all);
    let facts: HashMap<String, Facts> = history
        .iter()
        .filter_map(|h| all.iter().find(|t| t.id == h.id))
        .map(|t| (t.id.clone(), t.facts.clone()))
        .collect();
    let evidence = weigh(&history, |id| facts.get(id), NOW);
    let taste = Taste::read(&evidence);
    let mut known = Known::default();
    for h in &history {
        known.add(&h.id, &h.name, &h.kind, facts[&h.id].year);
    }
    // Exactly what the app would ask an add-on for, without TMDB.
    let catalogs = catalogue::catalogs();
    let asks = for_you::plan(&taste, &catalogs, false, 14);
    let candidates = catalogue::answer(all, &catalogs, &asks);
    let page = suggest::page(&evidence, &taste, &candidates, &known, YEAR);

    let by_id: HashMap<&str, &Title> = all.iter().map(|t| (t.id.as_str(), t)).collect();
    let opening = page.best.first().map(|b| b.meta.id.as_str());
    let cards = page
        .rows
        .iter()
        .flat_map(|r| r.items.iter().take(ON_SCREEN))
        .map(|m| m.id.as_str());
    let ours = opening
        .into_iter()
        .chain(cards)
        .take(FIRST)
        .map(|id| by_id[id])
        .collect();

    let mine: HashSet<&str> = history.iter().map(|h| h.id.as_str()).collect();
    let unseen = || all.iter().filter(|t| !mine.contains(t.id.as_str()));
    // The genre most of what they finished has.
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for e in evidence.iter().filter(|e| e.liked()) {
        for g in &e.facts.genres {
            *counts.entry(g).or_default() += 1;
        }
    }
    let favourite = counts
        .into_iter()
        .max_by_key(|(_, n)| *n)
        .map_or(String::new(), |(g, _)| g.to_owned());
    Run {
        popular: unseen().take(FIRST).collect(),
        genre: unseen().filter(|t| t.has(&favourite)).take(FIRST).collect(),
        history,
        evidence,
        page,
        ours,
    }
}

/// The share of `shown` this person really likes (out of a full screen: showing less is worse).
fn precision(person: &Person, drawn: &Drawn, shown: &[&Title]) -> f64 {
    shown.iter().filter(|t| drawn.likes(person, t)).count() as f64 / FIRST as f64
}

struct Score {
    name: &'static str,
    chance: f64,
    popular: f64,
    genre: f64,
    ours: f64,
    rows: f64,
}

fn score(person: &Person, all: &[Title]) -> Score {
    let mut s = Score {
        name: person.name,
        chance: 0.0,
        popular: 0.0,
        genre: 0.0,
        ours: 0.0,
        rows: 0.0,
    };
    for seed in 0..DRAWS {
        let drawn = Drawn { seed };
        let r = run(person, &drawn, all);
        let liked = all.iter().filter(|t| drawn.likes(person, t)).count();
        s.chance += liked as f64 / all.len() as f64;
        s.popular += precision(person, &drawn, &r.popular);
        s.genre += precision(person, &drawn, &r.genre);
        s.ours += precision(person, &drawn, &r.ours);
        s.rows += r.page.rows.len() as f64;
    }
    let n = DRAWS as f64;
    for v in [
        &mut s.chance,
        &mut s.popular,
        &mut s.genre,
        &mut s.ours,
        &mut s.rows,
    ] {
        *v /= n;
    }
    s
}

/// What "For you" must keep reaching per person: a little under today's numbers
/// (docs/descobrir.md), so a change that makes the page worse for somebody fails.
const FLOORS: &[(&str, f64)] = &[
    ("Horror fan", 0.58),
    ("Family with children", 0.62),
    ("Follows one actor", 0.15),
    ("Mixed taste", 0.26),
    ("Imported history", 0.36),
    ("Drops everything romantic", 0.36),
    ("One long binge", 0.48),
    ("Just arrived", 0.52),
];

#[test]
fn for_you_beats_generic_lists() {
    let all = catalogue::load();
    println!(
        "\nOf the first {FIRST} titles, how many the person really likes ({DRAWS} drawings, {} titles)\n",
        all.len()
    );
    println!("| Person | By chance | Most popular | Favourite genre | For you | Rows |");
    println!("|---|---|---|---|---|---|");
    let scores: Vec<Score> = people::people().iter().map(|p| score(p, &all)).collect();
    let pct = |v: f64| format!("{:.0}%", v * 100.0);
    for s in &scores {
        println!(
            "| {} | {} | {} | {} | **{}** | {:.1} |",
            s.name,
            pct(s.chance),
            pct(s.popular),
            pct(s.genre),
            pct(s.ours),
            s.rows
        );
    }
    let mean = |f: fn(&Score) -> f64| scores.iter().map(f).sum::<f64>() / scores.len() as f64;
    println!(
        "| Everybody | {} | {} | {} | **{}** | {:.1} |\n",
        pct(mean(|s| s.chance)),
        pct(mean(|s| s.popular)),
        pct(mean(|s| s.genre)),
        pct(mean(|s| s.ours)),
        mean(|s| s.rows)
    );
    for s in &scores {
        let (_, floor) = FLOORS.iter().find(|(n, _)| *n == s.name).expect("a floor");
        assert!(s.ours >= *floor, "{}: {} (floor {floor})", s.name, s.ours);
        assert!(
            s.ours > s.popular + 0.05,
            "{}: {} is no better than the popular titles ({})",
            s.name,
            s.ours,
            s.popular
        );
        assert!(
            s.ours >= s.genre,
            "{}: {} is worse than one genre ({})",
            s.name,
            s.ours,
            s.genre
        );
    }
    let (ours, genre) = (mean(|s| s.ours), mean(|s| s.genre));
    assert!(ours > 1.5 * genre && ours > 3.0 * mean(|s| s.popular));
}

/// Which kinds of row earn their place: of the cards on screen in each, how many are liked.
#[test]
fn every_kind_of_row_earns_its_place() {
    let all = catalogue::load();
    let by_id: HashMap<&str, &Title> = all.iter().map(|t| (t.id.as_str(), t)).collect();
    let mut kinds: BTreeMap<&str, (usize, usize, usize)> = BTreeMap::new();
    for person in people::people() {
        for seed in 0..DRAWS {
            let drawn = Drawn { seed };
            for row in run(&person, &drawn, &all).page.rows {
                let kind = match row.reason {
                    Reason::Title { .. } => "Because you watched…",
                    Reason::Person { .. } => "With somebody",
                    Reason::Genre { .. } => "Genre, like the ones you watch",
                    Reason::Origin { .. } => "In a language",
                    Reason::Popular => "Popular (little history)",
                    other => panic!("only Tonight says {other:?}"),
                };
                let k = kinds.entry(kind).or_default();
                let shown = row.items.iter().take(ON_SCREEN);
                k.0 += 1;
                k.1 += shown.len();
                k.2 += shown
                    .filter(|m| drawn.likes(&person, by_id[m.id.as_str()]))
                    .count();
            }
        }
    }
    println!("\n| Row | Rows | Liked, of the cards on screen |\n|---|---|---|");
    for (kind, (rows, shown, liked)) in &kinds {
        println!("| {kind} | {rows} | {}% |", 100 * liked / shown);
    }
}

/// What the numbers can't tell: every reason on every page is a fact, and the page isn't one
/// thing over and over.
#[test]
fn every_reason_is_true_and_the_page_has_variety() {
    let all = catalogue::load();
    let by_id: HashMap<&str, &Title> = all.iter().map(|t| (t.id.as_str(), t)).collect();
    for person in people::people() {
        for seed in 0..DRAWS {
            let r = run(&person, &Drawn { seed }, &all);
            let mine: HashSet<&str> = r.history.iter().map(|h| h.id.as_str()).collect();
            let mut shown = HashSet::new();
            for row in &r.page.rows {
                for item in &row.items {
                    assert!(!mine.contains(item.id.as_str()), "already theirs");
                    assert!(shown.insert(&item.id), "{} twice", item.name);
                }
                let titles: Vec<&Title> = row.items.iter().map(|m| by_id[m.id.as_str()]).collect();
                check(&row.reason, &r.evidence, &titles);
            }
            for b in &r.page.best {
                check(&b.reason, &r.evidence, &[by_id[b.meta.id.as_str()]]);
            }
            // Three of a kind in a row is a theme; the whole screen the same is a rut.
            let kinds: HashSet<_> = r
                .page
                .rows
                .iter()
                .map(|row| std::mem::discriminant(&row.reason))
                .collect();
            assert!(
                r.page.rows.len() < 4 || kinds.len() >= 2,
                "{}: one kind of reason for {} rows",
                person.name,
                r.page.rows.len()
            );
        }
    }
}

fn check(reason: &Reason, evidence: &[Evidence], titles: &[&Title]) {
    match reason {
        Reason::Title { how, id, .. } => {
            let e = evidence.iter().find(|e| e.id == *id).expect("theirs");
            assert_eq!(Did::of(e.how), Some(*how));
            assert!(e.liked());
        }
        Reason::Person {
            name, titles: said, ..
        } => {
            assert!(said.len() >= 2);
            for t in said {
                let e = evidence.iter().find(|e| e.id == t.id).expect("theirs");
                assert!(e.liked());
                assert!(e.facts.cast.contains(name) || e.facts.director.contains(name));
            }
            for t in titles {
                assert!(t.cast.contains(name) || t.director.contains(name));
            }
        }
        Reason::Genre {
            genre,
            kind,
            decade,
            finished,
            count,
        } => {
            let of: Vec<&Evidence> = evidence
                .iter()
                .filter(|e| e.liked() && e.how.watched() && e.kind == *kind)
                .filter(|e| e.facts.genres.contains(genre))
                .filter(|e| decade.is_none() || e.facts.decade() == *decade)
                .collect();
            assert_eq!(of.len(), *count);
            assert!(*count >= 3);
            assert!(!finished || of.iter().all(|e| e.how == How::Finished));
            for t in titles {
                // As the page reads them: "War & Politics" is war.
                assert!(t.facts.genres.contains(genre) && t.kind == *kind);
                assert!(decade.is_none_or(|d| t.year / 10 * 10 == d));
            }
        }
        Reason::Origin { language, count } => {
            let of = evidence
                .iter()
                .filter(|e| e.liked() && e.how.watched())
                .filter(|e| e.facts.origin.as_ref() == Some(language))
                .count();
            assert_eq!(of, *count);
        }
        Reason::Popular => {}
        Reason::Unlike { titles: said } => {
            for t in said {
                let e = evidence.iter().find(|e| e.id == t.id).expect("theirs");
                for t in titles {
                    assert!(alike(&e.facts, &t.facts) < 0.25, "{} is alike", t.name);
                }
            }
        }
        other => panic!("nothing was saved nor left open: {other:?}"),
    }
}

/// The titles on Tonight's screen.
const CARDS: usize = 3;
/// What Tonight must keep reaching (docs/descobrir.md): the three cards, and the safe bet alone.
const TONIGHT: (f64, f64) = (0.31, 0.35);
/// Seven moods each: fewer drawings say as much.
const TONIGHT_DRAWS: u64 = 4;

/// Whoever asks for a mood gets three titles: how many they really like, next to the three best
/// known of that mood's genre. Every reason is a fact here too.
#[test]
fn tonight_beats_the_moods_best_known() {
    let all = catalogue::load();
    let by_id: HashMap<&str, &Title> = all.iter().map(|t| (t.id.as_str(), t)).collect();
    let catalogs = catalogue::catalogs();
    let pct = |liked: f64, of: f64| format!("{:.0}%", 100.0 * liked / of.max(1.0));
    let (mut cards, mut safe, mut known) = ([0.0; 2], [0.0; 2], [0.0; 2]);
    println!("\n| Person | Mood's best known | Tonight | Its safe bet |\n|---|---|---|---|");
    for person in people::people() {
        let (mut mine, mut first, mut theirs) = ([0.0; 2], [0.0; 2], [0.0; 2]);
        for seed in 0..TONIGHT_DRAWS {
            let drawn = Drawn { seed };
            let r = run(&person, &drawn, &all);
            let taste = Taste::read(&r.evidence);
            let mut done = Known::default();
            for h in &r.history {
                done.add(&h.id, &h.name, &h.kind, by_id[h.id.as_str()].facts.year);
            }
            let gathered = for_you::plan(&taste, &catalogs, false, 14);
            for mood in Mood::ALL {
                let mut asks = gathered.clone();
                asks.extend(for_you::tonight::plan(mood, &catalogs, false));
                let candidates = catalogue::answer(&all, &catalogs, &asks);
                let table = Table {
                    evidence: &r.evidence,
                    taste: &taste,
                    candidates: &candidates,
                    saved: &[],
                    open: &[],
                    known: &done,
                    this_year: YEAR,
                };
                let wish = Wish {
                    minutes: None,
                    mood: Some(mood),
                    evening: seed as i64,
                };
                let picks = tonight::picks(&table, &wish);
                let mut twice = HashSet::new();
                for (i, p) in picks.iter().enumerate() {
                    let t = by_id[p.meta.id.as_str()];
                    assert!(wish.wants(&t.facts) && twice.insert(&t.id), "{}", t.name);
                    check(&p.reason, &r.evidence, &[t]);
                    let liked = f64::from(u8::from(drawn.likes(&person, t)));
                    if i < CARDS {
                        mine[0] += liked;
                        mine[1] += 1.0;
                    }
                    if i == 0 {
                        first[0] += liked;
                        first[1] += 1.0;
                    }
                }
                let best_known = all
                    .iter()
                    .filter(|t| r.history.iter().all(|h| h.id != t.id) && wish.wants(&t.facts));
                for t in best_known.take(CARDS) {
                    theirs[0] += f64::from(u8::from(drawn.likes(&person, t)));
                    theirs[1] += 1.0;
                }
            }
        }
        println!(
            "| {} | {} | **{}** | {} |",
            person.name,
            pct(theirs[0], theirs[1]),
            pct(mine[0], mine[1]),
            pct(first[0], first[1])
        );
        for (sum, one) in [(&mut cards, mine), (&mut safe, first), (&mut known, theirs)] {
            sum[0] += one[0];
            sum[1] += one[1];
        }
    }
    println!(
        "| Everybody | {} | **{}** | {} |\n",
        pct(known[0], known[1]),
        pct(cards[0], cards[1]),
        pct(safe[0], safe[1])
    );
    let share = |s: [f64; 2]| s[0] / s[1];
    assert!(share(cards) >= TONIGHT.0, "{}", share(cards));
    assert!(share(safe) >= TONIGHT.1, "{}", share(safe));
    assert!(share(cards) > 2.0 * share(known));
}

/// The person who drops every romance is shown none, whatever else those titles are.
#[test]
fn what_they_drop_stays_away() {
    let all = catalogue::load();
    let people = people::people();
    let person = people
        .iter()
        .find(|p| p.name == "Drops everything romantic")
        .unwrap();
    let (mut romances, mut shown) = (0, 0);
    for seed in 0..DRAWS {
        let r = run(person, &Drawn { seed }, &all);
        romances += r.ours.iter().filter(|t| t.has("Romance")).count();
        shown += r.ours.len();
    }
    assert!(
        romances * 20 <= shown,
        "{romances} romances among {shown} titles"
    );
}

/// Both sides of a mixed taste reach the first screen, not just the louder one.
#[test]
fn a_mixed_taste_is_not_flattened() {
    let all = catalogue::load();
    let people = people::people();
    let person = people.iter().find(|p| p.name == "Mixed taste").unwrap();
    type Side = (&'static str, fn(&Title) -> bool);
    let sides: [Side; 3] = [
        ("science fiction", |t| t.kind == "movie" && t.has("Sci-Fi")),
        ("Korean series", |t| t.country == "South Korea"),
        ("old comedies", |t| t.has("Comedy") && t.year < 2005),
    ];
    let mut there = [0usize; 3];
    for seed in 0..DRAWS {
        let r = run(person, &Drawn { seed }, &all);
        for (i, (_, is)) in sides.iter().enumerate() {
            there[i] += usize::from(r.ours.iter().any(|t| is(t)));
        }
    }
    println!("mixed taste, pages with each side: {there:?} of {DRAWS}");
    assert!(there[0] * 10 >= DRAWS as usize * 9, "science fiction");
    assert!(
        there.iter().filter(|n| **n * 2 >= DRAWS as usize).count() >= 2,
        "{there:?}"
    );
}

/// A page of each person, to read: `cargo test -p tutio-core --test taste_eval -- --ignored
/// --nocapture pages_to_read`. `+` marks what the person really likes.
#[test]
#[ignore = "prints pages for a person to judge"]
fn pages_to_read() {
    let all = catalogue::load();
    for person in people::people() {
        let drawn = Drawn { seed: 3 };
        let r = run(&person, &drawn, &all);
        let mark = |id: &str| {
            let t = all.iter().find(|t| t.id == id).expect("a title");
            let plus = if drawn.likes(&person, t) { "+" } else { "" };
            format!("{plus}{} ({})", t.name, t.year)
        };
        println!(
            "\n## {} ({:?}, {})",
            person.name, r.page.knows, r.page.known
        );
        let best: Vec<&str> = r
            .evidence
            .iter()
            .take(12)
            .map(|e| e.name.as_str())
            .collect();
        println!("goes by: {}", best.join(", "));
        for b in &r.page.best {
            println!("best: {} — {}", mark(&b.meta.id), say(&b.reason));
        }
        for row in &r.page.rows {
            let items: Vec<String> = row.items.iter().take(9).map(|m| mark(&m.id)).collect();
            println!(
                "[{}] {:?} {}",
                say(&row.reason),
                row.shares,
                items.join(", ")
            );
        }
    }
}

fn say(reason: &Reason) -> String {
    match reason {
        Reason::Title { how, name, .. } => format!("{how:?} {name}"),
        Reason::Person { name, titles, .. } => {
            let titles: Vec<&str> = titles.iter().map(|t| t.name.as_str()).collect();
            format!("With {name}: {}", titles.join(", "))
        }
        Reason::Genre {
            genre,
            kind,
            decade,
            finished,
            count,
        } => format!("{genre} {kind} {decade:?} finished={finished} n={count}"),
        Reason::Origin { language, count } => format!("In {language} n={count}"),
        Reason::Popular => "Popular".into(),
        other => format!("{other:?}"),
    }
}
