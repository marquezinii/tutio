//! The viewing log (R-LIB-14): how long each profile really watched each title, day by day.
//! Pure rules: where time falls in the person's day, how a device's log is packed for the
//! account, and what a period adds up to. What is stored is in `store::viewing`.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;

use serde::{Deserialize, Serialize};

use crate::clock::iso_from_secs;
use crate::taste::Facts;

pub(crate) const DAY_SECS: i64 = 86_400;

/// The hours of a day are kept in blocks of three: enough to tell a late night from an early
/// morning, not enough to follow anyone's steps.
pub const BLOCKS: usize = 8;
const BLOCK_SECS: i64 = DAY_SECS / BLOCKS as i64;

/// Seconds in each block of the day, midnight first.
pub type Blocks = [i64; BLOCKS];

/// The most one save may add. The player saves every ten seconds, so a claim longer than this
/// is a clock that jumped, not somebody watching.
pub const MAX_SPAN_SECS: i64 = 30 * 60;

/// What the player says it played since its last save.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Played {
    /// Seconds the person spent (the clock's, not the film's: half of it at 2x), without pauses
    /// or waiting for the source.
    pub secs: f64,
    /// Minutes the person's clock is ahead of UTC now: summer time changes it by itself.
    pub utc_offset: i32,
}

impl Played {
    /// The person's clock at `now`, in seconds. No place on Earth is further from UTC.
    fn local(&self, now: i64) -> i64 {
        now + i64::from(self.utc_offset.clamp(-12 * 60, 14 * 60)) * 60
    }

    /// The person's day at `now`, counted from 1970-01-01.
    pub(crate) fn day(&self, now: i64) -> i64 {
        self.local(now).div_euclid(DAY_SECS)
    }

    /// The whole seconds to add: never more than went by since `last`, when this profile was
    /// last seen watching here (one screen plays one thing at a time). A clock set back says
    /// nothing about it.
    pub(crate) fn believable(&self, now: i64, last: Option<i64>) -> i64 {
        if !self.secs.is_finite() {
            return 0;
        }
        let room = last
            .filter(|at| *at <= now)
            // The second it was in counts for both.
            .map_or(MAX_SPAN_SECS, |at| now - at + 1);
        (self.secs.round() as i64).clamp(0, room.min(MAX_SPAN_SECS))
    }

    /// `secs` that ended at `now`, on the days and blocks they fall in.
    pub(crate) fn spread(&self, now: i64, secs: i64) -> BTreeMap<i64, Blocks> {
        let mut days = BTreeMap::new();
        let end = self.local(now);
        let mut at = end - secs;
        while at < end {
            let edge = (at.div_euclid(BLOCK_SECS) + 1) * BLOCK_SECS;
            let until = edge.min(end);
            let blocks: &mut Blocks = days.entry(at.div_euclid(DAY_SECS)).or_default();
            blocks[(at.rem_euclid(DAY_SECS) / BLOCK_SECS) as usize] += until - at;
            at = until;
        }
        days
    }
}

/// A title as the log remembers it: what a look back needs and nobody could tell a year later,
/// when the page it came from is long gone.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewedTitle {
    pub meta_id: String,
    pub meta_type: String,
    pub name: String,
    #[serde(default)]
    pub facts: Facts,
}

/// The part of `facts` the log keeps: the main genres and people.
pub(crate) fn main_facts(mut facts: Facts) -> Facts {
    facts.genres.truncate(3);
    facts.cast.truncate(3);
    facts.director.truncate(1);
    facts.episodes = 0;
    facts.minutes = None;
    facts
}

/// One title on one day, as a profile (`uid`) watched it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Viewing {
    pub uid: Rc<str>,
    pub day: i64,
    pub title: Rc<ViewedTitle>,
    /// How many of its videos reached the end.
    pub finished: i64,
    pub blocks: Blocks,
}

impl Viewing {
    pub fn secs(&self) -> i64 {
        self.blocks.iter().sum()
    }
}

/// The year a day (from 1970-01-01) falls in.
pub(crate) fn year_of(day: i64) -> i64 {
    date_of(day)[..4].parse().unwrap_or_default()
}

/// `2027-03-14`.
pub(crate) fn date_of(day: i64) -> String {
    let mut date = iso_from_secs(day * DAY_SECS);
    date.truncate(10);
    date
}

/// The day a date names, when it is one.
pub(crate) fn day_of(date: &str) -> Option<i64> {
    crate::clock::date_secs(date).map(|at| at.div_euclid(DAY_SECS))
}

// ---- the account's copy --------------------------------------------------------------------

/// The longest one row of the account may be: the server takes 8000 characters, and about 1 MB
/// for all of an account's settings, whatever the alphabet of the names in them.
const MAX_ROW_CHARS: usize = 7_800;
const MAX_ROW_BYTES: usize = 12_000;

/// The rows of the account all its devices' logs may take together. The server takes 100
/// settings, and the choices that matter (who is the main profile, each person's language) must
/// always find room next to these.
pub(crate) const MAX_ROWS: usize = 60;

/// The layout below; a row in any other is a newer app's, and is left alone.
const LAYOUT: u8 = 1;

/// A title in a row: id, type, name, year, genres, cast, director, language of origin.
type RowTitle = (
    String,
    String,
    String,
    Option<u16>,
    Vec<String>,
    Vec<String>,
    Vec<String>,
    Option<String>,
);

/// What was watched on a day, each `[title, finished, block, seconds, block, seconds…]`.
type RowDay = (i64, Vec<Vec<i64>>);

/// A row: its titles, and what each profile watched, by day.
#[derive(Deserialize)]
struct Row {
    v: u8,
    t: Vec<RowTitle>,
    p: BTreeMap<String, Vec<RowDay>>,
}

/// A row being written, always within the server's limits.
#[derive(Default)]
struct RowWriter {
    titles: Vec<String>,
    known: HashMap<String, usize>,
    people: BTreeMap<Rc<str>, Vec<(i64, Vec<String>)>>,
    chars: usize,
    bytes: usize,
}

impl RowWriter {
    /// Adds `v`; false when it doesn't fit any more (never for the first one).
    fn add(&mut self, v: &Viewing) -> bool {
        let place = self.known.get(&v.title.meta_id).copied();
        let title = match place {
            Some(_) => None,
            None => Some(title_json(&v.title)),
        };
        let mut entry = format!("[{},{}", place.unwrap_or(self.titles.len()), v.finished);
        for (block, secs) in v.blocks.iter().enumerate().filter(|(_, s)| **s > 0) {
            entry.push_str(&format!(",{block},{secs}"));
        }
        entry.push(']');
        // With the commas, and the brackets of a person or a day the row doesn't have yet.
        let days = self.people.get(&v.uid);
        let new_day = days.is_none_or(|days| days.last().is_none_or(|(day, _)| *day != v.day));
        let around =
            2 + if days.is_none() { v.uid.len() + 6 } else { 0 } + if new_day { 12 } else { 0 };
        let text = title.as_deref().unwrap_or_default();
        let chars = self.chars + text.chars().count() + entry.len() + around;
        let bytes = self.bytes + text.len() + entry.len() + around;
        if !self.people.is_empty() && (chars > MAX_ROW_CHARS || bytes > MAX_ROW_BYTES) {
            return false;
        }
        (self.chars, self.bytes) = (chars, bytes);
        if let Some(title) = title {
            self.known
                .insert(v.title.meta_id.clone(), self.titles.len());
            self.titles.push(title);
        }
        let days = self.people.entry(v.uid.clone()).or_default();
        match days.last_mut() {
            Some((day, entries)) if *day == v.day => entries.push(entry),
            _ => days.push((v.day, vec![entry])),
        }
        true
    }

    fn finish(self) -> String {
        if self.people.is_empty() {
            return String::new();
        }
        let people: Vec<String> = self
            .people
            .iter()
            .map(|(uid, days)| {
                let days: Vec<String> = days
                    .iter()
                    .map(|(day, entries)| format!("[{day},[{}]]", entries.join(",")))
                    .collect();
                format!("{}:[{}]", serde_json::json!(&**uid), days.join(","))
            })
            .collect();
        format!(
            r#"{{"v":{LAYOUT},"t":[{}],"p":{{{}}}}}"#,
            self.titles.join(","),
            people.join(",")
        )
    }
}

fn title_json(t: &ViewedTitle) -> String {
    let clip = |s: &str, max: usize| -> String { s.chars().take(max).collect() };
    let names = |all: &[String]| -> Vec<String> { all.iter().map(|n| clip(n, 60)).collect() };
    let row: RowTitle = (
        t.meta_id.clone(),
        clip(&t.meta_type, 32),
        clip(&t.name, 120),
        t.facts.year,
        names(&t.facts.genres),
        names(&t.facts.cast),
        names(&t.facts.director),
        t.facts.origin.clone(),
    );
    serde_json::to_string(&row).unwrap_or_default()
}

/// A device's log as rows of the account, in the order given; the same log always gives the
/// same rows, and a new day only touches the last one.
pub(crate) fn pack(log: &[Viewing]) -> Vec<String> {
    let mut rows = Vec::new();
    let mut row = RowWriter::default();
    for v in log {
        if !row.add(v) {
            rows.push(std::mem::take(&mut row).finish());
            row.add(v);
        }
    }
    rows.extend(Some(row.finish()).filter(|r| !r.is_empty()));
    rows
}

/// What a row of the account says, `None` when this version can't read it. Numbers no day could
/// hold are cut to what it can, and days no calendar has are left out.
pub(crate) fn unpack(value: &str) -> Option<Vec<Viewing>> {
    let row: Row = serde_json::from_str(value).ok()?;
    if row.v != LAYOUT {
        return None;
    }
    let titles: Vec<Rc<ViewedTitle>> = row
        .t
        .into_iter()
        .map(
            |(meta_id, meta_type, name, year, genres, cast, director, origin)| {
                Rc::new(ViewedTitle {
                    meta_id,
                    meta_type,
                    name,
                    facts: Facts {
                        genres,
                        cast,
                        director,
                        year,
                        origin,
                        ..Facts::default()
                    },
                })
            },
        )
        .collect();
    let mut log = Vec::new();
    for (uid, days) in row.p {
        let uid: Rc<str> = uid.into();
        for (day, entries) in days {
            if !(0..=LAST_DAY).contains(&day) {
                continue;
            }
            for entry in entries {
                let [title, finished, spent @ ..] = &entry[..] else {
                    continue;
                };
                let Some(title) = usize::try_from(*title).ok().and_then(|i| titles.get(i)) else {
                    continue;
                };
                let mut blocks = Blocks::default();
                for [block, secs] in spent.as_chunks::<2>().0 {
                    if let Some(b) = usize::try_from(*block).ok().and_then(|b| blocks.get_mut(b)) {
                        *b = (*secs).clamp(0, DAY_SECS);
                    }
                }
                log.push(Viewing {
                    uid: uid.clone(),
                    day,
                    title: title.clone(),
                    finished: (*finished).clamp(0, MAX_FINISHED),
                    blocks,
                });
            }
        }
    }
    Some(log)
}

/// More videos of one title than anyone finishes in a day: a number out of a damaged file.
const MAX_FINISHED: i64 = 500;

/// The last day a date of four digits names (9999-12-31).
const LAST_DAY: i64 = 2_932_896;

// ---- backups -------------------------------------------------------------------------------

/// The log as a backup carries it, every device's added up.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ViewingData {
    pub titles: Vec<ViewedTitle>,
    pub days: Vec<ViewedDay>,
}

/// One title on one day.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ViewedDay {
    /// `2027-03-14`, where the person was.
    pub day: String,
    pub meta_id: String,
    pub finished: i64,
    /// Seconds in each three hours of the day, midnight first.
    pub seconds: Vec<i64>,
}

impl ViewingData {
    pub fn is_empty(&self) -> bool {
        self.days.is_empty()
    }

    pub(crate) fn of(log: &[Viewing]) -> Self {
        let mut titles: BTreeMap<&str, &ViewedTitle> = BTreeMap::new();
        for v in log {
            titles.insert(&v.title.meta_id, &v.title);
        }
        Self {
            titles: titles.into_values().cloned().collect(),
            days: log
                .iter()
                .map(|v| ViewedDay {
                    day: date_of(v.day),
                    meta_id: v.title.meta_id.clone(),
                    finished: v.finished,
                    seconds: v.blocks.to_vec(),
                })
                .collect(),
        }
    }

    /// The days that make sense, whoever wrote the file.
    pub(crate) fn read(&self) -> Vec<Viewing> {
        let titles: HashMap<&str, Rc<ViewedTitle>> = self
            .titles
            .iter()
            .filter(|t| !t.meta_id.is_empty())
            .map(|t| {
                let title = ViewedTitle {
                    facts: main_facts(t.facts.clone()),
                    ..t.clone()
                };
                (t.meta_id.as_str(), Rc::new(title))
            })
            .collect();
        let uid: Rc<str> = "".into();
        self.days
            .iter()
            .filter_map(|d| {
                let mut blocks = Blocks::default();
                for (b, secs) in blocks.iter_mut().zip(&d.seconds) {
                    *b = (*secs).clamp(0, DAY_SECS);
                }
                Some(Viewing {
                    uid: uid.clone(),
                    day: day_of(&d.day)?,
                    title: titles.get(d.meta_id.as_str())?.clone(),
                    finished: d.finished.clamp(0, MAX_FINISHED),
                    blocks,
                })
            })
            .collect()
    }
}

// ---- adding up -----------------------------------------------------------------------------

/// The same title on the same day, on every device that saw it, as one.
pub(crate) fn merged(log: Vec<Viewing>) -> Vec<Viewing> {
    let mut days: BTreeMap<(i64, String), Viewing> = BTreeMap::new();
    for v in log {
        match days.entry((v.day, v.title.meta_id.clone())) {
            std::collections::btree_map::Entry::Vacant(e) => {
                e.insert(v);
            }
            std::collections::btree_map::Entry::Occupied(mut e) => {
                let sum = e.get_mut();
                sum.finished += v.finished;
                for (b, secs) in sum.blocks.iter_mut().zip(v.blocks) {
                    *b += secs;
                }
                // Whichever device knew more about it.
                if sum.title.facts.is_empty() && !v.title.facts.is_empty() {
                    sum.title = v.title;
                }
            }
        }
    }
    days.into_values().collect()
}

/// What a period of a profile's log adds up to, on all its devices.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ViewingTotals {
    /// Seconds watched.
    pub secs: i64,
    /// Different titles watched.
    pub titles: usize,
    /// Films and episodes that reached the end, each time they did.
    pub films: i64,
    pub episodes: i64,
    /// The titles that took the most time, the first one first, with their seconds.
    pub top: Vec<(ViewedTitle, i64)>,
    /// The day with the most time (`2027-03-14`), the first of them in a tie, and its seconds.
    pub longest_day: Option<(String, i64)>,
    /// Seconds in each three hours of the day, midnight first.
    pub blocks: Blocks,
}

/// Titles a period's totals name.
const TOP: usize = 10;

pub(crate) fn totals(log: &[Viewing]) -> ViewingTotals {
    let mut sum = ViewingTotals::default();
    let mut titles: BTreeMap<&str, (&ViewedTitle, i64)> = BTreeMap::new();
    let mut days: BTreeMap<i64, i64> = BTreeMap::new();
    let mut seen = BTreeSet::new();
    for v in log {
        let secs = v.secs();
        sum.secs += secs;
        for (b, secs) in sum.blocks.iter_mut().zip(v.blocks) {
            *b += secs;
        }
        match v.title.meta_type.as_str() {
            "movie" => sum.films += v.finished,
            _ => sum.episodes += v.finished,
        }
        seen.insert(v.title.meta_id.as_str());
        titles
            .entry(&v.title.meta_id)
            // The newest name wins: a title may be renamed along the year.
            .and_modify(|t| *t = (&v.title, t.1 + secs))
            .or_insert((&v.title, secs));
        *days.entry(v.day).or_default() += secs;
    }
    sum.titles = seen.len();
    let mut top: Vec<_> = titles.into_values().filter(|t| t.1 > 0).collect();
    top.sort_by_key(|t| std::cmp::Reverse(t.1));
    sum.top = top
        .into_iter()
        .take(TOP)
        .map(|(t, secs)| (t.clone(), secs))
        .collect();
    for (day, secs) in days {
        if secs > sum.longest_day.as_ref().map_or(0, |d| d.1) {
            sum.longest_day = Some((date_of(day), secs));
        }
    }
    sum
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(iso: &str) -> i64 {
        crate::clock::date_secs(iso).unwrap()
    }

    fn played(secs: f64, utc_offset: i32) -> Played {
        Played { secs, utc_offset }
    }

    fn title(id: &str, kind: &str) -> Rc<ViewedTitle> {
        Rc::new(ViewedTitle {
            meta_id: id.into(),
            meta_type: kind.into(),
            name: format!("Title {id}"),
            facts: Facts::default(),
        })
    }

    fn viewing(day: &str, title: &Rc<ViewedTitle>, block: usize, secs: i64) -> Viewing {
        let mut blocks = Blocks::default();
        blocks[block] = secs;
        Viewing {
            uid: "ana".into(),
            day: day_of(day).unwrap(),
            title: title.clone(),
            finished: 0,
            blocks,
        }
    }

    /// The day and its hours are the person's: 1h30 in Greenwich is the evening before in
    /// São Paulo and the morning in Tokyo.
    #[test]
    fn time_falls_on_the_persons_own_day() {
        let now = at("2027-03-15T01:30:00Z");
        for (offset, day, block) in [
            (0, "2027-03-15", 0),
            (-180, "2027-03-14", 7),
            (540, "2027-03-15", 3),
        ] {
            let spent = played(600.0, offset).spread(now, 600);
            assert_eq!(spent.len(), 1, "{offset}");
            let blocks = spent[&day_of(day).unwrap()];
            assert_eq!(blocks[block], 600, "{offset}: {blocks:?}");
        }
        // A clock nobody has on Earth is brought back to one somebody does.
        assert_eq!(played(1.0, 99_999).day(now), played(1.0, 14 * 60).day(now));
    }

    /// Across midnight, the end of a month and of a year, each side keeps its own seconds.
    #[test]
    fn midnight_splits_what_was_played_around_it() {
        for (now, before, after) in [
            ("2027-03-15T00:00:40Z", "2027-03-14", "2027-03-15"),
            ("2027-03-01T00:00:40Z", "2027-02-28", "2027-03-01"),
            ("2028-03-01T00:00:40Z", "2028-02-29", "2028-03-01"),
            ("2028-01-01T00:00:40Z", "2027-12-31", "2028-01-01"),
        ] {
            let spent = played(0.0, 0).spread(at(now), 100);
            assert_eq!(spent[&day_of(before).unwrap()][7], 60, "{now}");
            assert_eq!(spent[&day_of(after).unwrap()][0], 40, "{now}");
        }
        assert!(played(0.0, 0).spread(at("2027-01-01"), 0).is_empty());
        assert_eq!(year_of(day_of("2027-12-31").unwrap()), 2027);
        assert_eq!(year_of(day_of("2028-01-01").unwrap()), 2028);
    }

    /// The hour the clocks go back happens twice: both times count, on the same day and with
    /// the block each clock said.
    #[test]
    fn a_clock_change_loses_nothing() {
        // Lisbon, 2027-10-31: 01:00 UTC is 02:00 summer time, then 01:00 again.
        let before = played(600.0, 60).spread(at("2027-10-31T00:59:00Z"), 600);
        let after = played(600.0, 0).spread(at("2027-10-31T01:20:00Z"), 600);
        let day = day_of("2027-10-31").unwrap();
        assert_eq!((before[&day][0], after[&day][0]), (600, 600));
    }

    /// What a save adds can't be more than went by since the last one, nor half an hour, nor
    /// anything that isn't a number of seconds.
    #[test]
    fn a_save_never_adds_more_than_went_by() {
        let now = 1_000_000;
        let believe = |secs, last| played(secs, 0).believable(now, last);
        assert_eq!(believe(10.0, Some(now - 10)), 10);
        assert_eq!(believe(500.0, Some(now - 10)), 11);
        assert_eq!(believe(9_999.0, None), MAX_SPAN_SECS);
        assert_eq!(believe(9_999.0, Some(now - 86_400)), MAX_SPAN_SECS);
        // The clock was set back: when it last saw them says nothing.
        assert_eq!(believe(10.0, Some(now + 3_600)), 10);
        for bad in [-5.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(believe(bad, None), 0, "{bad}");
        }
    }

    #[test]
    fn a_packed_log_reads_back_the_same() {
        let dark = Rc::new(ViewedTitle {
            meta_id: "tt5753856".into(),
            meta_type: "series".into(),
            name: "Dark \"1\" ダーク".into(),
            facts: Facts {
                genres: vec!["Crime".into(), "Drama".into()],
                cast: vec!["Louis Hofmann".into()],
                director: vec![],
                year: Some(2017),
                origin: Some("de".into()),
                ..Facts::default()
            },
        });
        let news = title("news", "tv");
        let mut twice = viewing("2027-03-15", &dark, 6, 2_400);
        twice.blocks[7] = 900;
        twice.finished = 2;
        let mut leo = viewing("2027-03-15", &dark, 1, 60);
        leo.uid = "leo".into();
        let log = vec![
            viewing("2027-03-14", &news, 2, 60),
            viewing("2027-03-15", &news, 2, 90),
            twice,
            leo,
        ];
        let rows = pack(&log);
        assert_eq!(rows, [SAMPLE_ROW]);
        assert_eq!(unpack(&rows[0]).unwrap(), log);
        assert!(pack(&[]).is_empty());
    }

    /// As devices already keep it in the account: changing it needs a layout of its own. The
    /// account's web page reads this same one (`scripts/account-page.test.mjs`).
    #[rustfmt::skip]
    const SAMPLE_ROW: &str = r#"{"v":1,"t":[["news","tv","Title news",null,[],[],[],null],["tt5753856","series","Dark \"1\" ダーク",2017,["Crime","Drama"],["Louis Hofmann"],[],"de"]],"p":{"ana":[[20891,[[0,0,2,60]]],[20892,[[0,0,2,90],[1,2,6,2400,7,900]]]],"leo":[[20892,[[1,0,1,60]]]]}}"#;

    /// Rows come from other devices: one from a newer app, or a damaged one, is not guessed at,
    /// and no number in them can be more than a day has.
    #[test]
    fn a_row_that_cannot_be_read_is_left_alone() {
        for bad in ["", "{", "[]", r#"{"v":2,"t":[],"p":{}}"#, r#"{"v":1}"#] {
            assert!(unpack(bad).is_none(), "{bad}");
        }
        let odd = r#"{"v":1,"t":[["tt1","movie","One",null,[],[],[],null]],
            "p":{"ana":[[20000,[[0,-3,1,999999,9,5,2],[7,1,1,10],[0],[-1,1]]]]}}"#;
        let log = unpack(odd).unwrap();
        assert_eq!(log.len(), 1);
        assert_eq!((log[0].finished, log[0].secs()), (0, DAY_SECS));
        // A day out of any calendar would overflow as a date, in a backup of the log.
        for day in [-1, LAST_DAY + 1, i64::MAX] {
            let row = SAMPLE_ROW.replace("20891", &day.to_string());
            assert_eq!(unpack(&row).unwrap().len(), 3, "{day}");
        }
        assert_eq!(date_of(LAST_DAY), "9999-12-31");
    }

    /// Somebody who watches three titles and an hour and a half of each every day, all year:
    /// a series for the month, a new film every third day and the news.
    fn heavy_year(person: usize, year: i64) -> Vec<Viewing> {
        let first = day_of(&format!("{year}-01-01")).unwrap();
        let uid: Rc<str> = format!("{person}").repeat(32).into();
        let mut log = Vec::new();
        for day in 0..365 {
            for id in [
                format!("tt{person}1{:05}", day / 30),
                format!("tt{person}2{:05}", day / 3),
                format!("tt{person}300000"),
            ] {
                let title = ViewedTitle {
                    name: format!("A title with a name this long {id}"),
                    facts: Facts {
                        genres: vec!["Adventure".into(), "Documentary".into(), "Drama".into()],
                        cast: vec![
                            "Someone Withalongname".into(),
                            "Another Person".into(),
                            "The Third Of Them".into(),
                        ],
                        director: vec!["Whoever Directed It".into()],
                        year: Some(2027),
                        origin: Some("ko".into()),
                        ..Facts::default()
                    },
                    ..(*title(&id, "series")).clone()
                };
                let mut v = viewing("2027-01-01", &Rc::new(title), 6, 4_567);
                v.blocks[7] = 1_234;
                v.finished = 2;
                v.day = first + day;
                v.uid = uid.clone();
                log.push(v);
            }
        }
        log
    }

    /// Two years of a heavy viewer, or one of a household of four of them, find room in the
    /// part of the account the log may take, and no row passes what the server accepts.
    #[test]
    fn heavy_viewers_stay_far_below_the_accounts_limits() {
        let mut one = pack(&heavy_year(1, 2027));
        one.extend(pack(&heavy_year(1, 2028)));
        let mut household: Vec<Viewing> = (0..4).flat_map(|p| heavy_year(p, 2027)).collect();
        household.sort_by_key(|v| v.day);
        let household = pack(&household);
        assert!(one.len() <= 25, "{} rows", one.len());
        assert!(household.len() <= 45, "{} rows", household.len());
        for row in one.iter().chain(&household) {
            assert!(row.chars().count() <= 8_000, "{}", row.chars().count());
        }
        const { assert!(MAX_ROWS * MAX_ROW_BYTES < 1_048_576 * 3 / 4) };
    }

    /// Names in an alphabet of three bytes a letter can't take the account's room either.
    #[test]
    fn rows_are_limited_in_bytes_too() {
        let log: Vec<Viewing> = (0..400)
            .map(|i| {
                let t = Rc::new(ViewedTitle {
                    name: "進撃の巨人".repeat(8),
                    ..(*title(&format!("tt{i}"), "series")).clone()
                });
                viewing("2027-01-01", &t, 0, 60)
            })
            .collect();
        let rows = pack(&log);
        assert!(rows.iter().all(|r| r.len() <= 12_100), "{}", rows[0].len());
        let read: usize = rows.iter().map(|r| unpack(r).unwrap().len()).sum();
        assert_eq!(read, log.len());
    }

    /// A new day changes the last row only: the others don't travel again.
    #[test]
    fn a_new_day_only_touches_the_last_row() {
        let mut log: Vec<Viewing> = (0..900)
            .map(|i| {
                let mut v = viewing(
                    "2027-01-01",
                    &title(&format!("tt{}", i / 9), "movie"),
                    0,
                    60,
                );
                v.day += i;
                v
            })
            .collect();
        let before = pack(&log);
        assert!(before.len() > 1);
        let mut last = log[899].clone();
        last.day += 1;
        log.push(last);
        let after = pack(&log);
        assert_eq!(before[..before.len() - 1], after[..before.len() - 1]);
        assert_ne!(before.last(), after.get(before.len() - 1));
    }

    #[test]
    fn a_period_adds_up() {
        let (film, dark, news) = (
            title("tt1", "movie"),
            title("tt2", "series"),
            title("n", "tv"),
        );
        let mut seen = viewing("2027-03-14", &film, 7, 7_000);
        seen.finished = 1;
        let mut again = viewing("2027-12-31", &film, 7, 3_000);
        again.finished = 1;
        let mut episodes = viewing("2027-03-14", &dark, 6, 9_000);
        episodes.finished = 3;
        let log = merged(vec![
            seen,
            again,
            episodes.clone(),
            // The same evening, on the phone.
            episodes,
            viewing("2027-05-01", &news, 2, 600),
        ]);
        let sum = totals(&log);
        assert_eq!(sum.secs, 28_600);
        assert_eq!((sum.titles, sum.films, sum.episodes), (3, 2, 6));
        let top: Vec<(&str, i64)> = sum
            .top
            .iter()
            .map(|(t, s)| (t.meta_id.as_str(), *s))
            .collect();
        assert_eq!(top, [("tt2", 18_000), ("tt1", 10_000), ("n", 600)]);
        assert_eq!(sum.longest_day, Some(("2027-03-14".into(), 25_000)));
        assert_eq!(sum.blocks, [0, 0, 600, 0, 0, 0, 18_000, 10_000]);
        assert_eq!(totals(&[]), ViewingTotals::default());
    }
}
