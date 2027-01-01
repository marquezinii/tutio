//! Source health (R-ADD-12, `docs/source-health.md`): how each source add-on answered lately and
//! how its sources played, as this device saw it. [`Log`] hears it, `store::health` keeps it hour by
//! hour and [`health`] reads it back: the figures of the last days and, in a word, how it is doing.
//!
//! This is what happened, with its dates, for a person to read. What automatic mode believes of a
//! source is another record (`autopick::learn`), which fades, shares the blame of a failure and
//! has no dates. All it takes from here is whom not to wait for ([`is_down`]).

use std::collections::BTreeMap;
use std::time::Duration;

use serde::Serialize;

use crate::clock;
use crate::error::{Error, Result};
use crate::rt::Instant;
use crate::types::Stream;
use crate::viewing::DAY_SECS;

/// How many days are kept, and shown one by one.
pub const DAYS: usize = 30;
/// The figures and the verdict are about these last days: a server mended two weeks ago is fine.
pub const RECENT_DAYS: i64 = 7;
pub(crate) const HOUR_SECS: i64 = 3600;

/// Fewer requests than this say nothing yet.
const ENOUGH_ASKED: i64 = 3;
/// As many failures in a row, and nobody is there. One search asks a failing add-on twice: this
/// takes another search too.
const DOWN_AFTER: i64 = 3;
/// For so many hours since its last failure it is believed to be down still, and nobody with
/// something to play waits for it: an evening. The next one waits once more, as it may be back.
const DOWN_FOR_HOURS: i64 = 3;
/// It fails often when it leaves more than one in five unanswered, of at least so many.
const FAILING_BELOW: f64 = 0.8;
const ENOUGH_TO_FAIL: i64 = 5;
/// Its sources fail often when fewer than half play, of at least so many tried.
const SOURCES_BELOW: f64 = 0.5;
const ENOUGH_PLAYS: i64 = 4;
/// So many answers without one source, and it isn't that those titles are rare.
const ENOUGH_EMPTY: i64 = 10;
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
    /// A source of its failed, before its picture or after.
    Dropped,
    /// Film watched from one of its sources.
    Watched,
    /// The film stopped to wait for data.
    Stopped,
}

impl What {
    /// Each with the name it is stored under, which never changes.
    const NAMES: [(Self, &'static str); 13] = [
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
            at: clock::now(),
            what,
            count: 1,
            ms,
        }
    }
}

/// How near somebody else's answer has to be for a failure to be the add-on's own.
const AROUND: Duration = Duration::from_secs(30);
/// Nobody ever takes them: no more than this wait in memory.
const MOST: usize = 500;

/// How add-ons answered, until it is written down. A device without internet sees every one of
/// them fail, so a failure only counts when somebody answered around the same time; until then it
/// waits, and is forgotten if nobody does.
#[derive(Debug, Default)]
pub struct Log {
    /// Each with when it was heard, while it may still be this device's own doing.
    heard: Vec<(Event, Option<Instant>)>,
    /// When an add-on last gave a proper answer, to anything.
    reached: Option<Instant>,
}

impl Log {
    /// An add-on gave a proper answer: there is internet, and was a moment ago.
    pub(crate) fn reached(&mut self, now: Instant) {
        self.reached = Some(now);
        for (_, doubt) in &mut self.heard {
            doubt.take_if(|at| now.duration_since(*at) <= AROUND);
        }
    }

    /// What the add-on at `addon_url` had to say about a title's sources, after `took`.
    pub(crate) fn answered(
        &mut self,
        addon_url: &str,
        answer: &Result<Vec<Stream>>,
        took: Duration,
        now: Instant,
    ) {
        let event = Event::new(addon_url, What::of(answer), took.as_millis() as u64);
        let near = |at: Instant| now.duration_since(at) <= took + AROUND;
        let sure = !event.what.is_trouble() || self.reached.is_some_and(near);
        if self.heard.len() >= MOST {
            self.heard.remove(0);
        }
        self.heard.push((event, (!sure).then_some(now)));
    }

    /// What is certain so far, to be written down. What isn't stays a little longer.
    pub(crate) fn take(&mut self, now: Instant) -> Vec<Event> {
        let (sure, doubted): (Vec<_>, Vec<_>) = std::mem::take(&mut self.heard)
            .into_iter()
            .partition(|(_, doubt)| doubt.is_none());
        self.heard = doubted;
        self.heard
            .retain(|(_, doubt)| doubt.is_some_and(|at| now.duration_since(at) <= AROUND));
        sure.into_iter().map(|(event, _)| event).collect()
    }
}

/// How often one thing happened with an add-on in one hour.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Tally {
    /// Hours since 1970-01-01.
    pub hour: i64,
    pub what: What,
    pub count: i64,
    pub ms: i64,
    /// Of a failure: how many came since the add-on last answered.
    pub streak: i64,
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
    /// It answers, and never has a source.
    Empty,
    /// It answers, and most of its sources don't play here.
    SourcesFail,
    /// It often doesn't answer.
    Failing,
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

/// Whether an add-on is believed to be down at `now` (Unix seconds), from its failures since it
/// last answered: the hour and how many.
pub(crate) fn is_down(failures: &[(i64, i64)], now: i64) -> bool {
    let hour = now.div_euclid(HOUR_SECS);
    let lately = |(at, _): &(i64, i64)| (0..=DOWN_FOR_HOURS).contains(&(hour - at));
    failures.iter().any(lately) && failures.iter().map(|(_, n)| n).sum::<i64>() >= DOWN_AFTER
}

/// The health of the add-on at `addon_url` at `now` (Unix seconds), from what was kept of it.
/// `utc_offset`: how many minutes the person's clock is ahead of UTC, for their days.
pub(crate) fn health(addon_url: &str, tallies: &[Tally], now: i64, utc_offset: i32) -> AddonHealth {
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
    let share = |part: i64, all: i64| part as f64 / all.max(1) as f64;
    let in_a_row: i64 = tallies.iter().map(|t| t.streak).sum();
    let state = if asked == 0 {
        HealthState::Unknown
    } else if in_a_row >= DOWN_AFTER {
        HealthState::Down
    } else if asked >= ENOUGH_TO_FAIL && share(answered, asked) < FAILING_BELOW {
        HealthState::Failing
    } else if played + failed >= ENOUGH_PLAYS && share(played, played + failed) < SOURCES_BELOW {
        HealthState::SourcesFail
    } else if answered >= ENOUGH_EMPTY && recent.count(What::Found) == 0 {
        HealthState::Empty
    } else if asked < ENOUGH_ASKED {
        HealthState::Unknown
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
        picture_ms: recent.average(|w| w == What::Picture),
        watched_secs: recent.all(|w| w == What::Watched).1 / 1000,
        stops: recent.count(What::Stopped),
        days: days.collect(),
    }
}

#[cfg(test)]
mod tests {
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
            streak: 0,
        }
    }

    fn state(tallies: &[Tally]) -> HealthState {
        health(A, tallies, NOW, BRASILIA).state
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

    /// A home without internet sees every add-on fail. None of them did.
    #[test]
    fn a_failure_counts_only_when_somebody_else_answered() {
        let start = Instant::now();
        let at = |secs: u64| start + Duration::from_secs(secs);
        let took = Duration::from_secs(5);
        let down = || Err(Error::Status(A.into(), 500));
        let mut log = Log::default();
        // Nobody answers: it waits for a while, and goes.
        log.answered(A, &down(), took, at(5));
        assert!(log.take(at(6)).is_empty());
        assert!(log.take(at(60)).is_empty());
        log.reached(at(61));
        assert!(log.take(at(61)).is_empty(), "the internet came back later");
        // Somebody answered just before it failed.
        log.answered(A, &down(), took, at(70));
        assert_eq!(log.take(at(70)).len(), 1);
        // Or just after.
        log.answered(A, &down(), took, at(200));
        assert!(log.take(at(201)).is_empty());
        log.reached(at(210));
        let told = log.take(at(211));
        assert_eq!(told.len(), 1);
        assert_eq!(
            (told[0].what, told[0].ms),
            (What::Failed(Trouble::Broken), 5000)
        );
        // An answer needs no witness, and is told once.
        log.answered(A, &Ok(vec![]), took, at(900));
        assert_eq!(log.take(at(900)).len(), 1);
        assert!(log.take(at(900)).is_empty());
    }

    #[test]
    fn what_nobody_takes_does_not_pile_up() {
        let (mut log, now) = (Log::default(), Instant::now());
        for _ in 0..MOST + 20 {
            log.answered(A, &Ok(vec![]), Duration::ZERO, now);
        }
        assert_eq!(log.take(now).len(), MOST);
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
        assert_eq!(state(&[tally(1, What::Nothing, 9, 300)]), Good);
        assert_eq!(state(&[tally(1, What::Nothing, 10, 300)]), Empty);
        let plays = |played, dropped| {
            [
                found(8),
                tally(1, What::Played, played, 0),
                tally(1, What::Dropped, dropped, 0),
            ]
        };
        assert_eq!(state(&plays(2, 2)), Good);
        assert_eq!(state(&plays(1, 3)), SourcesFail);
        assert_eq!(state(&plays(0, 3)), Good, "too few to tell");
        // However well it did before: it stopped answering.
        let gone = Tally {
            streak: 3,
            ..broken(3)
        };
        assert_eq!(state(&[found(90), gone]), Down);
        // Back since, or not asked for a week: no longer said of it.
        assert_eq!(state(&[found(90), broken(3)]), Good);
        let long_gone = Tally {
            hour: gone.hour - 24 * 8,
            ..gone
        };
        assert_eq!(state(&[long_gone]), Unknown);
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
                tally(1, What::Watched, 2, 3_600_000),
                tally(1, What::Stopped, 4, 2000),
                // Ten days ago, and before anything is kept.
                tally(240, What::Failed(Trouble::Broken), 7, 50),
                tally(24 * 45, What::Found, 9, 50),
            ],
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
        assert_eq!((told.played, told.failed), (3, 1));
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
            let told = health(A, &evening, NOW, offset);
            told.days[DAYS - 1].asked
        };
        assert_eq!(today(BRASILIA), 3);
        assert_eq!(today(0), 2);
    }

    /// The shape the interface reads (`AddonHealth` in packages/ui/src/lib/types.ts).
    #[test]
    fn health_has_the_shape_the_interface_reads() {
        let told = health(A, &[tally(0, What::Failed(Trouble::Timeout), 1, 9)], NOW, 0);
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
                "troubles": [{ "trouble": "timeout", "count": 1 }], "played": 0, "failed": 0,
                "pictureMs": null, "watchedSecs": 0, "stops": 0, "days": null
            })
        );
    }
}
