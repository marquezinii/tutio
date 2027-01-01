//! Offline evaluation of automatic source choice: the old choice ("v1", frozen in `v1.rs`),
//! today's, and a plain "first source" baseline play the same evenings; the hidden truth of each
//! link says what the person ended up watching, and how long it took.
//!
//! `cargo test -p tutio-core --test autopick_eval -- --nocapture` prints the tables
//! (`docs/autopick.md` quotes them). The tests fail when today's choice does worse than v1, or
//! falls below the floors measured when it was written: a regression gate for future tuning.

mod sim;
mod v1;
mod world;

use std::collections::HashMap;

use sim::{Session, Strategy, Verdict};
use world::Scenario;

const CORPUS: usize = 400;
const SEED: u64 = 20_261_219;

#[derive(Default)]
struct Totals {
    n: usize,
    verdicts: HashMap<Verdict, usize>,
    good_ms: Vec<u64>,
    attempts: u64,
    /// (played the resolution asked for, good evenings where one existed)
    fit: (usize, usize),
    /// (played an own-language dub, good evenings of non-English viewers where one existed)
    dub: (usize, usize),
}

impl Totals {
    fn add(&mut self, s: &Scenario, session: &Session) {
        self.n += 1;
        *self.verdicts.entry(session.verdict).or_default() += 1;
        self.attempts += session.attempts as u64;
        if session.verdict == Verdict::Good {
            self.good_ms.push(session.ms);
            if let Some(target) = sim::target_resolution(s) {
                self.fit.1 += 1;
                if session.resolution == target {
                    self.fit.0 += 1;
                }
            }
            let english =
                tutio_core::autopick::listening_language(s.app_language, s.audio_langs) == "en";
            if !english && sim::dub_available(s) {
                self.dub.1 += 1;
                if session.own_language {
                    self.dub.0 += 1;
                }
            }
        }
    }
    fn share(&self, v: Verdict) -> f64 {
        *self.verdicts.get(&v).unwrap_or(&0) as f64 / self.n as f64
    }
    fn percentile(&self, p: f64) -> f64 {
        let mut ms = self.good_ms.clone();
        if ms.is_empty() {
            return f64::NAN;
        }
        ms.sort_unstable();
        let i = ((ms.len() - 1) as f64 * p).round() as usize;
        ms[i] as f64 / 1000.0
    }
}

fn pct(x: f64) -> String {
    format!("{:.1}%", x * 100.0)
}

fn ratio((a, b): (usize, usize)) -> String {
    if b == 0 {
        "-".into()
    } else {
        pct(a as f64 / b as f64)
    }
}

fn verdict_name(v: Verdict) -> &'static str {
    match v {
        Verdict::Good => "good",
        Verdict::WrongEpisode => "wrong episode",
        Verdict::ForeignAudio => "foreign dub",
        Verdict::Clip => "\"downloading\" clip",
        Verdict::BadPicture => "bad picture",
        Verdict::Nothing => "nothing played",
    }
}

fn corpus_totals(corpus: &[Scenario]) -> HashMap<Strategy, Totals> {
    let mut totals: HashMap<Strategy, Totals> = HashMap::new();
    for s in corpus {
        for strategy in Strategy::ALL {
            let session = sim::play(s, strategy);
            totals.entry(strategy).or_default().add(s, &session);
        }
    }
    totals
}

fn print_corpus(totals: &HashMap<Strategy, Totals>) {
    println!("\n### Generated corpus ({CORPUS} evenings, seed {SEED})\n");
    println!(
        "| strategy | good | wrong episode | foreign dub | \"downloading\" clip | bad picture | nothing played | median s to good picture | p90 s | attempts per evening | resolution as asked | own-language dub when one existed |"
    );
    println!("|---|---|---|---|---|---|---|---|---|---|---|---|");
    for strategy in Strategy::ALL {
        let t = &totals[&strategy];
        println!(
            "| {} | {} | {} | {} | {} | {} | {} | {:.1} | {:.1} | {:.2} | {} | {} |",
            strategy.label(),
            pct(t.share(Verdict::Good)),
            pct(t.share(Verdict::WrongEpisode)),
            pct(t.share(Verdict::ForeignAudio)),
            pct(t.share(Verdict::Clip)),
            pct(t.share(Verdict::BadPicture)),
            pct(t.share(Verdict::Nothing)),
            t.percentile(0.5),
            t.percentile(0.9),
            t.attempts as f64 / t.n as f64,
            ratio(t.fit),
            ratio(t.dub),
        );
    }
}

/// Every hand-written regression: today's choice gives a good evening, never a worse one than
/// v1's, and never a much slower one.
#[test]
fn regressions_play_well_and_never_worse_than_v1() {
    println!("\n### Regression scenarios\n");
    println!("| scenario | first link | v1 | v2 ranking only | v2 |");
    println!("|---|---|---|---|---|");
    let mut problems = Vec::new();
    for s in world::regressions() {
        let sessions: Vec<Session> = Strategy::ALL.iter().map(|st| sim::play(&s, *st)).collect();
        let cell = |x: &Session| {
            let detail = if x.verdict == Verdict::Good {
                format!(
                    " {}p{}",
                    x.resolution,
                    if x.own_language { " dub" } else { "" }
                )
            } else {
                String::new()
            };
            format!(
                "{}{detail} ({:.1} s)",
                verdict_name(x.verdict),
                x.ms as f64 / 1000.0
            )
        };
        println!(
            "| {} | {} | {} | {} | {} |",
            s.name,
            cell(&sessions[0]),
            cell(&sessions[1]),
            cell(&sessions[2]),
            cell(&sessions[3])
        );
        let (old, new) = (&sessions[1], &sessions[3]);
        if new.verdict != Verdict::Good {
            problems.push(format!("{}: v2 gave {:?}", s.name, new.verdict));
        }
        if let Some(target) = sim::target_resolution(&s)
            && new.verdict == Verdict::Good
            && new.resolution != target
        {
            problems.push(format!(
                "{}: v2 played {}p, {target}p was there",
                s.name, new.resolution
            ));
        }
        let english =
            tutio_core::autopick::listening_language(s.app_language, s.audio_langs) == "en";
        if !english && sim::dub_available(&s) && !new.own_language {
            problems.push(format!("{}: v2 missed the dub", s.name));
        }
        if old.verdict == Verdict::Good && new.verdict == Verdict::Good && new.ms > old.ms + 6500 {
            problems.push(format!(
                "{}: v2 took {} ms, v1 {} ms",
                s.name, new.ms, old.ms
            ));
        }
    }
    assert!(problems.is_empty(), "{problems:#?}");
}

/// Evening by evening, v1 against today's choice.
#[derive(Default, Debug)]
struct Paired {
    /// Good with both; good with today's only; good with v1's only.
    both: usize,
    wins: usize,
    losses: usize,
    /// Over the evenings good with both: at the resolution asked for (v1, v2), an own-language
    /// dub (v1, v2), and which was faster (v2 faster, v2 slower).
    fit: (usize, usize),
    dub: (usize, usize),
    faster: (usize, usize),
}

fn paired(corpus: &[Scenario]) -> Paired {
    let mut p = Paired::default();
    for s in corpus {
        let old = sim::play(s, Strategy::V1);
        let new = sim::play(s, Strategy::V2);
        match (old.verdict == Verdict::Good, new.verdict == Verdict::Good) {
            (true, true) => {
                p.both += 1;
                if let Some(t) = sim::target_resolution(s) {
                    p.fit.0 += (old.resolution == t) as usize;
                    p.fit.1 += (new.resolution == t) as usize;
                }
                p.dub.0 += old.own_language as usize;
                p.dub.1 += new.own_language as usize;
                p.faster.0 += (new.ms < old.ms) as usize;
                p.faster.1 += (new.ms > old.ms) as usize;
            }
            (false, true) => p.wins += 1,
            (true, false) => p.losses += 1,
            (false, false) => {}
        }
    }
    p
}

/// On the generated corpus today's choice beats v1 on what a viewer feels, and stays above
/// the floors measured when it was written (2026-12-19). Shares of single bad outcomes are
/// compared with care: when v2 stops taking a "downloading" clip for the title, an evening
/// with nothing else to play turns from "clip" into "nothing played".
#[test]
fn the_corpus_prefers_v2() {
    let corpus = world::generated(CORPUS, SEED);
    let totals = corpus_totals(&corpus);
    print_corpus(&totals);
    let p = paired(&corpus);
    println!(
        "\nEvening by evening: good with both {}, only with v2 {}, only with v1 {}. Over the \
         evenings good with both: resolution asked for v1 {} / v2 {}, own-language dub v1 {} / \
         v2 {}, v2 faster on {} and slower on {}.",
        p.both, p.wins, p.losses, p.fit.0, p.fit.1, p.dub.0, p.dub.1, p.faster.0, p.faster.1
    );
    let (old, new) = (&totals[&Strategy::V1], &totals[&Strategy::V2]);
    let good = |t: &Totals| t.share(Verdict::Good);
    assert!(
        good(new) >= good(old) + 0.10,
        "good: v2 {} v1 {}",
        good(new),
        good(old)
    );
    assert!(p.losses * 4 <= p.wins, "{p:?}");
    for v in [
        Verdict::WrongEpisode,
        Verdict::ForeignAudio,
        Verdict::BadPicture,
    ] {
        assert!(
            new.share(v) <= old.share(v),
            "{v:?}: v2 {} v1 {}",
            new.share(v),
            old.share(v)
        );
    }
    assert_eq!(
        new.share(Verdict::Clip),
        0.0,
        "the new player never takes a clip for the title"
    );
    assert!(new.share(Verdict::Nothing) <= old.share(Verdict::Nothing) + old.share(Verdict::Clip));
    // Where both did well, v2 is no worse at the picture asked for, the dub, or the wait.
    assert!(p.fit.1 + p.both / 50 >= p.fit.0, "{p:?}");
    assert!(p.dub.1 >= p.dub.0, "{p:?}");
    assert!(p.faster.0 >= p.faster.1, "{p:?}");
    assert!(new.percentile(0.5) <= old.percentile(0.5), "median time");
    // Floors, measured when this was written: a future change that falls below says so.
    assert!(good(new) >= 0.90, "good {}", good(new));
    assert!(new.share(Verdict::WrongEpisode) <= 0.01);
}

/// Looking at the files before choosing pays for itself where many web links are dead, as they
/// really are: fewer failures in front of the person, no good evening lost, no longer a wait.
#[test]
fn a_look_saves_failures_where_many_are_dead() {
    let corpus = world::generated_in(&world::Model::half_dead_web(), CORPUS, SEED);
    // Only the evenings with something to look at.
    let web = |s: &&Scenario| {
        let mut links = s.addons.iter().flat_map(|a| &a.links);
        links.any(|l| tutio_core::autopick::may_look(&l.stream))
    };
    let evenings: Vec<&Scenario> = corpus.iter().filter(web).collect();
    println!(
        "\n### Half of the web links dead ({} evenings with some)\n",
        evenings.len()
    );
    println!("| choice | good | median s | p90 s | attempts | first one plays |");
    println!("|---|---|---|---|---|---|");
    let row = |name: &str, play: &dyn Fn(&Scenario) -> Session| {
        let (mut t, mut at_once) = (Totals::default(), 0);
        for s in &evenings {
            let session = play(s);
            at_once += (session.attempts == 1 && session.verdict == Verdict::Good) as usize;
            t.add(s, &session);
        }
        println!(
            "| {name} | {} | {:.1} | {:.1} | {:.2} | {} |",
            pct(t.share(Verdict::Good)),
            t.percentile(0.5),
            t.percentile(0.9),
            t.attempts as f64 / t.n as f64,
            pct(at_once as f64 / t.n as f64),
        );
        t
    };
    let labels = row("labels alone", &|s| sim::play_unseen(s, 0));
    let looked = row("the files looked at first", &|s| sim::play(s, Strategy::V2));
    row("page open 6 s, labels alone", &|s| {
        sim::play_unseen(s, 6000)
    });
    row("page open 6 s, looked at", &|s| {
        sim::play_after(s, Strategy::V2, 6000)
    });
    assert!(looked.attempts < labels.attempts);
    assert!(looked.share(Verdict::Good) + 0.01 >= labels.share(Verdict::Good));
}

/// An add-on that never answers holds every start back until the others' time is over; once it is
/// known to be down nobody waits for it. Believing it of one that is back costs next to nothing.
/// The table is in `docs/source-health.md`.
#[test]
fn nobody_waits_for_an_add_on_that_is_down() {
    println!("\n### One add-on more, and it is down ({CORPUS} evenings)\n");
    println!("| the add-on | good | median s | p90 s | resolution as asked |");
    println!("|---|---|---|---|---|");
    let row = |name: &str, change: &dyn Fn(usize, &mut Scenario)| {
        let mut corpus = world::generated(CORPUS, SEED);
        let mut t = Totals::default();
        for (i, s) in corpus.iter_mut().enumerate() {
            change(i, s);
            t.add(s, &sim::play(s, Strategy::V2));
        }
        println!(
            "| {name} | {} | {:.1} | {:.1} | {} |",
            pct(t.share(Verdict::Good)),
            t.percentile(0.5),
            t.percentile(0.9),
            ratio(t.fit),
        );
        t
    };
    let none = row("there is none", &|_, _| {});
    let waited = row("silent, and waited for", &|_, s| {
        s.addons.push(world::Addon::silent(false));
    });
    let known = row("silent, and known to be down", &|_, s| {
        s.addons.push(world::Addon::silent(true));
    });
    let back = row("one of theirs, back and believed down", &|i, s| {
        let one = i % s.addons.len();
        s.addons[one].down = true;
    });
    assert!(known.percentile(0.5) < waited.percentile(0.5));
    assert!(known.share(Verdict::Good) + 0.01 >= waited.share(Verdict::Good));
    assert!(back.share(Verdict::Good) + 0.01 >= none.share(Verdict::Good));
}

/// Diagnosis: the evenings where v1 did well and today's choice did not, side by side.
#[test]
#[ignore = "diagnosis: run with --ignored --nocapture"]
fn where_v2_loses() {
    let corpus = world::generated(CORPUS, SEED);
    for s in &corpus {
        let old = sim::play(s, Strategy::V1);
        let new = sim::play(s, Strategy::V2);
        if old.verdict == Verdict::Good && new.verdict == Verdict::Good {
            if old.resolution != new.resolution || old.own_language != new.own_language {
                println!(
                    "{}: v1 {}p dub={} {} ms | v2 {}p dub={} {} ms | target {:?} quality {:?} lang {} audio {:?}",
                    s.name,
                    old.resolution,
                    old.own_language,
                    old.ms,
                    new.resolution,
                    new.own_language,
                    new.ms,
                    sim::target_resolution(s),
                    s.quality,
                    s.app_language,
                    s.audio_langs
                );
            }
        } else if old.verdict == Verdict::Good {
            println!("{}: v1 good, v2 {:?}", s.name, new.verdict);
        }
    }
    let p = paired(&corpus);
    println!(
        "both good: {}; at the asked resolution v1 {} v2 {}; own dub v1 {} v2 {}; v2 faster {} slower {}",
        p.both, p.fit.0, p.fit.1, p.dub.0, p.dub.1, p.faster.0, p.faster.1
    );
}

/// Diagnosis: how v1 and today's choice order the evenings named in `EVAL_SHOW` ("9,34").
#[test]
#[ignore = "diagnosis: EVAL_SHOW=9,34 cargo test ... -- --ignored --nocapture"]
fn show_evenings() {
    let wanted: Vec<usize> = std::env::var("EVAL_SHOW")
        .unwrap_or_default()
        .split(',')
        .filter_map(|n| n.trim().parse().ok())
        .collect();
    let corpus = world::generated(CORPUS, SEED);
    for i in wanted {
        let s = &corpus[i];
        println!(
            "\n=== #{i}: lang {} audio {:?} quality {:?} torrents {:?} mobile {} id {} binge {:?}",
            s.app_language, s.audio_langs, s.quality, s.torrents, s.mobile, s.id, s.binge
        );
        for a in &s.addons {
            println!(
                "  addon {} answers at {} ms, past {:?}",
                a.url,
                a.answer_ms,
                s.past.get(&a.url)
            );
        }
        for strategy in [Strategy::V1, Strategy::V2] {
            let session = sim::play(s, strategy);
            println!("  -- {}: {:?}", strategy.label(), session);
            for (n, (addon, stream, score)) in
                sim::ranked(s, strategy).into_iter().take(6).enumerate()
            {
                let truth = s
                    .addons
                    .iter()
                    .flat_map(|a| a.links.iter())
                    .find(|l| {
                        tutio_core::autopick::source_key(&l.stream)
                            == tutio_core::autopick::source_key(&stream)
                    })
                    .map(|l| l.truth.clone());
                let label = [stream.name.as_deref(), stream.title.as_deref()]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join(" | ")
                    .replace('\n', " ");
                println!("   {n}. [{score:.1}] {addon}: {label}\n      truth {truth:?}");
            }
        }
    }
}

/// Robustness: the same comparison over other seeds, so one lucky draw can't carry it.
#[test]
#[ignore = "slow in debug builds: run with --ignored --nocapture (or --release)"]
fn other_seeds_agree() {
    println!(
        "\n| seed | first link | v1 | v2 ranking only | v2 | good only with v2 / only with v1 |"
    );
    println!("|---|---|---|---|---|---|");
    for seed in [1, 2, 3, 4, 5, 6, 7, 8] {
        let corpus = world::generated(CORPUS, seed);
        let totals = corpus_totals(&corpus);
        let p = paired(&corpus);
        let good = |st: Strategy| pct(totals[&st].share(Verdict::Good));
        println!(
            "| {seed} | {} | {} | {} | {} | {} / {} |",
            good(Strategy::FirstLink),
            good(Strategy::V1),
            good(Strategy::V2RankOnly),
            good(Strategy::V2),
            p.wins,
            p.losses
        );
        assert!(
            totals[&Strategy::V2].share(Verdict::Good) > totals[&Strategy::V1].share(Verdict::Good)
        );
        assert!(p.losses * 4 <= p.wins, "seed {seed}: {p:?}");
    }
}

/// Sensitivity: a world where labels say much less ([`world::Model::harsh`]). Today's choice
/// gains less there, and must still not lose.
#[test]
#[ignore = "slow in debug builds: run with --ignored --nocapture (or --release)"]
fn a_harsher_world_still_prefers_v2() {
    let corpus = world::generated_in(&world::Model::harsh(), CORPUS, SEED);
    let totals = corpus_totals(&corpus);
    println!("\n### Harsher world (labels say much less)");
    print_corpus(&totals);
    let p = paired(&corpus);
    println!("\nEvening by evening: {p:?}");
    let good = |st: Strategy| totals[&st].share(Verdict::Good);
    assert!(good(Strategy::V2) > good(Strategy::V1));
    assert!(p.losses * 2 <= p.wins, "{p:?}");
}

/// Alternatives not built, measured on the same corpus: trying two or three links at once.
#[test]
#[ignore = "what-if: run with --ignored --nocapture"]
fn alternatives() {
    let corpus = world::generated(CORPUS, SEED);
    println!("\n| approach | good | median s to good picture | p90 s | links opened per evening |");
    println!("|---|---|---|---|---|");
    let mut rows: Vec<(String, Totals)> = Vec::new();
    let mut serial = Totals::default();
    for s in &corpus {
        serial.add(s, &sim::play(s, Strategy::V2));
    }
    rows.push(("v2, one link at a time".into(), serial));
    let mut unseen = Totals::default();
    for s in &corpus {
        unseen.add(s, &sim::play_unseen(s, 0));
    }
    rows.push(("v2, labels alone, no file looked at first".into(), unseen));
    // Not a what-if: the title's page asks the addons as it opens.
    for ahead in [3000, 6000] {
        let mut t = Totals::default();
        for s in &corpus {
            t.add(s, &sim::play_after(s, Strategy::V2, ahead));
        }
        rows.push((
            format!("v2, the title's page open for {} s", ahead / 1000),
            t,
        ));
    }
    for width in [2, 3] {
        let mut t = Totals::default();
        for s in &corpus {
            t.add(s, &sim::race(s, width));
        }
        rows.push((format!("v2, {width} links at once"), t));
    }
    for delay in [4000, 8000] {
        let mut t = Totals::default();
        for s in &corpus {
            t.add(s, &sim::hedged(s, delay));
        }
        rows.push((
            format!(
                "v2, the next link joins after {} s without a picture",
                delay / 1000
            ),
            t,
        ));
    }
    for (name, t) in rows {
        println!(
            "| {name} | {} | {:.1} | {:.1} | {:.2} |",
            pct(t.share(Verdict::Good)),
            t.percentile(0.5),
            t.percentile(0.9),
            t.attempts as f64 / t.n as f64
        );
    }
}

/// Where each evening went: v1's verdict (rows) against today's (columns).
#[test]
#[ignore = "diagnosis: run with --ignored --nocapture"]
fn transitions() {
    let corpus = world::generated(CORPUS, SEED);
    let all = [
        Verdict::Good,
        Verdict::WrongEpisode,
        Verdict::ForeignAudio,
        Verdict::Clip,
        Verdict::BadPicture,
        Verdict::Nothing,
    ];
    let mut m: HashMap<(Verdict, Verdict), usize> = HashMap::new();
    for s in &corpus {
        let old = sim::play(s, Strategy::V1).verdict;
        let new = sim::play(s, Strategy::V2).verdict;
        *m.entry((old, new)).or_default() += 1;
    }
    print!("\n| v1 \\ v2 |");
    for v in all {
        print!(" {} |", verdict_name(v));
    }
    println!("\n|---|---|---|---|---|---|---|");
    for a in all {
        print!("| {} |", verdict_name(a));
        for b in all {
            print!(" {} |", m.get(&(a, b)).copied().unwrap_or(0));
        }
        println!();
    }
}

/// The model's web links have bare host names (`https://rd/1`), which a browser takes for the
/// home network: here they get a domain, as real ones have.
fn on_the_internet(s: &tutio_core::types::Stream) -> tutio_core::types::Stream {
    let mut s = s.clone();
    if let Some(url) = s.url.as_mut()
        && let Some(rest) = url.strip_prefix("https://")
        && let Some((host, path)) = rest.split_once('/')
        && !host.contains('.')
    {
        *url = format!("https://{host}.example/{path}");
    }
    s
}

/// Browser evenings (Tutio in the browser, `tutio_core::autopick::browser_playable`): how often
/// an evening still has a source a browser plays, and one that plays well, when the batch keeps
/// only those. A browser has no torrent engine, so the share follows how many evenings the
/// add-ons answer with web links; a hardware HEVC decoder and Dolby audio add a few more.
#[test]
fn browser_evenings() {
    use tutio_core::autopick::{BrowserCaps, browser_playable};
    let corpus = world::generated(CORPUS, SEED);
    let plain = BrowserCaps::default();
    let rich = BrowserCaps {
        hevc: true,
        av1: true,
        ac3: true,
        eac3: true,
        hls: true,
        dolby_vision: true,
        hdr: true,
    };
    println!("\n### Browser evenings ({CORPUS} evenings, seed {SEED})\n");
    println!(
        "| browser | evenings with a source it plays | with one that plays well | sources it plays |"
    );
    println!("|---|---|---|---|");
    let mut shares = Vec::new();
    for (name, caps) in [
        ("plain (H.264, AAC)", &plain),
        ("HEVC, AV1, Dolby audio", &rich),
    ] {
        let (mut any, mut good, mut playable, mut all) = (0, 0, 0, 0);
        for s in &corpus {
            let links: Vec<_> = s.addons.iter().flat_map(|a| &a.links).collect();
            let ok: Vec<_> = links
                .iter()
                .filter(|l| browser_playable(&on_the_internet(&l.stream), caps).is_ok())
                .collect();
            all += links.len();
            playable += ok.len();
            any += usize::from(!ok.is_empty());
            good += usize::from(ok.iter().any(|l| {
                matches!(l.truth.outcome, world::Outcome::Plays(_))
                    && sim::verdict(&l.truth) == Verdict::Good
            }));
            // No torrent ever reaches a browser.
            assert!(ok.iter().all(|l| l.stream.info_hash.is_none()));
        }
        let share = |n: usize, of: usize| n as f64 / of.max(1) as f64;
        println!(
            "| {name} | {} | {} | {} |",
            pct(share(any, corpus.len())),
            pct(share(good, corpus.len())),
            pct(share(playable, all))
        );
        shares.push((share(any, corpus.len()), share(good, corpus.len())));
    }
    // A browser that decodes more never has fewer evenings.
    assert!(
        shares[1].0 >= shares[0].0 && shares[1].1 >= shares[0].1,
        "{shares:?}"
    );
    // Floor measured when this was written (2026-12-21): plain browsers, 90.8% good evenings.
    assert!(shares[0].1 >= 0.88, "{shares:?}");
}
