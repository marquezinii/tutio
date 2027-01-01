//! Source health (R-ADD-12, `docs/source-health.md`): how each source add-on answered lately and
//! how its sources played, as this device saw it. [`Log`] hears it, `store::health` keeps it hour by
//! hour and [`health`] reads it back: the figures of the last days and, in a word, how it is doing.
//!
//! This is what happened, with its dates, for a person to read. What automatic mode believes of a
//! source is another record (`autopick::learn`), which fades, shares the blame of a failure and
//! has no dates. All it takes from here is whom not to wait for ([`is_down`]).

use std::collections::BTreeMap;

use serde::Serialize;

use crate::clock;
use crate::error::{Error, Result};
use crate::rt::Instant;
use crate::sync::is_local_host;
use crate::types::Stream;
use crate::viewing::DAY_SECS;

/// How many days are kept, and shown one by one.
pub const DAYS: usize = 30;
/// The figures and the verdict are about these last days: a server mended two weeks ago is fine.
pub const RECENT_DAYS: i64 = 7;
pub(crate) const HOUR_SECS: i64 = 3600;

/// Fewer requests than this say nothing yet.
const ENOUGH_ASKED: i64 = 3;
/// It failed on as many titles since it last answered, and nobody is there. One title alone may be
/// what an add-on can't cope with.
const DOWN_AFTER: usize = 3;
/// For so many hours since its last failure it is believed to be down still, and nobody with
/// something to play waits for it: an evening. The next one waits once more, as it may be back.
const DOWN_FOR_HOURS: i64 = 3;
/// It fails often when it leaves more than one in five unanswered, of at least so many.
const FAILING_BELOW: f64 = 0.8;
const ENOUGH_TO_FAIL: i64 = 5;
/// Its sources fail often when fewer than half play, of at least so many tried.
const SOURCES_BELOW: f64 = 0.5;
const ENOUGH_PLAYS: i64 = 4;
/// The longest automatic mode waits for the others with something to play in hand
/// (`autopick::Timing::grace_weak`): an add-on that takes longer mostly comes too late.
const SLOW_MS: i64 = 6000;

/// Why an add-on gave no answer that could be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Trouble {
    /// It took longer than a request may.
    Timeout,
    /// No connection to it, or one that broke half way.
    Unreachable,
    /// It refuses this person: a key that ran out, an address shut out (401, 403).
    Refused,
    /// Too many requests (429).
    Busy,
    /// An error of its own (500 and any other).
    Broken,
    /// Something came that isn't an answer.
    Garbled,
}

/// What can happen with an add-on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum What {
    /// It answered with sources.
    Found,
    /// It answered that it has none.
    Nothing,
    Failed(Trouble),
    /// A source of its showed its picture.
    Played,
    /// How long that took, when somebody was there to see it.
    Picture,
    /// A source of its failed before its picture came.
    Dropped,
    /// One that played failed later, with the film on.
    Broke,
    /// Film watched from one of its sources.
    Watched,
    /// The film stopped to wait for data.
    Stopped,
}

impl What {
    /// Each with the name it is stored under, which never changes.
    const NAMES: [(Self, &'static str); 14] = [
        (Self::Found, "found"),
        (Self::Nothing, "nothing"),
        (Self::Failed(Trouble::Timeout), "timeout"),
        (Self::Failed(Trouble::Unreachable), "unreachable"),
        (Self::Failed(Trouble::Refused), "refused"),
        (Self::Failed(Trouble::Busy), "busy"),
        (Self::Failed(Trouble::Broken), "broken"),
        (Self::Failed(Trouble::Garbled), "garbled"),
        (Self::Played, "played"),
        (Self::Picture, "picture"),
        (Self::Dropped, "dropped"),
        (Self::Broke, "broke"),
        (Self::Watched, "watched"),
        (Self::Stopped, "stopped"),
    ];

    pub(crate) fn name(self) -> &'static str {
        let named = Self::NAMES.iter().find(|(what, _)| *what == self);
        named.map(|(_, name)| *name).unwrap_or_default()
    }

    pub(crate) fn named(name: &str) -> Option<Self> {
        let named = Self::NAMES.iter().find(|(_, n)| *n == name);
        named.map(|(what, _)| *what)
    }

    /// The add-on answered, whatever it had.
    pub(crate) fn is_answer(self) -> bool {
        matches!(self, Self::Found | Self::Nothing)
    }

    pub(crate) fn is_trouble(self) -> bool {
        matches!(self, Self::Failed(_))
    }

    /// It may be this device's own doing: what fails without internet, or behind a hotel's login
    /// page. Any other failure is the add-on's own word.
    fn may_be_ours(self) -> bool {
        use Trouble::*;
        matches!(self, Self::Failed(Timeout | Unreachable | Garbled))
    }

    /// What an add-on's answer to a request for sources says of it. One that answers "not found"
    /// has no sources for the title: several say it that way.
    fn of(answer: &Result<Vec<Stream>>) -> Self {
        let trouble = match answer {
            Ok(streams) if streams.is_empty() => return Self::Nothing,
            Ok(_) => return Self::Found,
            Err(Error::Status(_, 404 | 410)) => return Self::Nothing,
            Err(Error::Status(_, 401 | 403)) => Trouble::Refused,
            Err(Error::Status(_, 429)) => Trouble::Busy,
            Err(Error::Status(..)) => Trouble::Broken,
            Err(Error::Http(_, e)) if timed_out(e) => Trouble::Timeout,
            Err(Error::Http(..)) => Trouble::Unreachable,
            Err(_) => Trouble::Garbled,
        };
        Self::Failed(trouble)
    }
}

/// It was there and took too long. A connection that never came about is no slowness, though it
/// also ends in a time limit (a browser doesn't tell the two apart).
fn timed_out(e: &reqwest::Error) -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    if e.is_connect() {
        return false;
    }
    e.is_timeout()
}

/// Something that happened with an add-on, `count` times and `ms` long in all.
#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    pub addon_url: String,
    /// Of an answer: the title it was asked about.
    pub title: String,
    /// When, in Unix seconds.
    pub at: i64,
    pub what: What,
    pub count: u32,
    pub ms: u64,
}

impl Event {
    /// Now, and once.
    pub fn new(addon_url: &str, what: What, ms: u64) -> Self {
        Self {
            addon_url: addon_url.to_owned(),
            title: String::new(),
            at: clock::now(),
            what,
            count: 1,
            ms,
        }
    }
}

/// Nobody ever takes them: no more than this wait in memory.
const MOST: usize = 500;

/// How add-ons answered, until it is written down. A device without internet sees every one of
/// them fail: what may be its own doing waits until somebody else's answer shows that the
/// internet was there meanwhile, or until somebody asks ([`crate::sources::settle`]).
#[derive(Debug, Default)]
pub struct Log {
    sure: Vec<Event>,
    /// Each with when it ended.
    doubted: Vec<(Event, Instant)>,
    /// When an answer last came over the internet.
    reached: Option<Instant>,
}

impl Log {
    /// What the add-on at `addon_url` had to say, from `began` to `now`, about a title's sources.
    pub(crate) fn answered(
        &mut self,
        (addon_url, title): (&str, &str),
        answer: &Result<Vec<Stream>>,
        began: Instant,
        now: Instant,
    ) {
        let what = What::of(answer);
        let event = Event {
            title: title.to_owned(),
            ..Event::new(
                addon_url,
                what,
                now.duration_since(began).as_millis() as u64,
            )
        };
        // One search asks again whoever failed: that is one failure, or none.
        let before =
            |e: &Event| e.what.is_trouble() && e.addon_url == addon_url && e.title == title;
        if what.is_answer() {
            self.sure.retain(|e| !before(e));
            // Whatever else of it was in doubt came before this.
            self.doubted.retain(|(e, _)| e.addon_url != addon_url);
        } else {
            self.doubted.retain(|(e, _)| !before(e));
        }
        let known = self.sure.iter().any(before);
        // One at home asks the internet itself, and says so with an error of its own.
        let near = at_home(addon_url);
        let ours = what.may_be_ours() || near && what == What::Failed(Trouble::Broken);
        // A request shows that there was internet for those that were out at the same time.
        let meanwhile = |at: Instant| at >= began;
        if ours {
            if !known && !self.reached.is_some_and(meanwhile) {
                push(&mut self.doubted, (event, now));
                return;
            }
        } else if !near {
            self.reached = Some(now);
            let doubted = std::mem::take(&mut self.doubted).into_iter();
            let (theirs, still): (Vec<_>, Vec<_>) =
                doubted.partition(|(_, ended)| meanwhile(*ended));
            self.sure.extend(theirs.into_iter().map(|(e, _)| e));
            self.doubted = still;
        }
        if !known {
            push(&mut self.sure, event);
        }
    }

    /// Whether the add-on at `addon_url` answered, and that is still to be written down.
    pub(crate) fn answers(&self, addon_url: &str) -> bool {
        let answer = |e: &Event| e.what.is_answer() && e.addon_url == addon_url;
        self.sure.iter().any(answer)
    }

    /// Whether something waits to know if there was internet.
    pub(crate) fn in_doubt(&self) -> bool {
        !self.doubted.is_empty()
    }

    /// There is internet, or there isn't: what waited was the add-ons' doing, or nobody's.
    pub(crate) fn settle(&mut self, internet: bool) {
        let doubted = std::mem::take(&mut self.doubted);
        if internet {
            self.sure.extend(doubted.into_iter().map(|(e, _)| e));
        }
    }

    /// What is certain so far, to be written down.
    pub(crate) fn take(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.sure)
    }
}

fn push<T>(to: &mut Vec<T>, one: T) {
    if to.len() >= MOST {
        to.remove(0);
    }
    to.push(one);
}

/// An add-on on this computer or at home: it answers with the internet gone.
pub(crate) fn at_home(addon_url: &str) -> bool {
    let Ok(url) = url::Url::parse(addon_url) else {
        return false;
    };
    url.host().is_some_and(|host| match host {
        url::Host::Domain(name) => {
            let ours = [".localhost", ".local", ".lan", ".home.arpa"];
            !name.contains('.') || ours.iter().any(|end| name.ends_with(end))
        }
        address => is_local_host(&address),
    })
}

/// How often one thing happened with an add-on in one hour.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Tally {
    /// Hours since 1970-01-01.
    pub hour: i64,
    pub what: What,
    pub count: i64,
    pub ms: i64,
}

/// A title the add-on failed on since it last answered anything: when last (in hours since
/// 1970-01-01), and why.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct FailedTitle {
    pub hour: i64,
    pub trouble: Trouble,
}

/// How a source add-on is doing, in a word: the worst that is true of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum HealthState {
    /// Hardly asked for anything lately.
    Unknown,
    Good,
    /// It answers, mostly too late to be chosen from.
    Slow,
    /// It answers, and had no source for anything lately.
    Empty,
    /// It answers, and most of its sources don't play here, or not to the end.
    SourcesFail,
    /// It often doesn't answer.
    Failing,
    /// It refuses whatever it is asked.
    Refusing,
    /// It stopped answering.
    Down,
}

/// How often one kind of trouble came.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TroubleCount {
    pub trouble: Trouble,
    pub count: i64,
}

/// One day of an add-on.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HealthDay {
    pub asked: i64,
    pub answered: i64,
    /// How long an answer took, on average.
    pub answer_ms: Option<i64>,
}

/// A source add-on's health on this device. All but `days` is of the last [`RECENT_DAYS`].
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AddonHealth {
    pub addon_url: String,
    pub state: HealthState,
    /// Requests for sources, and how many it answered.
    pub asked: i64,
    pub answered: i64,
    /// How long an answer took, on average.
    pub answer_ms: Option<i64>,
    /// Why the others failed, the most frequent first.
    pub troubles: Vec<TroubleCount>,
    /// How many times one of its sources played, and failed.
    pub played: i64,
    pub failed: i64,
    /// How many of those that played failed later, with the film on.
    pub broke: i64,
    /// From opening a source to its picture, on average.
    pub picture_ms: Option<i64>,
    /// How long its sources were watched, and how often they stopped for data meanwhile.
    pub watched_secs: i64,
    pub stops: i64,
    /// The last [`DAYS`] of the person's days, today last.
    pub days: Vec<HealthDay>,
}

/// What a set of tallies adds up to.
#[derive(Default)]
struct Sums(BTreeMap<What, (i64, i64)>);

impl Sums {
    fn of<'a>(tallies: impl Iterator<Item = &'a Tally>) -> Self {
        let mut sums = Self::default();
        for t in tallies {
            let sum = sums.0.entry(t.what).or_default();
            *sum = (sum.0 + t.count, sum.1 + t.ms);
        }
        sums
    }

    /// The count and the time of everything that `is`.
    fn all(&self, is: impl Fn(What) -> bool) -> (i64, i64) {
        let of_it = self.0.iter().filter(|(what, _)| is(**what));
        of_it.fold((0, 0), |sum, (_, one)| (sum.0 + one.0, sum.1 + one.1))
    }

    fn count(&self, what: What) -> i64 {
        self.all(|w| w == what).0
    }

    fn average(&self, is: impl Fn(What) -> bool) -> Option<i64> {
        let (count, ms) = self.all(is);
        (count > 0).then(|| ms / count)
    }

    fn day(&self) -> HealthDay {
        let answered = self.all(What::is_answer).0;
        HealthDay {
            asked: answered + self.all(What::is_trouble).0,
            answered,
            answer_ms: self.average(What::is_answer),
        }
    }
}

/// Whether an add-on is believed to be down at `now` (Unix seconds).
pub(crate) fn is_down(failing: &[FailedTitle], now: i64) -> bool {
    let hour = now.div_euclid(HOUR_SECS);
    let lately = |f: &FailedTitle| (0..=DOWN_FOR_HOURS).contains(&(hour - f.hour));
    failing.len() >= DOWN_AFTER && failing.iter().any(lately)
}

/// The health of the add-on at `addon_url` at `now` (Unix seconds), from what was kept of it.
/// `utc_offset`: how many minutes the person's clock is ahead of UTC, for their days.
pub(crate) fn health(
    addon_url: &str,
    tallies: &[Tally],
    failing: &[FailedTitle],
    now: i64,
    utc_offset: i32,
) -> AddonHealth {
    let day_of = |at: i64| (at + i64::from(utc_offset) * 60).div_euclid(DAY_SECS);
    let today = day_of(now);
    // A clock set back leaves hours that are still to come: they are today's.
    let ago = |t: &Tally| (today - day_of(t.hour * HOUR_SECS)).max(0);
    let recent = Sums::of(tallies.iter().filter(|t| ago(t) < RECENT_DAYS));
    let days = (0..DAYS as i64).rev();
    let days = days.map(|n| Sums::of(tallies.iter().filter(|t| ago(t) == n)).day());
    let HealthDay {
        asked,
        answered,
        answer_ms,
    } = recent.day();
    let mut troubles: Vec<TroubleCount> = (recent.0.iter())
        .filter_map(|(what, (count, _))| match *what {
            What::Failed(trouble) => Some(TroubleCount {
                trouble,
                count: *count,
            }),
            _ => None,
        })
        .collect();
    troubles.sort_by_key(|t| -t.count);
    let (played, failed) = (recent.count(What::Played), recent.count(What::Dropped));
    let broke = recent.count(What::Broke);
    let share = |part: i64, all: i64| part as f64 / all.max(1) as f64;
    let refused = |f: &FailedTitle| f.trouble == Trouble::Refused;
    let state = if asked == 0 {
        HealthState::Unknown
    } else if failing.len() >= DOWN_AFTER && failing.iter().all(refused) {
        HealthState::Refusing
    } else if failing.len() >= DOWN_AFTER {
        HealthState::Down
    } else if asked >= ENOUGH_TO_FAIL && share(answered, asked) < FAILING_BELOW {
        HealthState::Failing
    } else if played + failed >= ENOUGH_PLAYS
        && share(played - broke, played + failed) < SOURCES_BELOW
    {
        HealthState::SourcesFail
    } else if asked < ENOUGH_ASKED {
        HealthState::Unknown
    } else if answered == 0 {
        HealthState::Failing
    } else if recent.count(What::Found) == 0 {
        HealthState::Empty
    } else if answer_ms.is_some_and(|ms| ms >= SLOW_MS) {
        HealthState::Slow
    } else {
        HealthState::Good
    };
    AddonHealth {
        addon_url: addon_url.to_owned(),
        state,
        asked,
        answered,
        answer_ms,
        troubles,
        played,
        failed,
        broke,
        picture_ms: recent.average(|w| w == What::Picture),
        watched_secs: recent.all(|w| w == What::Watched).1 / 1000,
        stops: recent.count(What::Stopped),
        days: days.collect(),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    const A: &str = "https://a.example/KEY/manifest.json";
    /// 2026-12-31, 21:30 in Brasília: already the next day in UTC.
    const NOW: i64 = 1_798_763_400;
    const BRASILIA: i32 = -180;

    fn tally(hours_ago: i64, what: What, count: i64, each_ms: i64) -> Tally {
        Tally {
            hour: NOW / HOUR_SECS - hours_ago,
            what,
            count,
            ms: count * each_ms,
        }
    }

    fn state(tallies: &[Tally]) -> HealthState {
        health(A, tallies, &[], NOW, BRASILIA).state
    }

    #[test]
    fn every_kind_is_stored_by_a_name_of_its_own() {
        for (what, name) in What::NAMES {
            assert_eq!((what.name(), What::named(name)), (name, Some(what)));
        }
        assert_eq!(What::named("something newer"), None);
    }

    #[test]
    fn what_an_answer_says_of_the_add_on() {
        let status = |code| Err(Error::Status(A.into(), code));
        let garbled = serde_json::from_str::<u8>("<html>").unwrap_err();
        let source = serde_json::from_value(serde_json::json!({ "url": "https://x/1" })).unwrap();
        for (answer, what) in [
            (Ok(vec![source]), What::Found),
            (Ok(vec![]), What::Nothing),
            (status(404), What::Nothing),
            (status(401), What::Failed(Trouble::Refused)),
            (status(403), What::Failed(Trouble::Refused)),
            (status(429), What::Failed(Trouble::Busy)),
            (status(502), What::Failed(Trouble::Broken)),
            (
                Err(Error::Parse(A.into(), garbled)),
                What::Failed(Trouble::Garbled),
            ),
            (
                Err(Error::TooLarge(A.into())),
                What::Failed(Trouble::Garbled),
            ),
        ] {
            assert_eq!(What::of(&answer), what, "{answer:?}");
        }
    }

    const B: &str = "https://b.example/manifest.json";

    /// A log, told in seconds from its start.
    struct Told(Log, Instant);

    impl Told {
        fn new() -> Self {
            Self(Log::default(), Instant::now())
        }

        fn hears(&mut self, who: &str, title: &str, answer: Answer, began: u64, ended: u64) {
            let at = |secs| self.1 + Duration::from_secs(secs);
            self.0
                .answered((who, title), &answer.of(), at(began), at(ended));
        }

        /// What is certain by now: of whom, about what, and whether it was a failure.
        fn tells(&mut self) -> Vec<(String, String, bool)> {
            let told = self.0.take().into_iter();
            told.map(|e| (e.addon_url, e.title, e.what.is_trouble()))
                .collect()
        }
    }

    #[derive(Clone, Copy)]
    enum Answer {
        Fine,
        /// A network's own page in place of the add-on's answer: as much as silence says.
        Lost,
        Status(u16),
    }

    impl Answer {
        fn of(self) -> Result<Vec<Stream>> {
            match self {
                Self::Fine => Ok(vec![]),
                Self::Lost => {
                    let garbled = serde_json::from_str::<u8>("<html>").unwrap_err();
                    Err(Error::Parse(A.into(), garbled))
                }
                Self::Status(code) => Err(Error::Status(A.into(), code)),
            }
        }
    }

    fn one(who: &str, title: &str, failed: bool) -> (String, String, bool) {
        (who.into(), title.into(), failed)
    }

    /// Without internet every add-on fails. None of them did: only who failed while another was
    /// being heard is to blame.
    #[test]
    fn a_failure_counts_when_somebody_else_answered_meanwhile() {
        use Answer::*;
        // Both asked at once; the other one's answer comes before this one gives up, or after.
        for order in [[(A, Lost), (B, Fine)], [(B, Fine), (A, Lost)]] {
            let mut log = Told::new();
            for ((who, answer), ended) in order.into_iter().zip([1, 20]) {
                log.hears(who, "tt1", answer, 0, ended);
            }
            let told = order.map(|(who, _)| one(who, "tt1", who == A));
            assert_eq!(log.tells(), told);
        }
    }

    /// Both ends of an outage have answers close by: just before it, and as soon as it is over.
    #[test]
    fn an_outage_blames_nobody() {
        use Answer::*;
        let mut log = Told::new();
        for who in [A, B] {
            log.hears(who, "tt1", Fine, 0, 1);
        }
        log.tells();
        for (title, when) in [("tt2", 3), ("tt2", 5), ("tt3", 9), ("tt4", 14)] {
            for who in [A, B] {
                log.hears(who, title, Lost, when, when + 1);
            }
        }
        assert!(log.tells().is_empty());
        // It is over: who answers now had nothing of its own, and is no witness of the others.
        log.hears(B, "tt5", Fine, 16, 17);
        assert_eq!(log.tells(), [one(B, "tt5", false)]);
        assert!(log.0.in_doubt());
        // Asked while it lasted, nobody answered.
        log.0.settle(false);
        assert!(log.tells().is_empty() && !log.0.in_doubt());
    }

    /// Nobody else was being asked: whether there was internet is asked afterwards.
    #[test]
    fn a_failure_in_doubt_counts_once_there_was_internet() {
        let mut log = Told::new();
        log.hears(A, "tt1", Answer::Lost, 0, 1);
        assert!(log.tells().is_empty() && log.0.in_doubt());
        log.0.settle(true);
        assert_eq!(log.tells(), [one(A, "tt1", true)]);
    }

    /// An add-on that says no was there to say it: an expired key is no outage.
    #[test]
    fn a_refusal_needs_no_witness() {
        for code in [401, 429, 503] {
            let mut log = Told::new();
            log.hears(B, "tt1", Answer::Lost, 0, 2);
            log.hears(A, "tt1", Answer::Status(code), 0, 3);
            // And it is a witness: the other one was out at the same time.
            let told = [one(B, "tt1", true), one(A, "tt1", true)];
            assert_eq!(log.tells(), told, "{code}");
        }
    }

    /// An add-on at home says "error" when it can't reach the internet itself.
    #[test]
    fn an_error_of_an_add_on_at_home_may_be_the_outage() {
        let home = "http://192.168.1.20/manifest.json";
        for (code, sure) in [(500, false), (401, true)] {
            let mut log = Told::new();
            log.hears(home, "tt1", Answer::Status(code), 0, 1);
            assert_eq!(
                (log.tells().len(), log.0.in_doubt()),
                (usize::from(sure), !sure)
            );
        }
        let mut log = Told::new();
        log.hears(home, "tt1", Answer::Status(500), 0, 1);
        log.hears(A, "tt1", Answer::Fine, 0, 2);
        assert_eq!(log.tells(), [one(home, "tt1", true), one(A, "tt1", false)]);
    }

    /// An add-on on this computer answers with the internet gone.
    #[test]
    fn an_add_on_at_home_is_no_witness() {
        for near in [
            "http://127.0.0.1:7000/manifest.json",
            "http://localhost:7000/manifest.json",
            "http://192.168.1.20/manifest.json",
            "http://[fd00::2]/manifest.json",
            "http://nas.local/manifest.json",
            "http://NAS:8080/manifest.json",
        ] {
            assert!(at_home(near), "{near}");
            let mut log = Told::new();
            log.hears(A, "tt1", Answer::Lost, 0, 3);
            log.hears(near, "tt1", Answer::Fine, 0, 4);
            assert_eq!(log.tells(), [one(near, "tt1", false)]);
            assert!(log.0.in_doubt());
        }
        for far in [
            A,
            "https://8.8.8.8/manifest.json",
            "https://[2606:4700::1]/",
        ] {
            assert!(!at_home(far), "{far}");
        }
    }

    /// One search asks twice whoever fails: it is one failure, and none when the second try works.
    #[test]
    fn a_search_fails_once() {
        use Answer::*;
        let mut log = Told::new();
        for (began, ended) in [(0, 1), (2, 3), (9, 10)] {
            log.hears(A, "tt1", Status(500), began, ended);
        }
        log.hears(A, "tt2", Status(500), 11, 12);
        assert_eq!(log.tells(), [one(A, "tt1", true), one(A, "tt2", true)]);
        log.hears(A, "tt3", Status(500), 20, 21);
        log.hears(A, "tt3", Fine, 22, 23);
        log.hears(A, "tt4", Lost, 24, 25);
        log.hears(A, "tt4", Fine, 26, 27);
        assert_eq!(log.tells(), [one(A, "tt3", false), one(A, "tt4", false)]);
        assert!(!log.0.in_doubt());
    }

    #[test]
    fn what_nobody_takes_does_not_pile_up() {
        for answer in [Answer::Fine, Answer::Lost] {
            let mut log = Told::new();
            for title in 0..MOST + 20 {
                log.hears(A, &title.to_string(), answer, 0, 1);
            }
            log.0.settle(true);
            assert_eq!(log.tells().len(), MOST);
        }
    }

    #[test]
    fn an_add_on_in_a_word() {
        use HealthState::*;
        let found = |n| tally(1, What::Found, n, 1500);
        let broken = |n| tally(2, What::Failed(Trouble::Broken), n, 200);
        assert_eq!(state(&[]), Unknown);
        assert_eq!(state(&[found(2)]), Unknown);
        assert_eq!(state(&[found(3)]), Good);
        // One failure in ten is a bad moment; three are a habit.
        assert_eq!(state(&[found(9), broken(1)]), Good);
        assert_eq!(state(&[found(7), broken(3)]), Failing);
        assert_eq!(state(&[tally(1, What::Found, 5, 6500)]), Slow);
        // A host that says "not found" to everything answers too: nothing good to say of that.
        assert_eq!(state(&[tally(1, What::Nothing, 2, 300)]), Unknown);
        assert_eq!(state(&[tally(1, What::Nothing, 3, 300)]), Empty);
        // Too few requests for a share, but it answered none.
        assert_eq!(state(&[broken(2)]), Unknown);
        assert_eq!(state(&[broken(3)]), Failing);
        let plays = |played, dropped, broke| {
            [
                found(8),
                tally(1, What::Played, played, 0),
                tally(1, What::Dropped, dropped, 0),
                tally(1, What::Broke, broke, 0),
            ]
        };
        assert_eq!(state(&plays(2, 2, 0)), Good);
        assert_eq!(state(&plays(1, 3, 0)), SourcesFail);
        assert_eq!(state(&plays(0, 3, 0)), Good, "too few to tell");
        // A picture that doesn't last is no film.
        assert_eq!(state(&plays(6, 0, 3)), Good);
        assert_eq!(state(&plays(6, 0, 6)), SourcesFail);
    }

    /// However well it did before: it failed on one title after another, and answered none since.
    #[test]
    fn an_add_on_that_stopped_answering() {
        use HealthState::*;
        let tallies = [
            tally(50, What::Found, 90, 900),
            tally(2, What::Failed(Trouble::Timeout), 3, 20_000),
        ];
        let failing = |troubles: &[Trouble]| {
            let hour = NOW / HOUR_SECS - 2;
            let failing: Vec<FailedTitle> = troubles
                .iter()
                .map(|&trouble| FailedTitle { hour, trouble })
                .collect();
            let told = health(A, &tallies, &failing, NOW, BRASILIA);
            (told.state, is_down(&failing, NOW))
        };
        use Trouble::*;
        assert_eq!(failing(&[]), (Good, false));
        assert_eq!(failing(&[Timeout; 2]), (Good, false));
        assert_eq!(failing(&[Timeout, Unreachable, Refused]), (Down, true));
        // It is there, and wants another key.
        assert_eq!(failing(&[Refused; 3]), (Refusing, true));
        // Nothing asked of it for a week: no longer said of it.
        let long_ago = [tally(24 * 8, What::Failed(Timeout), 3, 20_000)];
        let failing = [FailedTitle {
            hour: NOW / HOUR_SECS - 24 * 8,
            trouble: Timeout,
        }; 3];
        assert_eq!(health(A, &long_ago, &failing, NOW, 0).state, Unknown);
        assert!(!is_down(&failing, NOW));
    }

    #[test]
    fn the_figures_are_of_the_last_week_and_the_days_of_the_last_month() {
        let told = health(
            A,
            &[
                tally(0, What::Found, 3, 1000),
                tally(0, What::Nothing, 1, 3000),
                tally(0, What::Failed(Trouble::Busy), 1, 100),
                tally(30, What::Failed(Trouble::Timeout), 2, 20_000),
                tally(30, What::Found, 4, 1500),
                tally(1, What::Played, 3, 0),
                tally(1, What::Picture, 2, 2500),
                tally(1, What::Dropped, 1, 0),
                tally(1, What::Broke, 2, 0),
                tally(1, What::Watched, 2, 3_600_000),
                tally(1, What::Stopped, 4, 2000),
                // Ten days ago, and before anything is kept.
                tally(240, What::Failed(Trouble::Broken), 7, 50),
                tally(24 * 45, What::Found, 9, 50),
            ],
            &[],
            NOW,
            BRASILIA,
        );
        assert_eq!((told.asked, told.answered), (11, 8));
        assert_eq!(told.answer_ms, Some(1500));
        let troubles = told.troubles.iter().map(|t| (t.trouble, t.count));
        assert_eq!(
            troubles.collect::<Vec<_>>(),
            [(Trouble::Timeout, 2), (Trouble::Busy, 1)]
        );
        assert_eq!((told.played, told.failed, told.broke), (3, 1, 2));
        assert_eq!(told.picture_ms, Some(2500));
        assert_eq!((told.watched_secs, told.stops), (7200, 4));
        assert_eq!(told.days.len(), DAYS);
        let asked: Vec<i64> = told.days.iter().rev().map(|d| d.asked).collect();
        assert_eq!((asked[0], asked[1], asked[10]), (5, 6, 7));
        assert_eq!(asked.iter().sum::<i64>(), 18);
        assert_eq!(told.days[DAYS - 3], HealthDay::default());
    }

    /// An evening is one day, though midnight in London falls in the middle of it.
    #[test]
    fn days_are_the_persons() {
        let evening = [
            tally(0, What::Found, 1, 100),
            tally(2, What::Found, 1, 100),
            // A clock set back since.
            tally(-5, What::Found, 1, 100),
        ];
        let today = |offset| {
            let told = health(A, &evening, &[], NOW, offset);
            told.days[DAYS - 1].asked
        };
        assert_eq!(today(BRASILIA), 3);
        assert_eq!(today(0), 2);
    }

    /// The shape the interface reads (`AddonHealth` in packages/ui/src/lib/types.ts).
    #[test]
    fn health_has_the_shape_the_interface_reads() {
        let once = [tally(0, What::Failed(Trouble::Timeout), 1, 9)];
        let told = health(A, &once, &[], NOW, 0);
        let mut json = serde_json::to_value(&told).unwrap();
        let days = json["days"].take();
        assert_eq!(
            days[DAYS - 1],
            serde_json::json!({ "asked": 1, "answered": 0, "answerMs": null })
        );
        assert_eq!(
            json,
            serde_json::json!({
                "addonUrl": A, "state": "unknown", "asked": 1, "answered": 0, "answerMs": null,
                "troubles": [{ "trouble": "timeout", "count": 1 }], "played": 0, "failed": 0, "broke": 0,
                "pictureMs": null, "watchedSecs": 0, "stops": 0, "days": null
            })
        );
    }
}
