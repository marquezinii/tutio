//! What automatic mode learns, over months: the same households watch the same evenings with the
//! records it kept before 2026-12-29 and with today's, each part of today's on its own as well.
//! The choice is the real one (`autopick::rank_left`), the lessons are the real ones
//! (`autopick::learn`, `autopick::habits`); only the clock and the sources are made up
//! (`world.rs`).
//!
//! `cargo test --release -p tutio-core --test autopick_season -- --ignored --nocapture` prints the
//! tables quoted in `docs/autopick.md`.

mod world;

use std::collections::HashMap;

use tutio_core::autopick::container::Facts;
use tutio_core::autopick::habits::{Habits, Leaning};
use tutio_core::autopick::learn::{self, Heard, Run, Start, Via};
use tutio_core::autopick::{
    self, AddonStat, Candidate, Check, Found, History, Quality, Traits, Verdict, source_key, traits,
};
use world::{Ends, Evening, Household, Likes, Source};

/// Which parts learn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Learns {
    network: bool,
    formats: bool,
    pace: bool,
    /// Files looked at and not played teach too.
    looks: bool,
    habits: bool,
}

const ALL: Learns = Learns {
    network: true,
    formats: true,
    pace: true,
    looks: true,
    habits: true,
};

/// What the device remembers, with the day of each record.
#[derive(Default)]
struct Memory {
    records: HashMap<String, (AddonStat, f64)>,
    leanings: HashMap<String, (Leaning, f64)>,
}

impl Memory {
    fn history(&self, day: f64, network: Option<String>) -> History {
        let fade = |at: f64, half_life: f64| 0.5f64.powf((day - at) / half_life);
        let record = |(k, (r, at)): (&String, &(AddonStat, f64))| {
            let kept = fade(*at, 30.0);
            let r = AddonStat {
                ok: r.ok * kept,
                fail: r.fail * kept,
                avg_ms: r.avg_ms,
            };
            (k.clone(), r)
        };
        let leaning =
            |(k, (l, at)): (&String, &(Leaning, f64))| (k.clone(), l.faded(fade(*at, 90.0)));
        History {
            addons: self.records.iter().map(record).collect(),
            network,
            habits: Habits {
                leanings: self.leanings.iter().map(leaning).collect(),
            },
            ..History::default()
        }
    }

    fn hear(&mut self, history: &History, day: f64, lessons: Vec<(String, Heard)>) {
        for (key, heard) in lessons {
            let old = history.addons.get(&key).copied().unwrap_or_default();
            self.records.insert(key, (old.after(heard), day));
        }
    }
}

#[derive(Default, Clone, Copy)]
struct Totals {
    evenings: f64,
    /// The first source tried played.
    at_once: f64,
    failures: f64,
    nothing: f64,
    stutters: f64,
    /// In the picture asked for (or above, for the sharpest), without a stop.
    fine: f64,
    /// Everything: at once, without a stop, and nothing the person would rather have.
    good: f64,
    /// Somebody with a liking of their own would rather have had another source.
    rather: f64,
    with_liking: f64,
    ms: f64,
}

impl Totals {
    fn add(&mut self, o: &Totals) {
        self.evenings += o.evenings;
        self.at_once += o.at_once;
        self.failures += o.failures;
        self.nothing += o.nothing;
        self.stutters += o.stutters;
        self.fine += o.fine;
        self.good += o.good;
        self.rather += o.rather;
        self.with_liking += o.with_liking;
        self.ms += o.ms;
    }
    fn share(&self, x: f64) -> f64 {
        x / self.evenings.max(1.0)
    }
}

/// What a look at the file says.
fn look(s: &Source) -> Check {
    let t = &s.truth;
    let plays = t.opens;
    let facts = Facts {
        width: t.resolution * 16 / 9,
        height: t.resolution,
        secs: 6900.0,
        audio: Vec::new(),
    };
    Check {
        verdict: if plays { Verdict::Plays } else { Verdict::Dead },
        facts: if plays { facts } else { Facts::default() },
        size: if plays {
            t.kbps as u64 * 1000 / 8 * 6900
        } else {
            0
        },
        kbps: if plays { (t.mbps * 1000.0) as u32 } else { 0 },
        first_ms: 600,
    }
}

/// The formats this strategy may learn of.
fn taught(s: &Source, learns: Learns) -> Traits {
    let mut t = traits(&s.stream);
    if !learns.formats {
        (t.av1, t.hevc_10bit, t.dolby_vision_only, t.resolution) = (false, false, false, 0);
    }
    t
}

fn evening(h: &Household, e: &Evening, memory: &mut Memory, learns: Learns) -> Totals {
    let network = learns.network.then(|| e.network.clone());
    let mut found: Vec<Found> = Vec::new();
    for s in &e.sources {
        match found.iter_mut().find(|f| f.addon_url == s.addon_url) {
            Some(f) => f.streams.push(s.stream.clone()),
            None => found.push(Found {
                addon_url: s.addon_url.clone(),
                addon_name: s.addon_url.clone(),
                position: s.addon,
                streams: vec![s.stream.clone()],
            }),
        }
    }
    let by_key: HashMap<String, &Source> = e
        .sources
        .iter()
        .map(|s| (source_key(&s.stream), s))
        .collect();
    let mut checks: HashMap<String, Check> = HashMap::new();
    let mut looked: Vec<Candidate> = Vec::new();
    let mut tried: Vec<String> = Vec::new();
    let mut out = Totals {
        evenings: 1.0,
        with_liking: f64::from(h.likes != Likes::Nothing),
        ms: 3000.0,
        ..Totals::default()
    };
    let rank = |memory: &Memory, checks: &HashMap<String, Check>, tried: &[String]| {
        let history = History {
            checks: checks.clone(),
            ..memory.history(e.day, network.clone())
        };
        let mut next = autopick::rank_left(&found, &history, &h.prefs, |s| {
            tried.contains(&source_key(s))
        });
        next.truncate(12);
        (history, next)
    };
    let mut played = None;
    for attempt in 0..12 {
        let (_, next) = rank(memory, &checks, &tried);
        // Two files looked at beside the add-ons' answers, or beside the player; four in all.
        if attempt > 0 || e.looks_in_time {
            let plain = next
                .iter()
                .take(6)
                .filter(|c| autopick::may_look(&c.stream));
            let new: Vec<&Candidate> = plain
                .filter(|c| !checks.contains_key(&source_key(&c.stream)))
                .collect();
            let mut hosts: Vec<String> = Vec::new();
            for c in new {
                let host = c.stream.url.clone().unwrap_or_default();
                let host = host.split('/').nth(2).unwrap_or_default().to_owned();
                if looked.len() >= 4 || hosts.len() >= 2 || hosts.contains(&host) {
                    continue;
                }
                hosts.push(host);
                let key = source_key(&c.stream);
                checks.insert(key.clone(), look(by_key[&key]));
                looked.push(c.clone());
            }
            out.ms += if attempt == 0 { 500.0 } else { 0.0 };
        }
        let (history, next) = rank(memory, &checks, &tried);
        let Some(c) = next.into_iter().next() else {
            break;
        };
        let key = source_key(&c.stream);
        tried.push(key.clone());
        let s = by_key[&key];
        let torrent = c.stream.url.is_none();
        let via = Via {
            addon_url: &c.addon_url,
            torrent,
            servers: &c.servers,
        };
        let ok = s.truth.ends == Ends::Plays;
        out.ms += 300.0 + s.truth.ms as f64;
        let start = match s.truth.ends {
            Ends::Plays => Start::Played(s.truth.ms),
            Ends::Undecoded if e.knows_why && learns.formats => Start::Undecoded,
            _ => Start::Failed,
        };
        let lessons =
            learn::start_lessons(&history, via, &taught(s, learns), h.prefs.mobile, start);
        memory.hear(&history, e.day, lessons);
        if ok {
            if learns.pace {
                let run = Run {
                    kbps: s.truth.kbps,
                    secs: 3600.0,
                    waits: if s.truth.stutters { 6 } else { 0 },
                    waited: if s.truth.stutters { 90.0 } else { 0.0 },
                };
                let history = memory.history(e.day, network.clone());
                memory.hear(&history, e.day, learn::run_lessons(&history, via, run));
            }
            played = Some(s);
            break;
        }
        out.failures += 1.0;
    }
    if learns.looks {
        for c in looked
            .iter()
            .filter(|c| !tried.contains(&source_key(&c.stream)))
        {
            let key = source_key(&c.stream);
            let history = memory.history(e.day, network.clone());
            let via = Via {
                addon_url: &c.addon_url,
                torrent: false,
                servers: &c.servers,
            };
            let mut check = checks[&key].clone();
            if !learns.pace {
                check.kbps = 0;
            }
            memory.hear(&history, e.day, learn::look_lessons(&history, via, &check));
        }
    }
    let Some(s) = played else {
        out.nothing = 1.0;
        return out;
    };
    out.at_once = f64::from(tried.len() == 1);
    out.stutters = f64::from(s.truth.stutters);
    let asked = match h.prefs.quality {
        Quality::Best => s.truth.resolution >= 1080,
        Quality::Fhd => s.truth.resolution >= 1080,
        Quality::Hd => s.truth.resolution == 720,
    };
    out.fine = f64::from(asked && !s.truth.stutters);
    // Among those that would have played as well, the one they like best.
    let best = e
        .sources
        .iter()
        .filter(|o| o.truth.ends == Ends::Plays && !o.truth.stutters)
        .filter(|o| o.truth.resolution >= s.truth.resolution.min(1080))
        .max_by(|a, b| a.truth.liked.total_cmp(&b.truth.liked));
    let rather = best.filter(|b| b.truth.liked > s.truth.liked + 0.9);
    out.rather = f64::from(rather.is_some());
    out.good = f64::from(out.at_once > 0.0 && !s.truth.stutters && rather.is_none());
    if let Some(better) = rather.filter(|_| e.bothers && learns.habits) {
        let history = memory.history(e.day, network.clone());
        let new = autopick::habits_after(
            &history,
            &h.prefs,
            (&better.addon_url, &better.stream),
            (&s.addon_url, &s.stream),
        );
        for (what, leaning) in new {
            memory.leanings.insert(what, (leaning, e.day));
        }
    }
    out
}

/// The season of every household: the first ten evenings, and those after.
fn season(households: &[Household], learns: Learns) -> [Totals; 3] {
    let threads = 6;
    let mut sums = [Totals::default(); 3];
    std::thread::scope(|scope| {
        let work: Vec<_> = (0..threads)
            .map(|t| {
                scope.spawn(move || {
                    let mut sums = [Totals::default(); 3];
                    for h in households.iter().skip(t).step_by(threads) {
                        let mut memory = Memory::default();
                        for (i, e) in h.evenings.iter().enumerate() {
                            let t = evening(h, e, &mut memory, learns);
                            sums[usize::from(i >= 10)].add(&t);
                            if i >= 10 && e.network != "home" {
                                sums[2].add(&t);
                            }
                        }
                    }
                    sums
                })
            })
            .collect();
        for w in work {
            for (sum, part) in sums.iter_mut().zip(w.join().unwrap()) {
                sum.add(&part);
            }
        }
    });
    sums
}

fn print(name: &str, t: &Totals) {
    println!(
        "| {name} | {:.1}% | {:.1}% | {:.2} | {:.1}% | {:.1}% | {:.1}% | {:.1}% | {:.1} |",
        100.0 * t.share(t.good),
        100.0 * t.share(t.at_once),
        t.share(t.failures),
        100.0 * t.share(t.nothing),
        100.0 * t.share(t.stutters),
        100.0 * t.share(t.fine),
        100.0 * t.rather / t.with_liking.max(1.0),
        t.share(t.ms) / 1000.0,
    );
}

fn header() {
    println!(
        "| learns | good evening | first source plays | failures | nothing played | stops for data | picture asked for, no stops | would rather have another | mean s to picture |"
    );
    println!("|---|---|---|---|---|---|---|---|---|");
}

#[test]
#[ignore = "the tables of docs/autopick.md: run with --release --ignored --nocapture"]
fn parts() {
    let households: Vec<Household> = (0..150).map(|i| world::household(1000 + i, 60)).collect();
    let none = Learns::default();
    let rows = [
        ("nothing new (as before)", none),
        (
            "+ network",
            Learns {
                network: true,
                ..none
            },
        ),
        (
            "+ formats",
            Learns {
                formats: true,
                ..none
            },
        ),
        ("+ pace", Learns { pace: true, ..none }),
        (
            "+ looks",
            Learns {
                looks: true,
                ..none
            },
        ),
        (
            "+ habits",
            Learns {
                habits: true,
                ..none
            },
        ),
        ("everything", ALL),
        (
            "all but network",
            Learns {
                network: false,
                ..ALL
            },
        ),
        (
            "all but formats",
            Learns {
                formats: false,
                ..ALL
            },
        ),
        ("all but pace", Learns { pace: false, ..ALL }),
        (
            "all but looks",
            Learns {
                looks: false,
                ..ALL
            },
        ),
        (
            "all but habits",
            Learns {
                habits: false,
                ..ALL
            },
        ),
    ];
    let seasons: Vec<_> = rows
        .iter()
        .map(|(name, l)| (name, season(&households, *l)))
        .collect();
    for (i, when) in [
        (1, "Evenings 11 to 60"),
        (2, "Of those, away from home"),
        (0, "Evenings 1 to 10"),
    ] {
        println!("\n{when}:\n");
        header();
        for (name, sums) in &seasons {
            print(name, &sums[i]);
        }
    }
}

/// The regression gate, on fewer households: what is learned must pay for itself, at home and away
/// from it, and must not cost the picture asked for. The limits are under the worst of five sets of
/// this size; half as many households are too few to tell.
#[test]
fn a_season_of_learning_pays_for_itself() {
    let households: Vec<Household> = (0..72).map(|i| world::household(i, 40)).collect();
    let [_, before, before_away] = season(&households, Learns::default());
    let [_, now, now_away] = season(&households, ALL);
    println!("\nEvenings 11 to 40 of 72 households:\n");
    header();
    print("nothing new (as before)", &before);
    print("everything", &now);
    print("away, as before", &before_away);
    print("away, everything", &now_away);
    let better = |of: fn(&Totals) -> f64, by: f64| {
        let (old, new) = (before.share(of(&before)), now.share(of(&now)));
        assert!(new >= old + by, "{new:.3} now, {old:.3} before");
    };
    better(|t| t.good, 0.06);
    better(|t| t.at_once, 0.0);
    better(|t| t.fine, 0.0);
    better(|t| -t.failures, 0.0);
    let fewer = |what: &str, of: fn(&Totals) -> f64, left: f64| {
        let (old, new) = (before.share(of(&before)), now.share(of(&now)));
        assert!(new <= old * left, "{what}: {new:.3} now, {old:.3} before");
    };
    fewer("stops for data", |t| t.stutters, 0.6);
    fewer("would rather have another", |t| t.rather, 0.95);
    assert!(now_away.share(now_away.good) > before_away.share(before_away.good) + 0.05);
}

/// Other households, so that one lucky draw can't carry it.
#[test]
#[ignore = "run with --release --ignored --nocapture"]
fn other_households_agree() {
    println!();
    header();
    for from in [5000, 9000, 13_000, 17_000, 21_000] {
        let households: Vec<Household> = (0..150).map(|i| world::household(from + i, 60)).collect();
        let [_, before, before_away] = season(&households, Learns::default());
        let [_, now, now_away] = season(&households, ALL);
        print(&format!("{from}: as before"), &before);
        print(&format!("{from}: everything"), &now);
        print(&format!("{from}: away, as before"), &before_away);
        print(&format!("{from}: away, everything"), &now_away);
        assert!(now.good > before.good && now_away.good > before_away.good);
    }
}
