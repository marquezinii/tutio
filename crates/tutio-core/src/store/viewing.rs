//! The viewing log (R-LIB-14): how long each profile watched each title, by day. The pure rules
//! are in `crate::viewing`; here is what is written, erased, carried to the account and added up.
//!
//! This device's own log is in its tables; the account's copy is a few settings each device
//! writes for itself (`keys::viewing_row`), so what the others watched is read from there. An
//! app from before the log keeps those rows and never touches them.

use std::collections::HashMap;
use std::rc::Rc;

use rusqlite::{OptionalExtension, params};
use serde::Serialize;
use serde_json::{Map, Value};

use super::{Progress, Store, now};
use crate::error::{Error, Result};
use crate::keys;
use crate::taste::Facts;
use crate::types::Meta;
use crate::viewing::{
    BLOCKS, Blocks, DAY_SECS, MAX_ROWS, Played, ViewedTitle, Viewing, ViewingData, ViewingTotals,
    day_of, main_facts, merged, pack, totals, unpack, year_of,
};

/// What Settings says about a profile's log.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewingStatus {
    /// What is watched from now on is recorded.
    pub on: bool,
    /// Nothing is recorded, on any of the person's devices.
    pub empty: bool,
    /// This device is in an account, which keeps a copy.
    pub account: bool,
}

/// Erasing the log is a deletion among the seen marks, of an item no video is called: this,
/// and a title's id or [`EVERYTHING`]. Every version of the app and the server already carry
/// those to all devices, keep them for as long as one may stay away and date them after what
/// they remove.
const ERASED: &str = "viewing|";
const EVERYTHING: &str = "*";

/// The field of a profile's preferences that switches its log off (`false`; absent: on). It
/// follows the person to every device, like their language.
const SWITCH: &str = "viewing";

impl Store {
    /// Save where the player is ([`Self::save_progress`]) and what it `played` to get there.
    /// The position never fails to be saved because of the log.
    pub fn save_playback(&self, profile: i64, p: &Progress, played: Option<&Played>) -> Result<()> {
        let Some(played) = played else {
            return self.save_progress(profile, p);
        };
        // Read before the save, and never in its way.
        let before = self.progress(profile, &p.video_id).unwrap_or_default();
        let seen_at = self
            .date_of(
                "SELECT marked_at FROM watched WHERE profile_id = ?1 AND item_id = ?2",
                params![profile, p.video_id],
            )
            .unwrap_or_default();
        self.save_progress(profile, p)?;
        let title = ViewedTitle {
            meta_id: p.meta_id.clone(),
            meta_type: p.meta_type.clone(),
            name: p.name.clone(),
            facts: Facts::default(),
        };
        let finished = watched_to_the_end(before.as_ref(), seen_at, p, now());
        if let Err(e) = self.log_viewing(profile, &title, played, finished) {
            tracing::warn!(error = %e, "viewing not recorded");
        }
        Ok(())
    }

    /// Record that `profile` watched `title` until now, unless it switched the log off.
    /// `finished`: it reached the end of one of its videos.
    pub fn log_viewing(
        &self,
        profile: i64,
        title: &ViewedTitle,
        played: &Played,
        finished: bool,
    ) -> Result<()> {
        if title.meta_id.is_empty() || !self.viewing_on(profile)? {
            return Ok(());
        }
        self.atomically(|| {
            let now = now();
            let last: Option<i64> = self
                .conn
                .prepare_cached("SELECT MAX(last_at) FROM viewing WHERE profile_id = ?1")?
                .query_row([profile], |r| r.get(0))?;
            let secs = played.believable(now, last);
            let mut days = played.spread(now, secs);
            // It ended on the day it is now, even when nothing of it played today.
            let today = played.day(now);
            if finished {
                days.entry(today).or_default();
            }
            for (day, blocks) in days {
                let finished = i64::from(finished && day == today);
                self.add_viewing(profile, day, title, finished, &blocks, now)?;
            }
            Ok(())
        })
    }

    /// Add to a title's day. `last_at`: when the player was there (0: it comes from a backup).
    fn add_viewing(
        &self,
        profile: i64,
        day: i64,
        title: &ViewedTitle,
        finished: i64,
        blocks: &Blocks,
        last_at: i64,
    ) -> Result<()> {
        let here: bool = self
            .conn
            .prepare_cached(
                "SELECT EXISTS (SELECT 1 FROM viewing
                 WHERE profile_id = ?1 AND day = ?2 AND meta_id = ?3)",
            )?
            .query_row(params![profile, day, title.meta_id], |r| r.get(0))?;
        if !here {
            // First: it drops the titles no day names, as this one until its day is written.
            self.prune_viewing()?;
            self.keep_title(profile, title)?;
        }
        // After whatever was last erased, or it would go with it on the next device to hear.
        let erased: Option<i64> = self
            .conn
            .prepare_cached(
                "SELECT MAX(deleted_at) FROM tombstones WHERE profile_id = ?1
                 AND kind = 'watched' AND item_key IN (?2 || ?3, ?2 || ?4)",
            )?
            .query_row(params![profile, ERASED, EVERYTHING, title.meta_id], |r| {
                r.get(0)
            })?;
        let [b0, b1, b2, b3, b4, b5, b6, b7] = *blocks;
        self.conn
            .prepare_cached(
                "INSERT INTO viewing (profile_id, day, meta_id, finished,
                                      b0, b1, b2, b3, b4, b5, b6, b7, began_at, last_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)
                 ON CONFLICT(profile_id, day, meta_id) DO UPDATE SET
                   finished = finished + excluded.finished,
                   b0 = b0 + excluded.b0, b1 = b1 + excluded.b1, b2 = b2 + excluded.b2,
                   b3 = b3 + excluded.b3, b4 = b4 + excluded.b4, b5 = b5 + excluded.b5,
                   b6 = b6 + excluded.b6, b7 = b7 + excluded.b7,
                   last_at = MAX(last_at, excluded.last_at), dirty = 1",
            )?
            .execute(params![
                profile,
                day,
                title.meta_id,
                finished,
                b0,
                b1,
                b2,
                b3,
                b4,
                b5,
                b6,
                b7,
                super::stamp(erased),
                last_at
            ])?;
        Ok(())
    }

    /// Remember what `title` is: its name as last seen, and what this device knows about it by
    /// now, from its page or the taste of the profile. Nothing is fetched for it.
    fn keep_title(&self, profile: i64, title: &ViewedTitle) -> Result<()> {
        let known: Option<Option<String>> = self
            .conn
            .prepare_cached(
                "SELECT facts FROM viewing_titles WHERE profile_id = ?1 AND meta_id = ?2",
            )?
            .query_row(params![profile, title.meta_id], |r| r.get(0))
            .optional()?;
        let facts = match known.flatten() {
            Some(facts) => Some(facts),
            None => {
                let mut facts = self.known_facts(&title.meta_type, &title.meta_id)?;
                facts.fill(&title.facts);
                let facts = main_facts(facts);
                (facts != Facts::default())
                    .then(|| serde_json::to_string(&facts))
                    .transpose()?
            }
        };
        self.conn
            .prepare_cached(
                "INSERT INTO viewing_titles (profile_id, meta_id, meta_type, name, facts)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(profile_id, meta_id) DO UPDATE SET
                   meta_type = excluded.meta_type, name = excluded.name, facts = excluded.facts",
            )?
            .execute(params![
                profile,
                title.meta_id,
                title.meta_type,
                title.name,
                facts
            ])?;
        Ok(())
    }

    fn known_facts(&self, kind: &str, meta_id: &str) -> Result<Facts> {
        let kept: Option<String> = self
            .conn
            .prepare_cached("SELECT value FROM title_facts WHERE meta_id = ?1")?
            .query_row([meta_id], |r| r.get(0))
            .optional()?;
        let kept: Facts = kept
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default();
        let page = self.unread_title_page(kind, meta_id)?;
        let Some(page) = page.and_then(|json| serde_json::from_str::<Meta>(&json).ok()) else {
            return Ok(kept);
        };
        let mut facts = Facts::of(&page);
        facts.fill(&kept);
        Ok(facts)
    }

    /// Whether what `profile` watches is recorded.
    fn viewing_on(&self, profile: i64) -> Result<bool> {
        let prefs = self.profile_prefs(profile)?;
        Ok(prefs.get(SWITCH).and_then(Value::as_bool) != Some(false))
    }

    /// Switch `profile`'s log on or off, on all its devices. What is recorded stays until it is
    /// erased ([`Self::forget_viewing`]).
    pub fn set_viewing(&self, profile: i64, on: bool) -> Result<()> {
        let value = if on { Value::Null } else { Value::Bool(false) };
        self.save_profile_prefs(profile, Map::from_iter([(SWITCH.to_owned(), value)]))
    }

    pub fn viewing_status(&self, profile: i64) -> Result<ViewingStatus> {
        Ok(ViewingStatus {
            on: self.viewing_on(profile)?,
            empty: self.viewing_log(profile, i64::MIN, i64::MAX)?.is_empty(),
            account: self.in_an_account()?,
        })
    }

    /// Erase what was recorded of one title (`None`: of all of them), on every device of the
    /// person: what clearing the history of a title, or of everything, does to the log.
    pub fn forget_viewing(&self, profile: i64, meta_id: Option<&str>) -> Result<()> {
        self.atomically(|| {
            // Dated after everything there is to erase, whatever that device's clock says.
            let newest: Option<i64> = self.conn.query_row(
                "SELECT MAX(at) FROM (
                   SELECT MAX(updated_at) AS at FROM settings
                     WHERE key LIKE ?1 || '%' AND value <> ''
                   UNION ALL SELECT MAX(began_at) FROM viewing WHERE profile_id = ?2)",
                params![keys::VIEWING_PREFIX, profile],
                |r| r.get(0),
            )?;
            self.conn.execute(
                "INSERT INTO tombstones (profile_id, kind, item_key, deleted_at)
                 VALUES (?1, 'watched', ?2 || ?3, ?4)
                 ON CONFLICT DO UPDATE SET
                   deleted_at = MAX(excluded.deleted_at, deleted_at + 1), dirty = 1",
                params![
                    profile,
                    ERASED,
                    meta_id.unwrap_or(EVERYTHING),
                    super::stamp(newest)
                ],
            )?;
            self.settle_viewing()?;
            if !self.in_an_account()? {
                // No other device to tell: kept, the mark would erase what an account joined
                // later has of the same person.
                self.conn.execute(
                    "DELETE FROM tombstones WHERE profile_id = ?1 AND kind = 'watched'
                       AND item_key LIKE ?2 || '%'",
                    params![profile, ERASED],
                )?;
            }
            Ok(())
        })
    }

    /// Take out what was erased here or on another device: from this device's log, and from
    /// the rows of the devices that haven't heard yet.
    pub(crate) fn settle_viewing(&self) -> Result<()> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT p.id, p.uid, substr(t.item_key, length(?1) + 1), t.deleted_at
             FROM tombstones t JOIN profiles p ON p.id = t.profile_id
             WHERE t.kind = 'watched' AND t.item_key LIKE ?1 || '%'",
        )?;
        let erased: Vec<(i64, String, String, i64)> = stmt
            .query_map([ERASED], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
            })?
            .collect::<rusqlite::Result<_>>()?;
        if erased.is_empty() {
            return Ok(());
        }
        let mut gone = 0;
        for (profile, _, title, at) in &erased {
            gone += self.conn.execute(
                "DELETE FROM viewing WHERE profile_id = ?1 AND (?2 = ?3 OR meta_id = ?2)
                   AND began_at <= ?4",
                params![profile, title, EVERYTHING, at],
            )?;
        }
        if gone > 0 {
            self.prune_viewing()?;
            self.viewing_changed()?;
        }
        self.rewrite_others(|row_at, v| {
            let hit = erased.iter().any(|(_, uid, title, at)| {
                *at >= row_at
                    && **uid == *v.uid
                    && (title == EVERYTHING || *title == v.title.meta_id)
            });
            (!hit).then_some(v)
        })
    }

    /// Change the other devices' rows of the account: `change` answers what becomes of each
    /// line, given its row's date. A row this version can't read stays as it is.
    fn rewrite_others(&self, change: impl Fn(i64, Viewing) -> Option<Viewing>) -> Result<()> {
        for (key, value, at) in self.others_rows()? {
            let Some(log) = unpack(&value) else {
                continue;
            };
            let kept: Vec<Viewing> = log.iter().cloned().filter_map(|v| change(at, v)).collect();
            let row = pack(&kept);
            // Never more than one: a line only leaves, or changes a name for another as long.
            if kept != log && row.len() <= 1 {
                self.set_viewing_row(&key, &row.concat())?;
            }
        }
        Ok(())
    }

    /// Writes a row of the account's log, dated after everything erased so far: it holds none
    /// of that any more, and what it does hold must not go with it ([`Self::settle_viewing`]).
    fn set_viewing_row(&self, key: &str, value: &str) -> Result<()> {
        self.set_setting(key, value)?;
        self.conn.execute(
            "UPDATE settings SET updated_at = MAX(updated_at, COALESCE((
               SELECT MAX(deleted_at) + 1 FROM tombstones
               WHERE kind = 'watched' AND item_key LIKE ?2 || '%'), 0)) WHERE key = ?1",
            params![key, ERASED],
        )?;
        Ok(())
    }

    /// What this device calls itself in the account's log, once it has something there.
    pub(crate) fn viewing_device(&self) -> Result<Option<String>> {
        self.setting(keys::SYNC_DEVICE)
    }

    /// The other devices' rows, with their dates, those emptied left out.
    fn others_rows(&self) -> Result<Vec<(String, String, i64)>> {
        let own = self.viewing_device()?.map(|d| keys::viewing_rows(&d));
        let mut stmt = self.conn.prepare_cached(
            "SELECT key, value, updated_at FROM settings
             WHERE key LIKE ?1 || '%' AND value <> '' ORDER BY key",
        )?;
        let rows = stmt.query_map([keys::VIEWING_PREFIX], |r| {
            Ok((r.get::<_, String>(0)?, r.get(1)?, r.get(2)?))
        })?;
        let mut others = rows.collect::<rusqlite::Result<Vec<_>>>()?;
        others.retain(|(key, ..)| !own.as_ref().is_some_and(|own| key.starts_with(own)));
        Ok(others)
    }

    /// This device's log, oldest day first.
    fn own_log(&self) -> Result<Vec<Viewing>> {
        self.days_here(i64::MAX)
    }

    /// The days of this device's log nobody added to after `last`, the oldest first.
    fn days_here(&self, last: i64) -> Result<Vec<Viewing>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT p.uid, v.day, v.meta_id, v.finished,
                    v.b0, v.b1, v.b2, v.b3, v.b4, v.b5, v.b6, v.b7, t.meta_type, t.name, t.facts
             FROM viewing v JOIN profiles p ON p.id = v.profile_id
             JOIN viewing_titles t ON t.profile_id = v.profile_id AND t.meta_id = v.meta_id
             WHERE v.last_at <= ?1
             ORDER BY v.day, v.profile_id, v.meta_id",
        )?;
        let mut uids: HashMap<String, Rc<str>> = HashMap::new();
        let mut titles: HashMap<(Rc<str>, String), Rc<ViewedTitle>> = HashMap::new();
        let mut log = Vec::new();
        let mut rows = stmt.query([last])?;
        while let Some(r) = rows.next()? {
            let uid: String = r.get(0)?;
            let uid = uids
                .entry(uid)
                .or_insert_with_key(|uid| uid.as_str().into())
                .clone();
            let mut blocks = Blocks::default();
            for (i, b) in blocks.iter_mut().enumerate() {
                *b = r.get(4 + i)?;
            }
            let meta_id: String = r.get(2)?;
            let title = match titles.get(&(uid.clone(), meta_id.clone())) {
                Some(title) => title.clone(),
                None => {
                    let facts: Option<String> = r.get(6 + BLOCKS)?;
                    let title = Rc::new(ViewedTitle {
                        meta_id: meta_id.clone(),
                        meta_type: r.get(4 + BLOCKS)?,
                        name: r.get(5 + BLOCKS)?,
                        facts: facts
                            .and_then(|json| serde_json::from_str(&json).ok())
                            .unwrap_or_default(),
                    });
                    titles.insert((uid.clone(), meta_id), title.clone());
                    title
                }
            };
            log.push(Viewing {
                uid,
                day: r.get(1)?,
                title,
                finished: r.get(3)?,
                blocks,
            });
        }
        Ok(log)
    }

    /// What `profile` watched from `first` to `last` on all its devices, each title's day once.
    fn viewing_log(&self, profile: i64, first: i64, last: i64) -> Result<Vec<Viewing>> {
        let Some(uid) = self.uid_of(profile)? else {
            return Ok(Vec::new());
        };
        let mut log = self.own_log()?;
        for (_, value, _) in self.others_rows()? {
            log.extend(unpack(&value).unwrap_or_default());
        }
        log.retain(|v| *v.uid == *uid && (first..=last).contains(&v.day));
        Ok(merged(log))
    }

    /// What `profile` watched from one date to another (`2027-01-01` to `2027-12-31`, both
    /// counted), on all its devices. For the look back at 2027 (docs/domain-model.md).
    pub fn viewing_totals(&self, profile: i64, first: &str, last: &str) -> Result<ViewingTotals> {
        let day = |date| day_of(date).ok_or_else(|| Error::Invalid(format!("not a date: {date}")));
        Ok(totals(&self.viewing_log(
            profile,
            day(first)?,
            day(last)?,
        )?))
    }

    /// Forget the years before the last one, and the titles no day names any more.
    fn prune_viewing(&self) -> Result<()> {
        self.conn
            .prepare_cached("DELETE FROM viewing WHERE day < ?1")?
            .execute([first_day_kept()])?;
        self.conn
            .prepare_cached(
                "DELETE FROM viewing_titles WHERE NOT EXISTS (SELECT 1 FROM viewing v
                   WHERE v.profile_id = viewing_titles.profile_id
                     AND v.meta_id = viewing_titles.meta_id)",
            )?
            .execute([])?;
        Ok(())
    }

    // ---- the account's copy ----------------------------------------------------------------

    fn in_an_account(&self) -> Result<bool> {
        Ok(self.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM settings WHERE key LIKE ?1 || '%')",
            [keys::JOINED_PREFIX],
            |r| r.get(0),
        )?)
    }

    /// This device's rows of the account no longer say what its log does. One line marked says
    /// so for all of them ([`Self::pack_viewing`]): its own rows come back with the pull after
    /// every push, and the whole log written again each time would be for nothing.
    pub(crate) fn viewing_changed(&self) -> Result<()> {
        self.conn.execute(
            "UPDATE viewing SET dirty = 1 WHERE rowid = (SELECT MAX(rowid) FROM viewing)",
            [],
        )?;
        Ok(())
    }

    /// Bring this device's rows of the account up to its log, when it changed. Not for the
    /// profiles in `held_back`, which the account has no room for.
    pub(crate) fn pack_viewing(&self, held_back: &[String]) -> Result<()> {
        if !self.in_an_account()? {
            return Ok(());
        }
        let own = self.viewing_device()?;
        let mut saved: HashMap<String, String> = HashMap::new();
        if let Some(device) = &own {
            let mut stmt = self
                .conn
                .prepare_cached("SELECT key, value FROM settings WHERE key LIKE ?1 || '%'")?;
            saved = stmt
                .query_map([keys::viewing_rows(device)], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<rusqlite::Result<_>>()?;
        }
        let (any, changed): (bool, bool) = self.conn.query_row(
            "SELECT COUNT(*) > 0, COALESCE(MAX(dirty), 0) FROM viewing",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        if !changed && (any || saved.values().all(String::is_empty)) {
            return Ok(());
        }
        self.atomically(|| {
            let device = match own {
                Some(device) => device,
                None => {
                    let new: String =
                        self.conn
                            .query_row("SELECT lower(hex(randomblob(4)))", [], |r| r.get(0))?;
                    self.set_setting(keys::SYNC_DEVICE, &new)?;
                    new
                }
            };
            let mut log = self.own_log()?;
            log.retain(|v| !held_back.iter().any(|uid| **uid == *v.uid));
            let mut rows: Vec<(String, String)> = Vec::new();
            for year in log.chunk_by(|a, b| year_of(a.day) == year_of(b.day)) {
                let parts = pack(year);
                rows.extend(parts.into_iter().enumerate().map(|(part, value)| {
                    (
                        keys::viewing_row(&device, year_of(year[0].day), part),
                        value,
                    )
                }));
            }
            // The devices share the room there is; what doesn't fit, the oldest, stays here.
            let others = self.others_rows()?;
            let extra = (rows.len() + others.len()).saturating_sub(MAX_ROWS);
            let rows: HashMap<String, String> =
                rows.split_off(extra.min(rows.len())).into_iter().collect();
            for (key, value) in &rows {
                if saved.get(key) != Some(value) {
                    self.set_viewing_row(key, value)?;
                }
            }
            // An empty row is a deleted one (`sync::SettingRow`): what isn't needed any more,
            // and the years nobody keeps, also of a device that never came back.
            let unused = saved
                .into_iter()
                .filter(|(key, value)| !value.is_empty() && !rows.contains_key(key))
                .map(|(key, _)| key);
            let oldest = year_of(first_day_kept());
            let old = others
                .into_iter()
                .map(|(key, ..)| key)
                .filter(|key| keys::viewing_year(key).is_some_and(|year| year < oldest));
            for key in unused.chain(old).collect::<Vec<_>>() {
                self.set_viewing_row(&key, "")?;
            }
            self.conn.execute(
                "UPDATE viewing SET dirty = 0 WHERE dirty = 1 AND profile_id NOT IN (
                   SELECT id FROM profiles WHERE uid IN (SELECT value FROM json_each(?1)))",
                [serde_json::to_string(held_back)?],
            )?;
            Ok(())
        })
    }

    /// Whether a pulled seen mark's id says the log was erased ([`ERASED`]).
    pub(crate) fn is_viewing_erasure(item_id: &str) -> bool {
        item_id.starts_with(ERASED)
    }

    /// The profile `from` goes on as `to`: what it watched adds to what `to` did, and neither
    /// is recorded when `from` had switched that off.
    pub(crate) fn hand_over_viewing(&self, from: i64, to: i64) -> Result<()> {
        if !self.viewing_on(from)? {
            self.set_viewing(to, false)?;
        }
        self.conn.execute(
            "INSERT INTO viewing SELECT ?1, day, meta_id, finished, b0, b1, b2, b3, b4, b5, b6, b7,
                                        began_at, last_at, 1
             FROM viewing WHERE profile_id = ?2
             ON CONFLICT(profile_id, day, meta_id) DO UPDATE SET
               finished = finished + excluded.finished,
               b0 = b0 + excluded.b0, b1 = b1 + excluded.b1, b2 = b2 + excluded.b2,
               b3 = b3 + excluded.b3, b4 = b4 + excluded.b4, b5 = b5 + excluded.b5,
               b6 = b6 + excluded.b6, b7 = b7 + excluded.b7,
               began_at = MIN(began_at, excluded.began_at),
               last_at = MAX(last_at, excluded.last_at), dirty = 1",
            [to, from],
        )?;
        self.conn.execute(
            "UPDATE OR IGNORE viewing_titles SET profile_id = ?1 WHERE profile_id = ?2",
            [to, from],
        )?;
        self.conn
            .execute("DELETE FROM viewing WHERE profile_id = ?1", [from])?;
        // An account that is gone left its other devices' rows here, under the old profile.
        if let (Some(from), Some(to)) = (self.uid_of(from)?, self.uid_of(to)?) {
            let to: Rc<str> = to.into();
            self.rewrite_others(|_, mut v| {
                if *v.uid == *from {
                    v.uid = to.clone();
                }
                Some(v)
            })?;
        }
        Ok(())
    }

    /// Everything the log says about a profile that goes away.
    pub(super) fn erase_viewing(&self, profile: i64) -> Result<()> {
        for table in ["viewing", "viewing_titles"] {
            self.conn.execute(
                &format!("DELETE FROM {table} WHERE profile_id = ?1"),
                [profile],
            )?;
        }
        self.viewing_changed()?;
        if let Some(uid) = self.uid_of(profile)? {
            self.rewrite_others(|_, v| (*v.uid != *uid).then_some(v))?;
        }
        Ok(())
    }

    // ---- backups ---------------------------------------------------------------------------

    /// The whole log of `profile`, for a backup.
    pub(super) fn export_viewing(&self, profile: i64) -> Result<ViewingData> {
        Ok(ViewingData::of(&self.viewing_log(
            profile,
            i64::MIN,
            i64::MAX,
        )?))
    }

    /// Put back what a backup has more of than the devices: restoring one twice, or where part
    /// of it still is, counts nothing twice.
    pub(super) fn restore_viewing(&self, profile: i64, data: &ViewingData) -> Result<()> {
        if data.is_empty() {
            return Ok(());
        }
        let here: HashMap<(i64, String), Viewing> = self
            .viewing_log(profile, i64::MIN, i64::MAX)?
            .into_iter()
            .map(|v| ((v.day, v.title.meta_id.clone()), v))
            .collect();
        // Tomorrow may have come where the backup was made.
        let days = first_day_kept()..=now().div_euclid(DAY_SECS) + 1;
        for mut v in merged(data.read()) {
            if !days.contains(&v.day) {
                continue;
            }
            if let Some(known) = here.get(&(v.day, v.title.meta_id.clone())) {
                v.finished = (v.finished - known.finished).max(0);
                for (b, known) in v.blocks.iter_mut().zip(known.blocks) {
                    *b = (*b - known).max(0);
                }
            }
            if v.finished > 0 || v.secs() > 0 {
                self.add_viewing(profile, v.day, &v.title, v.finished, &v.blocks, 0)?;
            }
        }
        Ok(())
    }

    /// On joining an account: what a backup put back here before may be in it too (the copy
    /// kept on signing out, the old computer's file), and counts once.
    pub(crate) fn count_restored_once(&self) -> Result<()> {
        let restored = self.days_here(0)?;
        if restored.is_empty() || self.others_rows()?.is_empty() {
            return Ok(());
        }
        self.conn
            .execute("DELETE FROM viewing WHERE last_at <= 0", [])?;
        for p in self.profiles()? {
            let own = restored.iter().filter(|v| *v.uid == *p.uid).cloned();
            self.restore_viewing(p.id, &ViewingData::of(&own.collect::<Vec<_>>()))?;
        }
        Ok(())
    }
}

/// The log keeps this year and the one before: the first day of that one. Half a day late, so
/// that it is over everywhere.
fn first_day_kept() -> i64 {
    let year = year_of((now() - DAY_SECS / 2).div_euclid(DAY_SECS)) - 1;
    day_of(&format!("{year:04}-01-01")).unwrap_or(i64::MIN)
}

/// Whether `p` is where somebody who was watching reached the end (R-LIB-3), for the first time
/// since the video was last seen to it. Skipping to the credits isn't, nor is going back a
/// little from them.
fn watched_to_the_end(
    before: Option<&Progress>,
    seen_at: Option<i64>,
    p: &Progress,
    now: i64,
) -> bool {
    let from = before.map_or(0.0, |b| b.position_secs);
    let much = p.duration_secs / 3.0;
    p.is_finished()
        && !before.is_some_and(Progress::is_finished)
        && p.position_secs - from <= much
        && seen_at.is_none_or(|at| (now - at) as f64 >= much)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::tests::P;
    use crate::store::{ProfileData, SeenMark};
    use crate::sync::{Outbox, SettingRow};
    use crate::viewing::{ViewedDay, date_of};

    const HOUR: i64 = 3600;

    fn title(id: &str) -> ViewedTitle {
        ViewedTitle {
            meta_id: id.into(),
            meta_type: "series".into(),
            name: format!("Title {id}"),
            facts: Facts::default(),
        }
    }

    fn played(secs: i64) -> Played {
        Played {
            secs: secs as f64,
            utc_offset: 0,
        }
    }

    /// `profile` watches `id` for `secs`, long after whatever it watched before.
    fn watch(s: &Store, profile: i64, id: &str, secs: i64) {
        s.conn
            .execute("UPDATE viewing SET last_at = last_at - ?1", [HOUR])
            .unwrap();
        s.log_viewing(profile, &title(id), &played(secs), false)
            .unwrap();
    }

    /// Seconds each title has, on all the person's devices.
    fn log(s: &Store, profile: i64) -> Vec<(String, i64)> {
        let mut by: std::collections::BTreeMap<String, i64> = Default::default();
        for v in s.viewing_log(profile, i64::MIN, i64::MAX).unwrap() {
            *by.entry(v.title.meta_id.clone()).or_default() += v.secs();
        }
        by.into_iter().collect()
    }

    fn at(id: &str, secs: i64) -> (String, i64) {
        (id.to_owned(), secs)
    }

    /// A film of an hour and a half, saved at `pos`.
    fn film(pos: f64) -> Progress {
        Progress {
            duration_secs: 5400.0,
            meta_type: "movie".into(),
            ..crate::store::tests::progress("tt1", "tt1", pos)
        }
    }

    fn finished(s: &Store) -> i64 {
        s.own_log().unwrap().iter().map(|v| v.finished).sum()
    }

    #[test]
    fn a_save_adds_what_was_played_since_the_last_one() {
        let s = Store::open_in_memory().unwrap();
        s.save_playback(P, &film(60.0), Some(&played(60))).unwrap();
        // Ten seconds later by the clock, whatever the player claims: a stall, a pause or a
        // jump it didn't notice is not time watched.
        s.conn
            .execute("UPDATE viewing SET last_at = last_at - 10", [])
            .unwrap();
        s.save_playback(P, &film(3_000.0), Some(&played(500)))
            .unwrap();
        let secs = s.own_log().unwrap()[0].secs();
        assert!((70..=72).contains(&secs), "{secs}");
        assert_eq!(
            s.progress(P, "tt1").unwrap().unwrap().position_secs,
            3_000.0
        );
        // Nothing said about time: only the position (an import, the next episode queued).
        s.save_playback(P, &film(3_100.0), None).unwrap();
        s.save_playback(P, &film(3_200.0), Some(&played(0)))
            .unwrap();
        assert_eq!(s.own_log().unwrap()[0].secs(), secs);
    }

    /// Reaching the end counts each time a person gets there: not by skipping to the credits,
    /// nor again after going back a little from them.
    #[test]
    fn a_video_is_finished_when_somebody_watched_it_to_the_end() {
        let s = Store::open_in_memory().unwrap();
        let save = |pos| s.save_playback(P, &film(pos), Some(&played(10))).unwrap();
        save(600.0);
        save(5_300.0);
        assert_eq!(finished(&s), 0, "skipped to the credits");
        assert_eq!(s.seen_marks_for(P, "tt1").unwrap().len(), 1, "still seen");

        // Watched again, some other evening.
        let long_ago = |hours: i64| {
            s.conn
                .execute(
                    "UPDATE watched SET marked_at = marked_at - ?1",
                    [hours * HOUR],
                )
                .unwrap();
        };
        long_ago(48);
        for pos in [0.0, 1_700.0, 3_400.0, 4_960.0, 4_975.0] {
            save(pos);
        }
        assert_eq!(finished(&s), 1);
        // Back a scene, and to the end again.
        save(4_800.0);
        save(4_980.0);
        assert_eq!(finished(&s), 1, "the same viewing");
        save(5_400.0);
        long_ago(48);
        save(4_900.0);
        save(4_990.0);
        assert_eq!(finished(&s), 2, "a rewatch counts");
    }

    #[test]
    fn a_live_channel_counts_as_time() {
        let s = Store::open_in_memory().unwrap();
        let news = ViewedTitle {
            meta_type: "tv".into(),
            ..title("news")
        };
        s.log_viewing(P, &news, &played(600), false).unwrap();
        let day = |secs: i64| date_of(secs.div_euclid(DAY_SECS));
        let (first, last) = (day(now() - DAY_SECS), day(now() + DAY_SECS));
        let sum = s.viewing_totals(P, &first, &last).unwrap();
        assert_eq!((sum.secs, sum.titles), (600, 1));
        assert_eq!((sum.films, sum.episodes), (0, 0));
        assert_eq!(s.viewing_totals(P, &last, &last).unwrap().secs, 0);
        assert!(s.viewing_totals(P, "soon", &last).is_err());
        assert!(s.progress(P, "news").unwrap().is_none());
    }

    #[test]
    fn switched_off_nothing_more_is_recorded() {
        let s = Store::open_in_memory().unwrap();
        let bia = s.create_profile("Bia", "#fff", None).unwrap().id;
        assert_eq!(
            s.viewing_status(P).unwrap(),
            ViewingStatus {
                on: true,
                empty: true,
                account: false
            }
        );
        watch(&s, P, "tt1", 60);
        s.set_viewing(P, false).unwrap();
        watch(&s, P, "tt1", 60);
        s.save_playback(P, &film(60.0), Some(&played(60))).unwrap();
        watch(&s, bia, "tt1", 60);
        assert_eq!(log(&s, P), [at("tt1", 60)], "what there was stays");
        assert_eq!(log(&s, bia), [at("tt1", 60)], "each profile its own");
        assert_eq!(
            s.viewing_status(P).unwrap(),
            ViewingStatus {
                on: false,
                empty: false,
                account: false
            }
        );
        assert!(
            s.progress(P, "tt1").unwrap().is_some(),
            "the position stays"
        );
        s.set_viewing(P, true).unwrap();
        assert!(s.profile_prefs(P).unwrap().is_empty());
        watch(&s, P, "tt1", 60);
        assert_eq!(log(&s, P), [at("tt1", 120)]);
    }

    /// A damaged log costs the log, never the place in the film.
    #[test]
    fn a_position_is_saved_whatever_happens_to_the_log() {
        let s = Store::open_in_memory().unwrap();
        s.conn.execute_batch("DROP TABLE viewing").unwrap();
        s.save_playback(P, &film(60.0), Some(&played(60))).unwrap();
        assert_eq!(s.progress(P, "tt1").unwrap().unwrap().position_secs, 60.0);
    }

    /// What is known of the title is kept with it, from what the device already has.
    #[test]
    fn a_title_keeps_its_main_genres_and_people() {
        let s = Store::open_in_memory().unwrap();
        let page = serde_json::json!({
            "id": "tt1", "type": "series", "name": "One", "releaseInfo": "2017-2020",
            "genres": ["Crime", "Drama", "Mystery", "Thriller"],
            "cast": ["A", "B", "C", "D"], "director": ["E", "F"], "runtime": "50 min",
        });
        s.cache_put("meta|series|tt1|https://a", &page.to_string())
            .unwrap();
        s.put_title_facts(
            "tt2",
            &Facts {
                director: vec!["G".into()],
                ..Default::default()
            },
        )
        .unwrap();
        for id in ["tt1", "tt2", "tt3"] {
            watch(&s, P, id, 60);
        }
        let log = s.own_log().unwrap();
        let facts = |i: usize| &log[i].title.facts;
        assert_eq!(facts(0).genres.len(), 3);
        assert_eq!(facts(0).cast, ["A", "B", "C"]);
        assert_eq!(facts(0).director, ["E"]);
        assert_eq!(facts(0).year, Some(2017));
        assert_eq!(facts(0).minutes, None, "the account's rows don't have it");
        assert_eq!(facts(1).director, ["G"]);
        assert_eq!(*facts(2), Facts::default());
    }

    #[test]
    fn this_year_and_the_last_are_kept() {
        let s = Store::open_in_memory().unwrap();
        let first = first_day_kept();
        for (id, day) in [("old", first - 1), ("last", first)] {
            let blocks = [60; BLOCKS];
            s.add_viewing(P, day, &title(id), 0, &blocks, 0).unwrap();
        }
        watch(&s, P, "now", 60);
        let ids: Vec<String> = log(&s, P).into_iter().map(|(id, _)| id).collect();
        assert_eq!(ids, ["last", "now"]);
        let titles: i64 = s
            .conn
            .query_row("SELECT COUNT(*) FROM viewing_titles", [], |r| r.get(0))
            .unwrap();
        assert_eq!(titles, 2);
    }

    #[test]
    fn erasing_takes_a_title_or_everything_and_goes_on_recording() {
        let s = Store::open_in_memory().unwrap();
        let bia = s.create_profile("Bia", "#fff", None).unwrap().id;
        for id in ["tt1", "tt2"] {
            watch(&s, P, id, 60);
            watch(&s, bia, id, 60);
        }
        s.forget_viewing(P, Some("tt1")).unwrap();
        assert_eq!(log(&s, P), [at("tt2", 60)]);
        s.forget_viewing(P, None).unwrap();
        assert!(s.viewing_status(P).unwrap().empty);
        assert_eq!(log(&s, bia).len(), 2, "another person's stays");
        watch(&s, P, "tt1", 30);
        assert_eq!(log(&s, P), [at("tt1", 30)]);
    }

    #[test]
    fn a_title_taken_out_of_the_history_takes_its_time_along() {
        let s = Store::open_in_memory().unwrap();
        let ana = s.uid_of(P).unwrap().unwrap();
        let bia = s.create_profile("Bia", "#fff", None).unwrap().id;
        for who in [P, bia] {
            watch(&s, who, "tt1", 60);
            watch(&s, who, "tt2", 60);
        }
        s.forget_title(P, &ana, "tt1").unwrap();
        assert_eq!(log(&s, P), [at("tt2", 60)]);
        assert_eq!(log(&s, bia).len(), 2, "another person's stays");
    }

    #[test]
    fn deleting_a_profile_takes_its_log() {
        let s = Store::open_in_memory().unwrap();
        let bia = s.create_profile("Bia", "#fff", None).unwrap().id;
        watch(&s, P, "tt1", 60);
        watch(&s, bia, "tt2", 60);
        s.erase_profile(bia).unwrap();
        assert_eq!(s.own_log().unwrap().len(), 1);
        let titles: i64 = s
            .conn
            .query_row("SELECT COUNT(*) FROM viewing_titles", [], |r| r.get(0))
            .unwrap();
        assert_eq!(titles, 1);
    }

    // ---- several devices ---------------------------------------------------------------

    /// An account as the server keeps it: of each row, the newest.
    #[derive(Default)]
    struct Account(Outbox);

    impl Account {
        fn sync(&mut self, device: &Store) {
            let first = !device.in_an_account().unwrap();
            if first {
                device.mark_all_dirty().unwrap();
            }
            device
                .apply_pull("u", &self.0, &Default::default(), first)
                .unwrap();
            let out = device.outbox().unwrap();
            macro_rules! land {
                ($table:ident, $key:expr) => {
                    for row in &out.$table {
                        let key = $key;
                        match self.0.$table.iter_mut().find(|r| key(r) == key(row)) {
                            Some(kept) if kept.updated_at > row.updated_at => {}
                            Some(kept) => *kept = row.clone(),
                            None => self.0.$table.push(row.clone()),
                        }
                    }
                };
            }
            land!(profiles, |r: &crate::sync::ProfileRow| r.uid.clone());
            land!(watched, |r: &crate::sync::WatchedRow| (
                r.profile_uid.clone(),
                r.item_id.clone()
            ));
            land!(settings, |r: &SettingRow| r.key.clone());
            device.mark_pushed(&out).unwrap();
        }

        fn viewing_rows(&self) -> Vec<&SettingRow> {
            self.0
                .settings
                .iter()
                .filter(|r| keys::is_viewing(&r.key))
                .collect()
        }
    }

    fn device(name: &str) -> Store {
        let s = Store::open_in_memory().unwrap();
        s.update_profile(P, name, "#fff", None).unwrap();
        s
    }

    /// The local id of the only profile there is.
    fn only(s: &Store) -> i64 {
        let profiles = s.profiles().unwrap();
        assert_eq!(profiles.len(), 1);
        profiles[0].id
    }

    #[test]
    fn two_devices_add_up_and_never_write_each_others_rows() {
        let (pc, phone, mut account) = (device("Ana"), device("ana"), Account::default());
        watch(&pc, P, "tt1", 600);
        watch(&phone, P, "tt1", 60);
        watch(&phone, P, "tt2", 90);
        for _ in 0..2 {
            account.sync(&pc);
            account.sync(&phone);
        }
        for s in [&pc, &phone] {
            assert_eq!(log(s, only(s)), [at("tt1", 660), at("tt2", 90)]);
            assert!(!s.has_unsent().unwrap());
        }
        let own = |s: &Store| keys::viewing_rows(&s.viewing_device().unwrap().unwrap());
        assert_ne!(own(&pc), own(&phone));
        assert_eq!(account.viewing_rows().len(), 2);
        watch(&pc, only(&pc), "tt1", 40);
        let out = pc.outbox().unwrap();
        assert!(!out.settings.is_empty());
        assert!(out.settings.iter().all(|r| r.key.starts_with(&own(&pc))));
        account.sync(&pc);
        account.sync(&phone);
        assert_eq!(log(&phone, only(&phone))[0], at("tt1", 700));
        assert!(pc.outbox().unwrap().is_empty(), "the same log is sent once");
    }

    /// Without an account nothing is prepared for one.
    #[test]
    fn without_an_account_the_log_stays_here() {
        let s = device("Ana");
        watch(&s, P, "tt1", 60);
        let out = s.outbox().unwrap();
        assert!(out.settings.iter().all(|r| !keys::is_viewing(&r.key)));
        assert_eq!(s.setting(keys::SYNC_DEVICE).unwrap(), None);
    }

    /// What is erased on one device goes from all of them, also from one that watched more in
    /// the meantime or whose clock is ahead or behind, and comes back from none.
    #[test]
    fn erasing_reaches_every_device() {
        for (title_id, left) in [
            (Some("tt1"), vec![at("tt2", 90)]),
            (None, Vec::<(String, i64)>::new()),
        ] {
            let (pc, phone, mut account) = (device("Ana"), device("Ana"), Account::default());
            watch(&pc, P, "tt1", 600);
            watch(&phone, P, "tt1", 60);
            watch(&phone, P, "tt2", 90);
            for _ in 0..2 {
                account.sync(&pc);
                account.sync(&phone);
            }
            // The phone's clock is a day ahead.
            for r in &mut account.0.settings {
                if keys::is_viewing(&r.key) {
                    r.updated_at += DAY_SECS;
                }
            }
            account.sync(&pc);
            pc.forget_viewing(only(&pc), title_id).unwrap();
            assert_eq!(log(&pc, only(&pc)), left, "{title_id:?}: here");
            assert!(pc.has_unsent().unwrap());
            account.sync(&pc);
            for r in account.viewing_rows() {
                assert!(!r.value.contains("tt1"), "{title_id:?}: the account");
            }
            account.sync(&phone);
            account.sync(&pc);
            for s in [&pc, &phone] {
                assert_eq!(log(s, only(s)), left, "{title_id:?}: everywhere");
            }
            // Watched again afterwards, on the device that only heard about it.
            watch(&phone, only(&phone), "tt1", 45);
            account.sync(&phone);
            account.sync(&pc);
            account.sync(&phone);
            for s in [&pc, &phone] {
                assert!(log(s, only(s)).contains(&at("tt1", 45)), "{title_id:?}");
            }
        }
    }

    /// Erased where there is no account, only this device's log goes: signing in later doesn't
    /// take what the account has kept of the same person.
    #[test]
    fn erasing_before_joining_an_account_leaves_the_accounts_log() {
        let (pc, phone, mut account) = (device("Ana"), device("Ana"), Account::default());
        watch(&phone, P, "tt1", 60);
        account.sync(&phone);
        // In use, so its profile joins the account's by name instead of making way for it.
        pc.save_progress(P, &film(60.0)).unwrap();
        watch(&pc, P, "tt2", 90);
        pc.forget_viewing(P, None).unwrap();
        assert!(log(&pc, P).is_empty());
        for _ in 0..2 {
            account.sync(&pc);
            account.sync(&phone);
        }
        for s in [&pc, &phone] {
            assert_eq!(log(s, only(s)), [at("tt1", 60)]);
        }
    }

    /// Clearing the history on the account's page: a mark for the devices, and the rows there
    /// cut and dated after it (`forgetViewing` in site/app/src/account.mjs).
    #[test]
    fn what_the_accounts_page_erases_leaves_every_device() {
        let (pc, phone, mut account) = (device("Ana"), device("Ana"), Account::default());
        watch(&pc, P, "tt1", 600);
        watch(&pc, P, "tt2", 90);
        for _ in 0..2 {
            account.sync(&pc);
            account.sync(&phone);
        }
        // Not in the account yet when the page erases.
        watch(&phone, only(&phone), "tt1", 60);
        let uid = pc.uid_of(only(&pc)).unwrap().unwrap();
        let at_page = now() + 5;
        for r in account.0.settings.iter_mut() {
            if keys::is_viewing(&r.key) {
                let mut log = unpack(&r.value).unwrap();
                log.retain(|v| v.title.meta_id != "tt1");
                r.value = pack(&log).concat();
                r.updated_at = at_page + 1;
            }
        }
        account.0.watched.push(crate::sync::WatchedRow {
            profile_uid: uid,
            item_id: format!("{ERASED}tt1"),
            meta_id: String::new(),
            meta_type: String::new(),
            name: String::new(),
            marked_at: 0,
            updated_at: at_page,
            deleted: true,
        });
        for _ in 0..2 {
            account.sync(&phone);
            account.sync(&pc);
        }
        for s in [&pc, &phone] {
            assert_eq!(log(s, only(s)), [at("tt2", 90)]);
            assert!(!s.has_unsent().unwrap());
        }
        assert!(
            account
                .viewing_rows()
                .iter()
                .all(|r| !r.value.contains("tt1"))
        );
    }

    /// Switched off on one device, it is off on all; a profile that turned it off before
    /// joining the account keeps it off.
    #[test]
    fn the_switch_follows_the_person() {
        let (pc, phone, mut account) = (device("Ana"), device("Ana"), Account::default());
        account.sync(&pc);
        phone.set_viewing(P, false).unwrap();
        account.sync(&phone);
        account.sync(&pc);
        for s in [&pc, &phone] {
            watch(s, only(s), "tt1", 60);
            let status = s.viewing_status(only(s)).unwrap();
            assert!(!status.on && status.account);
            assert!(log(s, only(s)).is_empty());
        }
    }

    #[test]
    fn a_deleted_profile_leaves_the_accounts_log() {
        let (pc, phone, mut account) = (device("Ana"), device("Ana"), Account::default());
        let bia = pc.create_profile("Bia", "#fff", None).unwrap();
        watch(&pc, P, "tt1", 60);
        watch(&pc, bia.id, "tt2", 60);
        for _ in 0..2 {
            account.sync(&pc);
            account.sync(&phone);
        }
        let there = phone.id_of(&bia.uid).unwrap().unwrap();
        watch(&phone, there, "tt3", 60);
        account.sync(&phone);
        account.sync(&pc);
        pc.delete_profile(bia.id).unwrap();
        account.sync(&pc);
        for r in account.viewing_rows() {
            assert!(!r.value.contains(&bia.uid), "{}", r.value);
        }
        account.sync(&phone);
        account.sync(&pc);
        assert!(!phone.has_unsent().unwrap());
        assert_eq!(log(&phone, only(&phone)), [at("tt1", 60)]);
        // The row that held nothing else gives its place back.
        assert_eq!(
            account
                .viewing_rows()
                .iter()
                .filter(|r| r.value.is_empty())
                .count(),
            1
        );
    }

    fn only_named(s: &Store, name: &str) -> i64 {
        let all = s.profiles().unwrap();
        all.iter().find(|p| p.name == name).unwrap().id
    }

    /// Signing out takes the log and the device's name in it; the account keeps its copy.
    #[test]
    fn signing_out_takes_the_log_from_the_device() {
        let (pc, mut account) = (device("Ana"), Account::default());
        watch(&pc, P, "tt1", 60);
        account.sync(&pc);
        pc.forget_account("Me", &[]).unwrap();
        assert!(pc.own_log().unwrap().is_empty());
        assert!(pc.others_rows().unwrap().is_empty());
        assert_eq!(pc.setting(keys::SYNC_DEVICE).unwrap(), None);
        assert!(pc.is_pristine().unwrap());
        account.sync(&pc);
        assert_eq!(
            log(&pc, only(&pc)),
            [at("tt1", 60)],
            "back with the account"
        );
        watch(&pc, only(&pc), "tt1", 60);
        account.sync(&pc);
        assert_eq!(account.viewing_rows().len(), 2, "as another device");
        assert_eq!(log(&pc, only(&pc)), [at("tt1", 120)]);
    }

    /// The account was deleted and its two devices keep what they have, then join a new one:
    /// nothing is lost and nothing counts twice.
    #[test]
    fn a_new_account_after_a_deleted_one_counts_everything_once() {
        let (pc, phone, mut account) = (device("Ana"), device("Ana"), Account::default());
        watch(&pc, P, "tt1", 600);
        watch(&phone, P, "tt1", 60);
        for _ in 0..2 {
            account.sync(&pc);
            account.sync(&phone);
        }
        for s in [&pc, &phone] {
            s.forget_deleted_account("u").unwrap();
        }
        // The new account already has an Ana, of a third device.
        let (web, mut account) = (device("Ana"), Account::default());
        account.sync(&web);
        for _ in 0..2 {
            account.sync(&pc);
            account.sync(&phone);
            account.sync(&web);
        }
        for s in [&pc, &phone, &web] {
            assert_eq!(log(s, only(s)), [at("tt1", 660)]);
        }
    }

    /// An app from before the log lands its rows like any setting of the account, shows
    /// nothing for them, and never sends them back; nor does an erased mark change a thing.
    #[test]
    fn an_older_app_carries_the_rows_without_touching_them() {
        let (pc, mut account) = (device("Ana"), Account::default());
        watch(&pc, P, "tt1", 60);
        account.sync(&pc);
        pc.forget_viewing(only(&pc), Some("tt9")).unwrap();
        account.sync(&pc);
        let old = device("Ana");
        old.apply_profiles(&account.0.profiles).unwrap();
        old.apply_watched(&account.0.watched).unwrap();
        assert_eq!(old.apply_settings(&account.0.settings).unwrap(), 1, "owner");
        let ana = only_named(&old, "Ana");
        assert!(old.seen_marks_for(ana, "tt9").unwrap().is_empty());
        assert!(old.continue_watching(ana, 5).unwrap().is_empty());
        let out = old.outbox().unwrap();
        assert!(out.settings.is_empty(), "{:?}", out.settings);
        assert!(out.watched.is_empty(), "{:?}", out.watched);
    }

    /// A row written by a newer app is left exactly as it is, whatever is erased here.
    #[test]
    fn a_newer_apps_row_is_never_rewritten() {
        let s = device("Ana");
        let row = SettingRow {
            key: keys::viewing_row("ffffffff", 2027, 0),
            value: r#"{"v":2,"new":true}"#.into(),
            updated_at: 5,
        };
        let pulled = Outbox {
            settings: vec![row.clone()],
            ..Default::default()
        };
        s.apply_pull("u", &pulled, &Default::default(), true)
            .unwrap();
        watch(&s, P, "tt1", 60);
        s.forget_viewing(P, None).unwrap();
        assert_eq!(s.setting(&row.key).unwrap(), Some(row.value));
    }

    /// The devices share the room the account has for the log, and the newest days get it.
    #[test]
    fn the_accounts_room_goes_to_the_newest_days() {
        let s = device("Ana");
        let others: Vec<SettingRow> = (0..MAX_ROWS - 1)
            .map(|part| SettingRow {
                key: keys::viewing_row("ffffffff", year_of(first_day_kept()) + 1, part),
                value: "{}".into(),
                updated_at: 5,
            })
            .collect();
        let pulled = Outbox {
            settings: others,
            ..Default::default()
        };
        s.apply_pull("u", &pulled, &Default::default(), true)
            .unwrap();
        for day in 0..300 {
            let title = title(&format!("a-title-with-a-long-id-{day}"));
            s.add_viewing(P, first_day_kept() + day, &title, 0, &[60; BLOCKS], 0)
                .unwrap();
        }
        let sent: Vec<String> = s
            .outbox()
            .unwrap()
            .settings
            .into_iter()
            .filter(|r| keys::is_viewing(&r.key))
            .map(|r| r.value)
            .collect();
        assert_eq!(sent.len(), 1);
        assert!(sent[0].contains("a-title-with-a-long-id-299"));
        assert_eq!(log(&s, P).len(), 300, "the rest stays on the device");
        s.mark_pushed(&s.outbox().unwrap()).unwrap();
        assert!(!s.has_unsent().unwrap(), "and is not waiting to go");
    }

    /// The years nobody keeps leave the account, also of a device that never came back.
    #[test]
    fn old_years_leave_the_account() {
        let s = device("Ana");
        let old = keys::viewing_row("ffffffff", year_of(first_day_kept()) - 1, 0);
        let pulled = Outbox {
            settings: vec![SettingRow {
                key: old.clone(),
                value: "{}".into(),
                updated_at: 5,
            }],
            ..Default::default()
        };
        s.apply_pull("u", &pulled, &Default::default(), true)
            .unwrap();
        watch(&s, P, "tt1", 60);
        let out = s.outbox().unwrap();
        let row = out.settings.iter().find(|r| r.key == old).unwrap();
        assert_eq!(row.value, "");
    }

    // ---- backups -----------------------------------------------------------------------

    #[test]
    fn a_backup_carries_the_log_and_counts_nothing_twice() {
        let (pc, phone, mut account) = (device("Ana"), device("Ana"), Account::default());
        watch(&pc, P, "tt1", 600);
        watch(&phone, P, "tt1", 60);
        for _ in 0..2 {
            account.sync(&pc);
            account.sync(&phone);
        }
        let backup = pc.export().unwrap();
        assert!(backup.settings.keys().all(|k| !keys::is_viewing(k)));
        let json = serde_json::to_string(&backup).unwrap();
        let data = &serde_json::from_str::<crate::store::Backup>(&json)
            .unwrap()
            .profiles[0];

        let fresh = Store::open_in_memory().unwrap();
        for _ in 0..2 {
            fresh.merge_profile_data(P, data).unwrap();
            assert_eq!(log(&fresh, P), [at("tt1", 660)], "both devices', once");
        }
        // Where some of it still is, or more than the file knows, only the rest comes back.
        let mine = only(&pc);
        pc.merge_profile_data(mine, data).unwrap();
        assert_eq!(log(&pc, mine), [at("tt1", 660)]);
        watch(&pc, mine, "tt1", 40);
        pc.merge_profile_data(mine, data).unwrap();
        assert_eq!(log(&pc, mine), [at("tt1", 700)]);
        pc.forget_viewing(mine, None).unwrap();
        pc.merge_profile_data(mine, data).unwrap();
        assert_eq!(log(&pc, mine), [at("tt1", 660)]);
        // And it holds: what was erased before the restore doesn't take it along.
        for _ in 0..2 {
            account.sync(&pc);
            account.sync(&phone);
        }
        assert_eq!(log(&phone, only(&phone)), [at("tt1", 660)]);
    }

    /// Restored first and signed in after (a new computer, or the copy kept on signing out):
    /// what the account has too counts once, what only the file had goes up.
    #[test]
    fn a_backup_restored_before_joining_counts_once() {
        let (pc, mut account) = (device("Ana"), Account::default());
        watch(&pc, P, "tt1", 600);
        account.sync(&pc);
        watch(&pc, only(&pc), "tt1", 60);
        watch(&pc, only(&pc), "tt2", 90);
        let data = pc.export().unwrap().profiles.remove(0);

        let fresh = device("Ana");
        fresh.merge_profile_data(P, &data).unwrap();
        watch(&fresh, P, "tt3", 30);
        let all = [at("tt1", 660), at("tt2", 90), at("tt3", 30)];
        assert_eq!(log(&fresh, P), all);
        for _ in 0..2 {
            account.sync(&fresh);
        }
        assert_eq!(log(&fresh, only(&fresh)), all);
        assert_eq!(account.viewing_rows().len(), 2);
    }

    #[test]
    fn a_backup_from_before_the_log_restores_as_ever() {
        let old = r#"{"name":"Ana","library":[],"progress":[],"watched":[]}"#;
        let data: ProfileData = serde_json::from_str(old).unwrap();
        assert!(data.viewing.is_empty());
        assert!(!serde_json::to_string(&data).unwrap().contains("viewing"));
        let s = Store::open_in_memory().unwrap();
        s.merge_profile_data(P, &data).unwrap();
        assert!(s.own_log().unwrap().is_empty());
    }

    /// A file somebody edited can't make a day longer than it is, nor name one that never was.
    #[test]
    fn a_damaged_backup_adds_only_what_makes_sense() {
        let day = |date: &str, id: &str, seconds: Vec<i64>| ViewedDay {
            day: date.into(),
            meta_id: id.into(),
            finished: -4,
            seconds,
        };
        let today = date_of(now().div_euclid(DAY_SECS));
        let data = ViewingData {
            titles: vec![title("tt1")],
            days: vec![
                day(&today, "tt1", vec![i64::MAX, -5, 60, 0, 0, 0, 0, 0, 9, 9]),
                day(&today, "tt404", vec![60]),
                day("9999-12-31", "tt1", vec![60]),
                day("1999-12-31", "tt1", vec![60]),
                day("never", "tt1", vec![60]),
            ],
        };
        let s = Store::open_in_memory().unwrap();
        s.restore_viewing(P, &data).unwrap();
        let log = s.own_log().unwrap();
        assert_eq!(log.len(), 1);
        assert_eq!(log[0].blocks, [DAY_SECS, 0, 60, 0, 0, 0, 0, 0]);
        assert_eq!(log[0].finished, 0);
    }

    /// Marking a season as seen, or taking the mark away, says nothing about time watched.
    #[test]
    fn seen_marks_alone_record_nothing() {
        let s = Store::open_in_memory().unwrap();
        watch(&s, P, "tt1", 60);
        let mark = SeenMark {
            item_id: "tt1:1:1".into(),
            meta_id: "tt1".into(),
            meta_type: "series".into(),
            name: "One".into(),
            marked_at: 0,
        };
        s.set_seen_marks(P, std::slice::from_ref(&mark), true)
            .unwrap();
        s.set_seen_marks(P, &[mark], false).unwrap();
        s.remove_from_continue_watching(P, "tt1").unwrap();
        assert_eq!(log(&s, P), [at("tt1", 60)]);
        assert_eq!(finished(&s), 0);
    }
}
