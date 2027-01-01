//! Plays a scenario the way the app would: gather the addons' answers inside the strategy's
//! window, order the links, try them one by one with the player's timeouts, stop at the first
//! that shows a picture. What the person ends up watching is judged against the hidden truth.

use std::collections::HashMap;

use tutio_core::autopick::container::Facts;
use tutio_core::autopick::{
    self, AddonStat, Candidate, Check, Found, History, Prefs, Quality, SourceStat, Sure, Timing,
    Worth, addon_key, source_key,
};
use tutio_core::types::Stream;

use crate::v1;
use crate::world::{Addon, Outcome, Picture, Scenario, Truth};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Strategy {
    /// No ranking: addons in the person's order, each addon's links in its own order (what
    /// "play the first source" modes do), with the old player's fallback.
    FirstLink,
    /// The choice as it shipped before 2026-12-19, with the player of the time.
    V1,
    /// Today's ranking, with the old gathering window and player: the ranking's share alone.
    V2RankOnly,
    /// Everything as it is now: ranking, gathering, looks at the files, player.
    V2,
}

impl Strategy {
    pub const ALL: [Strategy; 4] = [Self::FirstLink, Self::V1, Self::V2RankOnly, Self::V2];

    pub fn label(self) -> &'static str {
        match self {
            Self::FirstLink => "first source",
            Self::V1 => "v1",
            Self::V2RankOnly => "v2 ranking only",
            Self::V2 => "v2",
        }
    }
    fn new_player(self) -> bool {
        self == Self::V2
    }
    fn new_window(self) -> bool {
        self == Self::V2
    }
    /// Files are looked at before they are chosen.
    fn looks(self) -> bool {
        self == Self::V2
    }
}

/// What the person ended up with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Verdict {
    /// The right title, in a language they follow, a fine picture.
    Good,
    WrongEpisode,
    ForeignAudio,
    /// A debrid "downloading…" clip, taken for the title.
    Clip,
    /// A cam, a 3D file, wrong colours.
    BadPicture,
    /// Nothing played.
    Nothing,
}

#[derive(Debug, Clone)]
pub struct Session {
    pub verdict: Verdict,
    /// From pressing play to the picture (or to giving up).
    pub ms: u64,
    pub attempts: u32,
    pub resolution: u32,
    pub own_language: bool,
}

impl Session {
    /// The link with this truth showed a picture.
    fn played(t: &Truth, ms: u64, attempts: u32) -> Self {
        Self {
            verdict: verdict(t),
            ms,
            attempts,
            resolution: t.resolution,
            own_language: t.own_language,
        }
    }

    /// The title never showed: nothing played, or a "downloading" clip was taken for it.
    fn missed(verdict: Verdict, ms: u64, attempts: u32) -> Self {
        Self {
            verdict,
            ms,
            attempts,
            resolution: 0,
            own_language: false,
        }
    }
}

const LIMIT: u64 = 12_000;
/// The yardstick's reach: links of addons answering within the window's limit were there to
/// be had (by the old app's 8 s timeout or not).
const REACHABLE: u64 = LIMIT;
/// How long one addon request may take: the old app gave up on every request after 8 s (the
/// add-on client's timeout), whatever the window; today a stream list gets 20 s (debrid
/// addons check their cache before they answer), and the window decides who is waited for.
fn request_timeout(strategy: Strategy) -> u64 {
    if strategy.new_window() { 20_000 } else { 8_000 }
}
const SWITCH_MS: u64 = 300;
const BATCH: usize = 12;
/// How many links today's player tries before it says that none works.
const MAX_TRIES: usize = 24;

/// When gathering stops, and which addons made it, for this strategy.
fn window(s: &Scenario, strategy: Strategy, prefs: &Prefs) -> (u64, Vec<usize>) {
    let timeout = request_timeout(strategy);
    let answered: Vec<(usize, u64)> = s
        .addons
        .iter()
        .enumerate()
        .filter(|(_, a)| !a.links.is_empty() && a.answer_ms <= timeout)
        .map(|(i, a)| (i, a.answer_ms))
        .collect();
    // When the first addon with such a link answered.
    let first_with = |wanted: &dyn Fn(&Stream) -> bool| {
        answered
            .iter()
            .filter(|(i, _)| s.addons[*i].links.iter().any(|l| wanted(&l.stream)))
            .map(|(_, t)| *t)
            .min()
    };
    // Everyone answered, or gave up; and everyone who is waited for with something in hand.
    let last_of = |whom: &dyn Fn(&&Addon) -> bool| {
        let all = s.addons.iter().filter(whom);
        all.map(|a| a.answer_ms.min(timeout)).max().unwrap_or(0)
    };
    let (mut last, last_awaited) = (last_of(&|_| true), last_of(&|a| !a.down));
    let deadline = if strategy.new_window() {
        let (timing, history) = (Timing::default(), history_v2(s));
        answered
            .iter()
            .filter_map(|&(i, came)| {
                let grace = match autopick::worth(&found(s, &[i])[0], &history, prefs, |_| true) {
                    Worth::Nothing => return None,
                    Worth::Usable => timing.grace_weak,
                    Worth::Good => timing.grace,
                    Worth::Best => timing.grace_best,
                };
                // It may come after the limit: the wait ends with it.
                let until = (came + grace.as_millis() as u64).min(LIMIT).max(came);
                last = last.min(last_awaited.max(came));
                Some(until)
            })
            .min()
            // Nothing this device would try: every addon is waited for.
            .unwrap_or(last)
    } else {
        first_with(&|_| true).map_or(LIMIT, |first| LIMIT.min(first + 2500))
    };
    let heard: Vec<usize> = s
        .addons
        .iter()
        .enumerate()
        .filter(|(_, a)| a.answer_ms <= deadline.min(timeout))
        .map(|(i, _)| i)
        .collect();
    (deadline.min(last), heard)
}

fn found(s: &Scenario, heard: &[usize]) -> Vec<Found> {
    heard
        .iter()
        .filter(|i| !s.addons[**i].links.is_empty())
        .map(|i| {
            let a = &s.addons[*i];
            Found {
                addon_url: a.url.clone(),
                addon_name: a.url.clone(),
                position: *i,
                streams: a.links.iter().map(|l| l.stream.clone()).collect(),
            }
        })
        .collect()
}

/// Today's history, faded the way the store fades it (a month's half-life for addons, three
/// days' for links).
fn history_v2(s: &Scenario) -> History {
    let mut h = History::default();
    let fade = |age_days: f64, half_life_days: f64| 0.5f64.powf(age_days / half_life_days);
    for (url, (direct, torrent)) in &s.past {
        for (past, is_torrent) in [(direct, false), (torrent, true)] {
            if let Some(p) = past {
                let k = fade(p.age_days, 30.0);
                h.addons.insert(
                    addon_key(url, is_torrent),
                    AddonStat {
                        ok: p.ok * k,
                        fail: p.fail * k,
                        avg_ms: p.avg_ms,
                    },
                );
            }
        }
    }
    for (key, (ok, fail, age)) in &s.link_past {
        let k = fade(*age, 3.0);
        h.sources.insert(
            key.clone(),
            SourceStat {
                ok: ok * k,
                fail: fail * k,
            },
        );
    }
    h
}

/// The old history: one record per addon for all its links, never faded with time, no
/// record of single links.
fn history_v1(s: &Scenario) -> HashMap<String, AddonStat> {
    s.past
        .iter()
        .filter_map(|(url, (direct, torrent))| {
            let parts: Vec<_> = [direct, torrent].into_iter().flatten().collect();
            if parts.is_empty() {
                return None;
            }
            let ok: f64 = parts.iter().map(|p| p.ok).sum();
            let fail: f64 = parts.iter().map(|p| p.fail).sum();
            let timed: Vec<_> = parts.iter().filter(|p| p.avg_ms > 0.0).collect();
            let avg_ms = if timed.is_empty() {
                0.0
            } else {
                timed.iter().map(|p| p.avg_ms).sum::<f64>() / timed.len() as f64
            };
            Some((url.clone(), AddonStat { ok, fail, avg_ms }))
        })
        .collect()
}

/// The preferences the shell builds for this person and title today.
pub fn prefs_v2(s: &Scenario) -> Prefs {
    let language = autopick::listening_language(s.app_language, s.audio_langs);
    let mut p = Prefs::for_language(s.quality, language);
    p.torrents = s.torrents;
    p.max_size_gb = s.max_size_gb;
    p.episode = autopick::episode_of(&s.id);
    p.binge = s.binge.clone();
    p.mobile = s.mobile;
    p
}

fn prefs_v1(s: &Scenario) -> v1::Prefs {
    let quality = match s.quality {
        Quality::Best => v1::Quality::Best,
        Quality::Fhd => v1::Quality::Fhd,
        Quality::Hd => v1::Quality::Hd,
    };
    let mut p = v1::Prefs::for_language(quality, s.app_language);
    p.torrents = match s.torrents {
        autopick::TorrentPolicy::Allow => v1::TorrentPolicy::Allow,
        autopick::TorrentPolicy::Avoid => v1::TorrentPolicy::Avoid,
        autopick::TorrentPolicy::Never => v1::TorrentPolicy::Never,
    };
    p.max_size_gb = s.max_size_gb;
    p
}

fn playable(s: &Stream) -> bool {
    s.url.as_deref().is_some_and(|u| u.starts_with("http")) || s.info_hash.is_some()
}

/// The hidden truth of every link of the evening, by link key.
fn truths(s: &Scenario) -> HashMap<String, &Truth> {
    s.addons
        .iter()
        .flat_map(|a| a.links.iter())
        .map(|l| (source_key(&l.stream), &l.truth))
        .collect()
}

/// When a link ends under today's player, and whether with a picture.
fn end(t: &Truth) -> (u64, bool) {
    match t.outcome {
        Outcome::Plays(time) => (time, true),
        Outcome::Fails(time) => (time, false),
        Outcome::NoMetadata => (40_000, false),
        Outcome::NoPeers(open) => (open + 16_000, false),
        Outcome::Stalls => (20_000, false),
        Outcome::Placeholder => (2000, false),
    }
}

pub fn verdict(t: &Truth) -> Verdict {
    if !t.right_episode {
        Verdict::WrongEpisode
    } else if !t.wanted_audio {
        Verdict::ForeignAudio
    } else if t.picture != Picture::Fine {
        Verdict::BadPicture
    } else {
        Verdict::Good
    }
}

/// The links in the order this strategy tries them (one batch), leaving out `tried`.
fn order(
    s: &Scenario,
    strategy: Strategy,
    found: &[Found],
    history: &History,
    tried: &[String],
) -> Vec<(String, Stream)> {
    let pick = |c: Vec<(String, Stream)>| -> Vec<(String, Stream)> {
        c.into_iter()
            .filter(|(_, st)| !tried.contains(&source_key(st)))
            .take(BATCH)
            .collect()
    };
    match strategy {
        Strategy::FirstLink => {
            let torrents_ok = s.torrents != autopick::TorrentPolicy::Never;
            pick(
                found
                    .iter()
                    .flat_map(|f| f.streams.iter().map(|st| (f.addon_url.clone(), st.clone())))
                    .filter(|(_, st)| playable(st) && (torrents_ok || st.info_hash.is_none()))
                    .collect(),
            )
        }
        Strategy::V1 => pick(
            v1::rank(found, &history_v1(s), &prefs_v1(s))
                .into_iter()
                .map(|c| (c.addon_url, c.stream))
                .collect(),
        ),
        Strategy::V2RankOnly | Strategy::V2 => pick(
            autopick::rank_left(found, history, &prefs_v2(s), |st| {
                tried.contains(&source_key(st))
            })
            .into_iter()
            .map(|c| (c.addon_url, c.stream))
            .collect(),
        ),
    }
}

pub fn play(s: &Scenario, strategy: Strategy) -> Session {
    play_after(s, strategy, 0)
}

/// The app's looks at the files before it chooses (`autopick::Looks`, and the loop around them
/// in `SourceCache::auto_batch`), on the simulator's clock. Only plain web links are looked at;
/// each addon is one server.
struct Looks<'a> {
    s: &'a Scenario,
    truth: &'a HashMap<String, &'a Truth>,
    /// By link key: when the look ends, on whose server, and what it says.
    started: HashMap<String, (u64, String, Check)>,
}

impl<'a> Looks<'a> {
    const AT_ONCE: usize = 2;
    const A_TITLE: usize = 4;
    const REACH: usize = 6;
    const LOOK_FOR: u64 = 1200;

    fn new(s: &'a Scenario, truth: &'a HashMap<String, &'a Truth>) -> Self {
        Self {
            s,
            truth,
            started: HashMap::new(),
        }
    }

    /// How long a look takes and what it sees. It reads the picture and whether the link answers;
    /// not the episode, the audio (rippers seldom write it) nor whether this device decodes it.
    fn look(&self, stream: &Stream) -> (u64, Check) {
        let t = self.truth[&source_key(stream)];
        let undecodable = self.s.mobile && autopick::traits(stream).av1;
        let (took, verdict) = match t.outcome {
            Outcome::Plays(time) => (time / 2, autopick::Verdict::Plays),
            Outcome::Fails(time) if undecodable => (time / 2, autopick::Verdict::Plays),
            Outcome::Fails(time) => (time / 2, autopick::Verdict::Dead),
            Outcome::Stalls => (8000, autopick::Verdict::Silent),
            _ => (time_of(t) / 2, autopick::Verdict::Dead),
        };
        let facts = if verdict == autopick::Verdict::Plays {
            Facts {
                width: t.resolution * 16 / 9,
                height: t.resolution,
                secs: 5400.0,
                audio: Vec::new(),
            }
        } else {
            Facts::default()
        };
        let check = Check {
            verdict,
            facts,
            size: 0,
            kbps: 0,
            first_ms: took as u32,
        };
        (took, check)
    }

    fn running(&self, now: u64) -> impl Iterator<Item = (&String, &(u64, String, Check))> {
        self.started.iter().filter(move |(_, look)| look.0 > now)
    }

    fn start(&mut self, order: &[Candidate], playing: Option<&str>, now: u64) {
        for c in order.iter().take(Self::REACH) {
            if self.running(now).count() >= Self::AT_ONCE || self.started.len() >= Self::A_TITLE {
                return;
            }
            let key = source_key(&c.stream);
            let taken = playing == Some(c.addon_url.as_str())
                || self.running(now).any(|(_, look)| look.1 == c.addon_url);
            if !autopick::may_look(&c.stream) || taken || self.started.contains_key(&key) {
                continue;
            }
            let (took, check) = self.look(&c.stream);
            let look = (now + took, c.addon_url.clone(), check);
            self.started.insert(key, look);
        }
    }

    /// The choice asked for at `from`, with the wait for the addons over at `over` (or before):
    /// when it is made, and the order to try.
    fn choose(
        &mut self,
        prefs: &Prefs,
        history: &History,
        tried: &[String],
        from: u64,
        over: u64,
    ) -> (u64, Vec<(String, Stream)>) {
        let mut now = from;
        let mut history = history.clone();
        let next = loop {
            let heard: Vec<usize> = (0..self.s.addons.len())
                .filter(|i| self.s.addons[*i].answer_ms <= now.min(over))
                .filter(|i| self.s.addons[*i].answer_ms <= request_timeout(Strategy::V2))
                .collect();
            let ended = self.started.iter().filter(|(_, look)| look.0 <= now);
            history.checks = ended.map(|(k, look)| (k.clone(), look.2.clone())).collect();
            let mut next = autopick::rank_left(&found(self.s, &heard), &history, prefs, |st| {
                tried.contains(&source_key(st))
            });
            next.retain(|c| !tried.contains(&source_key(&c.stream)));
            next.truncate(BATCH);
            let sure = next
                .first()
                .map(|best| autopick::sure(best, &history, prefs));
            let rival = |c: &Candidate| {
                autopick::may_pass(c, &next[0], prefs)
                    && self.running(now).any(|(k, _)| *k == source_key(&c.stream))
            };
            let unseen = next.len() > 1
                && match sure {
                    Some(Sure::Unseen) => true,
                    Some(Sure::Enough) => next.iter().skip(1).take(Self::REACH).any(rival),
                    _ => false,
                };
            let until = over + Self::LOOK_FOR;
            if sure == Some(Sure::Settled) || (now >= over && (now >= until || !unseen)) {
                break next;
            }
            self.start(&next, None, now);
            let ends = self.running(now).map(|(_, look)| look.0).min();
            if now >= over && ends.is_none() {
                break next;
            }
            let answers = self.s.addons.iter().map(|a| a.answer_ms);
            let answer = answers.filter(|t| *t > now && *t <= over).min();
            let latest = if now < over { over } else { until };
            now = latest
                .min(ends.unwrap_or(latest))
                .min(answer.unwrap_or(latest));
        };
        // Beside the player: the next ones, never at its server.
        if let Some(best) = next.first() {
            let playing = best.addon_url.clone();
            self.started
                .retain(|_, look| look.0 <= now || look.1 != playing);
            self.start(&next, Some(&playing), now);
        }
        (
            now,
            next.into_iter().map(|c| (c.addon_url, c.stream)).collect(),
        )
    }
}

/// When a link ends, whichever way.
fn time_of(t: &Truth) -> u64 {
    end(t).0
}

/// The evening when the addons were asked `ahead` ms before play was pressed (the title's page
/// was open).
pub fn play_after(s: &Scenario, strategy: Strategy, ahead: u64) -> Session {
    evening(s, strategy, ahead, strategy.looks())
}

/// Today's choice by labels and history alone, no file looked at first.
pub fn play_unseen(s: &Scenario, ahead: u64) -> Session {
    evening(s, Strategy::V2, ahead, false)
}

fn evening(s: &Scenario, strategy: Strategy, ahead: u64, looking: bool) -> Session {
    let prefs = prefs_v2(s);
    let (gather_ms, mut heard) = window(s, strategy, &prefs);
    if ahead > gather_ms {
        heard = (0..s.addons.len())
            .filter(|i| s.addons[*i].answer_ms <= ahead.min(request_timeout(strategy)))
            .collect();
    }
    let first = found(s, &heard);
    let truth = truths(s);
    let mut history = history_v2(s);
    let mut ms = gather_ms.saturating_sub(ahead);
    let mut looks = looking.then(|| Looks::new(s, &truth));
    let mut attempts = 0;
    let mut tried: Vec<String> = Vec::new();
    // Today's player asks for the best links left after every failure; the old one had a batch.
    let batches = if strategy.new_player() { MAX_TRIES } else { 1 };
    for batch in 0..batches {
        let queue = if let Some(looks) = &mut looks {
            // Everything on the add-ons' clock, which starts `ahead` of the player's.
            let from = ahead + ms * (batch > 0) as u64;
            let mut over = if batch == 0 {
                gather_ms.max(ahead)
            } else {
                from
            };
            let (mut at, mut queue) = looks.choose(&prefs, &history, &tried, from, over);
            let last = s
                .addons
                .iter()
                .map(|a| a.answer_ms)
                .filter(|t| *t <= request_timeout(strategy));
            let last = last.max().unwrap_or(0);
            // As below: nothing left, and add-ons still asking.
            if queue.is_empty() && last > at {
                over = last;
                (at, queue) = looks.choose(&prefs, &history, &tried, last, over);
            }
            ms = at.saturating_sub(ahead);
            queue
        } else if batch == 0 {
            order(s, strategy, &first, &history, &tried)
        } else {
            // The addons the window cut off kept answering meanwhile: their links joined.
            let timeout = request_timeout(strategy);
            let joined = |at: u64| {
                let heard: Vec<usize> = (0..s.addons.len())
                    .filter(|i| s.addons[*i].answer_ms <= (at + ahead).min(timeout))
                    .collect();
                found(s, &heard)
            };
            let mut queue = order(s, strategy, &joined(ms), &history, &tried);
            // Nothing left: the backend waits for the addons still asking before it says so.
            if queue.is_empty() {
                let last = s.addons.iter().map(|a| a.answer_ms.min(timeout)).max();
                ms = ms.max(last.unwrap_or(0).saturating_sub(ahead));
                queue = order(s, strategy, &joined(ms), &history, &tried);
            }
            queue
        };
        // Nothing left to try.
        if queue.is_empty() {
            break;
        }
        let tries = if strategy.new_player() { 1 } else { BATCH };
        for (addon_url, stream) in queue.into_iter().take(tries) {
            let key = source_key(&stream);
            tried.push(key.clone());
            attempts += 1;
            ms += SWITCH_MS;
            let t = truth[&key];
            match t.outcome {
                Outcome::Plays(time) => {
                    ms += time;
                    return Session::played(t, ms, attempts);
                }
                Outcome::Fails(time) => ms += time,
                Outcome::NoMetadata => ms += 40_000,
                Outcome::NoPeers(open) => {
                    // The new player gives up after 15 s without peers (polled every 2 s).
                    ms += open
                        + if strategy.new_player() {
                            16_000
                        } else {
                            35_000
                        };
                }
                Outcome::Stalls => ms += 20_000,
                Outcome::Placeholder => {
                    ms += 2000;
                    if !strategy.new_player() {
                        return Session::missed(Verdict::Clip, ms, attempts);
                    }
                }
            }
            // The new backend learns within the evening: the next choice knows this.
            if strategy.new_player() {
                let torrent = stream.info_hash.is_some() && stream.url.is_none();
                let e = history
                    .addons
                    .entry(addon_key(&addon_url, torrent))
                    .or_default();
                e.ok *= 0.9;
                e.fail = e.fail * 0.9 + 1.0;
                history.sources.entry(key).or_default().fail += 1.0;
            }
        }
    }
    Session::missed(Verdict::Nothing, ms, attempts)
}

/// The resolution the person asked for, among links that would have been a good evening.
pub fn target_resolution(s: &Scenario) -> Option<u32> {
    let mut good: Vec<u32> = s
        .addons
        .iter()
        .filter(|a| a.answer_ms <= REACHABLE)
        .flat_map(|a| a.links.iter())
        .filter(|l| {
            matches!(l.truth.outcome, Outcome::Plays(_)) && verdict(&l.truth) == Verdict::Good
        })
        .map(|l| l.truth.resolution)
        .collect();
    good.sort_unstable();
    good.dedup();
    let want = match s.quality {
        Quality::Best => return good.last().copied(),
        Quality::Fhd => 1080,
        Quality::Hd => 720,
    };
    if good.contains(&want) {
        return Some(want);
    }
    // Else the closest below, else the smallest above.
    good.iter()
        .rev()
        .find(|r| **r < want)
        .or_else(|| good.first())
        .copied()
}

/// Whether an own-language dub that would have been a good evening existed.
pub fn dub_available(s: &Scenario) -> bool {
    s.addons
        .iter()
        .filter(|a| a.answer_ms <= REACHABLE)
        .flat_map(|a| a.links.iter())
        .any(|l| {
            l.truth.own_language
                && matches!(l.truth.outcome, Outcome::Plays(_))
                && verdict(&l.truth) == Verdict::Good
        })
}

/// Diagnosis: the first batch as this strategy orders it, with scores (0 when it has none).
pub fn ranked(s: &Scenario, strategy: Strategy) -> Vec<(String, Stream, f64)> {
    let prefs = prefs_v2(s);
    let (_, heard) = window(s, strategy, &prefs);
    let found = found(s, &heard);
    match strategy {
        Strategy::V1 => v1::rank(&found, &history_v1(s), &prefs_v1(s))
            .into_iter()
            .map(|c| (c.addon_url, c.stream, c.score))
            .collect(),
        Strategy::V2 | Strategy::V2RankOnly => autopick::rank(&found, &history_v2(s), &prefs)
            .into_iter()
            .map(|c| (c.addon_url, c.stream, c.score))
            .collect(),
        Strategy::FirstLink => order(s, strategy, &found, &History::default(), &[])
            .into_iter()
            .map(|(a, st)| (a, st, 0.0))
            .collect(),
    }
}

/// An architecture not built: today's ranking and player, but `width` links tried at once,
/// keeping whichever shows a picture first. What it would buy in time, and at what cost in
/// connections (`attempts` counts every link opened).
pub fn race(s: &Scenario, width: usize) -> Session {
    let prefs = prefs_v2(s);
    let (gather_ms, heard) = window(s, Strategy::V2, &prefs);
    let found = found(s, &heard);
    let truth = truths(s);
    let queue = order(s, Strategy::V2, &found, &history_v2(s), &[]);
    let mut ms = gather_ms + SWITCH_MS;
    let mut attempts = 0;
    for chunk in queue.chunks(width) {
        attempts += chunk.len() as u32;
        let mut first: Option<(u64, &Truth)> = None;
        let mut slowest_failure = 0;
        for (_, stream) in chunk {
            let t = truth[&source_key(stream)];
            match end(t) {
                (time, true) => {
                    if first.is_none_or(|(best, _)| time < best) {
                        first = Some((time, t));
                    }
                }
                (time, false) => slowest_failure = slowest_failure.max(time),
            }
        }
        if let Some((time, t)) = first {
            return Session::played(t, ms + time, attempts);
        }
        ms += slowest_failure + SWITCH_MS;
    }
    Session::missed(Verdict::Nothing, ms, attempts)
}

/// An architecture not built: one link at a time, but when the one being tried shows nothing
/// after `delay_ms`, the next one starts alongside it (a "hedged" start); whichever shows a
/// picture first is kept.
pub fn hedged(s: &Scenario, delay_ms: u64) -> Session {
    let prefs = prefs_v2(s);
    let (gather_ms, heard) = window(s, Strategy::V2, &prefs);
    let found = found(s, &heard);
    let truth = truths(s);
    let queue = order(s, Strategy::V2, &found, &history_v2(s), &[]);
    let mut now = gather_ms + SWITCH_MS;
    let mut attempts = 0;
    let mut i = 0;
    while i < queue.len() {
        let a = truth[&source_key(&queue[i].1)];
        attempts += 1;
        let (a_end, a_plays) = end(a);
        if a_end <= delay_ms || i + 1 == queue.len() {
            if a_plays {
                return Session::played(a, now + a_end, attempts);
            }
            now += a_end + SWITCH_MS;
            i += 1;
            continue;
        }
        // Still nothing after the delay: the next link starts too.
        let b = truth[&source_key(&queue[i + 1].1)];
        attempts += 1;
        let (b_end, b_plays) = end(b);
        let b_end = delay_ms + b_end;
        match (a_plays, b_plays) {
            (true, true) if a_end <= b_end => return Session::played(a, now + a_end, attempts),
            (_, true) => return Session::played(b, now + b_end, attempts),
            (true, false) => return Session::played(a, now + a_end, attempts),
            (false, false) => {
                now += a_end.max(b_end) + SWITCH_MS;
                i += 2;
            }
        }
    }
    Session::missed(Verdict::Nothing, now, attempts)
}
