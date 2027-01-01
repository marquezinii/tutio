//! The response cache (catalogs and title pages) and per-add-on source statistics.

use rusqlite::{OptionalExtension, params};

use super::{Store, now};
use crate::autopick::habits::{Habits, Leaning};
use crate::autopick::learn::{Format, Heard, NETWORK_MARK};
use crate::autopick::{AddonStat, History, SourceStat};
use crate::error::Result;
use crate::keys;

/// An addon's record halves in a month without new attempts.
const ADDON_HALF_LIFE: i64 = 30 * 24 * 3600;
/// A link's record halves in three days: a torrent with no peers tonight may have some next
/// week, and a debrid service that was down comes back.
const SOURCE_HALF_LIFE: i64 = 3 * 24 * 3600;

/// What a person picks by hand counts half after three months without another pick.
const HABIT_HALF_LIFE: i64 = 90 * 24 * 3600;
/// A network nobody was on for this long is forgotten: the holidays' house is there next year,
/// the airport's isn't.
const NETWORKS_KEPT: i64 = 400 * 24 * 3600;

/// Runs at every start, so it goes by the index (v23): the date is stored after the value, and
/// without it every cached page would be read from disk to find the old ones.
const PRUNE: &str = "DELETE FROM cache WHERE fetched_at < ?1";

/// How much of a record `age_secs` old still counts (1 when new, ½ after `half_life`).
/// A clock moved back counts as new.
fn faded(age_secs: i64, half_life: i64) -> f64 {
    0.5f64.powf(age_secs.max(0) as f64 / half_life as f64)
}

impl Store {
    // ---- response cache -----------------------------------------------------

    /// Cached JSON for `key` and its age in seconds.
    pub fn cache_get(&self, key: &str) -> Result<Option<(String, i64)>> {
        Ok(self
            .conn
            .query_row(
                "SELECT value, fetched_at FROM cache WHERE key = ?1",
                [key],
                |r| Ok((r.get::<_, String>(0)?, now() - r.get::<_, i64>(1)?)),
            )
            .optional()?)
    }

    pub fn cache_put(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO cache (key, value, fetched_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, fetched_at = excluded.fetched_at",
            params![key, value, now()],
        )?;
        Ok(())
    }

    /// The keys of the title pages kept here (`calendar::title_page_key`), without reading them.
    pub fn title_page_keys(&self) -> Result<Vec<String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT key FROM cache WHERE key >= 'meta|' AND key < 'meta}'")?;
        let rows = stmt.query_map([], |r| r.get(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Forget every cached catalog and title page (they are fetched again on demand), and what
    /// the Discover page gathered from them. What a profile said there stays.
    pub fn cache_clear(&self) -> Result<usize> {
        self.conn
            .execute_batch("DELETE FROM taste_pool; DELETE FROM title_facts;")?;
        Ok(self.conn.execute("DELETE FROM cache", [])?)
    }

    /// Drop cache entries older than `max_age_secs` (called at startup).
    pub fn cache_prune(&self, max_age_secs: i64) -> Result<usize> {
        Ok(self.conn.execute(PRUNE, [now() - max_age_secs])?)
    }

    // ---- automatic source choice: what played here ----------------------------------

    /// What this device remembers about addons and links, faded with time: an addon's record
    /// halves every [`ADDON_HALF_LIFE`] without new attempts, a link's every [`SOURCE_HALF_LIFE`].
    /// Without the fading, an addon that failed a few times and so is never tried first again
    /// would never get the chance to show it works now. With what `profile` picks by hand.
    pub fn source_history(&self, profile: i64) -> Result<History> {
        let now = now();
        let mut history = History::default();
        let mut stmt = self
            .conn
            .prepare("SELECT addon, ok, fail, avg_ms, updated_at FROM source_stats")?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, record(r, 1, now)?)))?;
        history.addons = rows.collect::<Result<_, _>>()?;
        let mut stmt = self
            .conn
            .prepare("SELECT link, ok, fail, updated_at FROM link_stats")?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, f64>(1)?,
                r.get::<_, f64>(2)?,
                r.get::<_, i64>(3)?,
            ))
        })?;
        for row in rows {
            let (link, ok, fail, at) = row?;
            let k = faded(now - at, SOURCE_HALF_LIFE);
            history.sources.insert(
                link,
                SourceStat {
                    ok: ok * k,
                    fail: fail * k,
                },
            );
        }
        let mut stmt = self.conn.prepare(
            "SELECT trait, mean, var, updated_at FROM source_habits WHERE profile_id = ?1",
        )?;
        let rows = stmt.query_map([profile], |r| {
            let leaning = Leaning {
                mean: r.get(1)?,
                var: r.get(2)?,
            };
            let k = faded(now - r.get::<_, i64>(3)?, HABIT_HALF_LIFE);
            Ok((r.get(0)?, leaning.faded(k)))
        })?;
        history.habits = Habits {
            leanings: rows.collect::<Result<_, _>>()?,
        };
        Ok(history)
    }

    /// Adds what a play taught to the records it touches (`autopick::learn` says which). The
    /// counts each had are faded to now first, as [`Self::source_history`] reads them, so an
    /// addon that was broken last month gets a fair chance again.
    pub fn record_heard(&self, lessons: &[(String, Heard)]) -> Result<()> {
        let now = now();
        self.atomically(|| {
            for (key, heard) in lessons {
                let old: Option<AddonStat> = self
                    .conn
                    .query_row(
                        "SELECT ok, fail, avg_ms, updated_at FROM source_stats WHERE addon = ?1",
                        [key],
                        |r| record(r, 0, now),
                    )
                    .optional()?;
                let new = old.unwrap_or_default().after(*heard);
                self.conn.execute(
                    "INSERT INTO source_stats (addon, ok, fail, avg_ms, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5)
                     ON CONFLICT(addon) DO UPDATE SET
                       ok = excluded.ok, fail = excluded.fail, avg_ms = excluded.avg_ms,
                       updated_at = excluded.updated_at",
                    params![key, new.ok, new.fail, new.avg_ms, now],
                )?;
            }
            Ok(())
        })
    }

    /// The formats automatic mode learned to avoid on this device get another chance: who decodes them
    /// changed, or is to be found out anew.
    pub(super) fn forget_formats(&self) -> Result<()> {
        for format in Format::ALL {
            self.conn
                .execute("DELETE FROM source_stats WHERE addon = ?1", [format.key()])?;
        }
        Ok(())
    }

    /// Keeps what Decoder AutoTune `learned` of this computer. Learned on another graphics card or
    /// driver, it starts over, and so do the formats.
    pub fn keep_decoding(&self, learned: &str) -> Result<()> {
        let machine = |json: &str| -> Option<String> {
            let kept: serde_json::Value = serde_json::from_str(json).ok()?;
            Some(kept["machine"].as_str()?.to_owned())
        };
        self.atomically(|| {
            let before = self.setting(keys::DECODER)?;
            if before.is_some_and(|b| !b.is_empty() && machine(&b) != machine(learned)) {
                self.forget_formats()?;
            }
            self.set_setting(keys::DECODER, learned)
        })
    }

    /// Tutio closes as it should: the film that was just opening took nothing down, though its
    /// player may be gone before it can say so.
    pub fn closed_well(&self) -> Result<()> {
        let kept = self.setting(keys::DECODER)?.unwrap_or_default();
        let Ok(mut kept) = serde_json::from_str::<serde_json::Value>(&kept) else {
            return Ok(());
        };
        match kept.as_object_mut().and_then(|k| k.remove("opening")) {
            Some(_) => self.set_setting(keys::DECODER, &kept.to_string()),
            None => Ok(()),
        }
    }

    /// Keeps what a pick by hand changed of what `profile` likes (`autopick::habits_after`).
    pub fn save_source_habits(&self, profile: i64, changed: &[(String, Leaning)]) -> Result<()> {
        self.atomically(|| {
            for (what, leaning) in changed {
                self.conn.execute(
                    "INSERT INTO source_habits (profile_id, trait, mean, var, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5)
                     ON CONFLICT(profile_id, trait) DO UPDATE SET
                       mean = excluded.mean, var = excluded.var, updated_at = excluded.updated_at",
                    params![profile, what, leaning.mean, leaning.var, now()],
                )?;
            }
            Ok(())
        })
    }

    /// Record how one link (a [`source_key`](crate::autopick::source_key)) went. The counts it
    /// had are faded to now first, so they stay comparable whenever they are read.
    pub fn record_source_attempt(&self, link: &str, ok: bool) -> Result<()> {
        if link.is_empty() {
            return Ok(());
        }
        let now = now();
        let old: Option<(f64, f64, i64)> = self
            .conn
            .query_row(
                "SELECT ok, fail, updated_at FROM link_stats WHERE link = ?1",
                [link],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let (ok_n, fail_n) = old
            .map(|(o, f, at)| {
                let k = faded(now - at, SOURCE_HALF_LIFE);
                (o * k, f * k)
            })
            .unwrap_or_default();
        // A link that plays again is forgiven its old failures at once.
        let (ok_n, fail_n) = if ok {
            (ok_n + 1.0, fail_n * 0.25)
        } else {
            (ok_n, fail_n + 1.0)
        };
        self.conn.execute(
            "INSERT INTO link_stats (link, ok, fail, updated_at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(link) DO UPDATE SET
               ok = excluded.ok, fail = excluded.fail, updated_at = excluded.updated_at",
            params![link, ok_n, fail_n, now],
        )?;
        Ok(())
    }

    /// Drop the records of links, and of the servers behind add-ons, nobody played for
    /// `max_age_secs` (called at startup), those of networks long gone ([`NETWORKS_KEPT`]), and the
    /// days of an add-on's health no longer shown. What was learned of an add-on itself stays.
    pub fn prune_source_records(&self, max_age_secs: i64) -> Result<usize> {
        let before = now() - max_age_secs;
        let servers = self.conn.execute(
            "DELETE FROM source_stats WHERE CASE instr(addon, ?3) WHEN 1 THEN updated_at < ?4
               ELSE updated_at < ?1 AND instr(addon, ?2) > 0 END",
            params![
                before,
                crate::autopick::SERVER_MARK,
                NETWORK_MARK,
                now() - NETWORKS_KEPT
            ],
        )?;
        let links = self
            .conn
            .execute("DELETE FROM link_stats WHERE updated_at < ?1", [before])?;
        Ok(links + servers + self.prune_health()?)
    }

    pub fn clear_source_history(&self) -> Result<()> {
        self.conn.execute("DELETE FROM source_stats", [])?;
        self.conn.execute("DELETE FROM link_stats", [])?;
        self.conn.execute("DELETE FROM source_habits", [])?;
        self.conn.execute("DELETE FROM source_health", [])?;
        self.conn.execute("DELETE FROM source_failing", [])?;
        Ok(())
    }
}

/// A row's `ok, fail, avg_ms, updated_at` (from column `first`) as the record they are `now`.
fn record(r: &rusqlite::Row<'_>, first: usize, now: i64) -> rusqlite::Result<AddonStat> {
    let k = faded(now - r.get::<_, i64>(first + 3)?, ADDON_HALF_LIFE);
    Ok(AddonStat {
        ok: r.get::<_, f64>(first)? * k,
        fail: r.get::<_, f64>(first + 1)? * k,
        avg_ms: r.get(first + 2)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ME: i64 = crate::store::SEEDED_PROFILE;

    fn heard(s: &Store, key: &str, ok: bool, ms: u64) {
        let lesson = (key.to_owned(), Heard::of(ok, ms));
        s.record_heard(&[lesson]).unwrap();
    }

    /// A new graphics card may well decode what the old one couldn't.
    #[test]
    fn formats_get_another_chance_when_decoding_is_learned_anew() {
        let s = Store::open_in_memory().unwrap();
        let avoided = |s: &Store| {
            heard(s, "#2160", false, 0);
            heard(s, "https://a", false, 0);
        };
        let knows = |s: &Store| {
            let h = s.source_history(ME).unwrap();
            assert!(
                h.addons.contains_key("https://a"),
                "no add-on's record goes"
            );
            h.addons.contains_key("#2160")
        };
        avoided(&s);
        let old = r#"{"machine":"old","kinds":{}}"#;
        s.keep_decoding(old).unwrap();
        assert!(knows(&s), "the first time there is nothing to start over");
        s.keep_decoding(r#"{"machine":"old","kinds":{"av1 2160 30":{"cpu":true}}}"#)
            .unwrap();
        assert!(knows(&s));
        s.keep_decoding(r#"{"machine":"new","kinds":{}}"#).unwrap();
        assert!(!knows(&s));
        // "Test again", in Settings: at once, or the next title would still be chosen without them.
        avoided(&s);
        s.set_setting(keys::DECODER, "").unwrap();
        assert!(!knows(&s));
        s.keep_decoding(old).unwrap();
        assert_eq!(s.setting(keys::DECODER).unwrap().as_deref(), Some(old));
        // What the processor alone didn't keep up with says nothing once the graphics card is back.
        let switch = |on: bool| {
            let changes = serde_json::json!({ "hwdec": on });
            s.save_player_prefs(ME, changes.as_object().unwrap().clone())
                .unwrap();
        };
        switch(false);
        avoided(&s);
        switch(false);
        assert!(knows(&s));
        switch(true);
        assert!(!knows(&s));
    }

    #[test]
    fn closing_in_the_middle_of_an_opening_is_no_crash() {
        let s = Store::open_in_memory().unwrap();
        let kept = || {
            let json = s.setting(keys::DECODER).unwrap()?;
            Some(serde_json::from_str::<serde_json::Value>(&json).unwrap())
        };
        s.closed_well().unwrap();
        assert_eq!(kept(), None);
        let learned =
            serde_json::json!({ "machine": "this", "kinds": { "av1 2160 30": { "cpu": true } } });
        let mut opening = learned.clone();
        opening["opening"] = serde_json::json!({ "kind": "hevc 2160 30", "times": 1 });
        for json in [opening, learned.clone()] {
            s.keep_decoding(&json.to_string()).unwrap();
            s.closed_well().unwrap();
            assert_eq!(kept().as_ref(), Some(&learned));
        }
    }

    #[test]
    fn cache_round_trip_and_prune() {
        let s = Store::open_in_memory().unwrap();
        assert!(s.cache_get("k").unwrap().is_none());
        s.cache_put("k", "[1]").unwrap();
        let (v, age) = s.cache_get("k").unwrap().unwrap();
        assert_eq!(v, "[1]");
        assert!(age <= 1);
        assert_eq!(
            s.cache_prune(-10).unwrap(),
            1,
            "everything is older than the future"
        );
    }

    #[test]
    fn pruning_reads_only_what_is_old() {
        let s = Store::open_in_memory().unwrap();
        let plan: String = s
            .conn
            .query_row(&format!("EXPLAIN QUERY PLAN {PRUNE}"), [0], |r| r.get(3))
            .unwrap();
        assert!(plan.contains("INDEX cache_fetched"), "{plan}");
    }

    #[test]
    fn source_history_fades_with_time() {
        let s = Store::open_in_memory().unwrap();
        heard(&s, "a|direct", false, 0);
        heard(&s, "a|direct", false, 0);
        let fresh = s.source_history(ME).unwrap().addons["a|direct"];
        assert!((fresh.fail - 1.9).abs() < 1e-9);
        // Two months without an attempt: a quarter of it is left.
        s.conn
            .execute(
                "UPDATE source_stats SET updated_at = updated_at - ?1",
                [60 * 24 * 3600],
            )
            .unwrap();
        let old = s.source_history(ME).unwrap().addons["a|direct"];
        assert!((old.fail - 1.9 / 4.0).abs() < 0.01, "{old:?}");
    }

    #[test]
    fn a_new_attempt_never_wakes_an_old_record() {
        let age = |s: &Store, days: i64| {
            s.conn
                .execute(
                    "UPDATE source_stats SET updated_at = updated_at - ?1",
                    [days * 24 * 3600],
                )
                .unwrap();
        };
        let rate = |s: &Store| s.source_history(ME).unwrap().addons["a|direct"].rate();
        // Broken two months ago, then one success: better than before, not worse.
        let s = Store::open_in_memory().unwrap();
        for _ in 0..10 {
            heard(&s, "a|direct", false, 0);
        }
        age(&s, 60);
        let before = rate(&s);
        heard(&s, "a|direct", true, 3000);
        assert!(rate(&s) > before, "{} <= {before}", rate(&s));
        // Fine two months ago, then one failure: worse than before, not better.
        let s = Store::open_in_memory().unwrap();
        for _ in 0..10 {
            heard(&s, "a|direct", true, 3000);
        }
        age(&s, 60);
        let before = rate(&s);
        heard(&s, "a|direct", false, 0);
        assert!(rate(&s) < before, "{} >= {before}", rate(&s));
        // The time to picture is still a moving average of successes only.
        let avg = s.source_history(ME).unwrap().addons["a|direct"].avg_ms;
        assert!((avg - 3000.0).abs() < 1e-6, "{avg}");
    }

    #[test]
    fn link_records_fade_and_forgive() {
        let s = Store::open_in_memory().unwrap();
        s.record_source_attempt("", false).unwrap();
        assert!(s.source_history(ME).unwrap().sources.is_empty());
        s.record_source_attempt("abc:1", false).unwrap();
        s.record_source_attempt("abc:1", false).unwrap();
        let l = s.source_history(ME).unwrap().sources["abc:1"];
        assert!((l.fail - 2.0).abs() < 0.01 && l.ok == 0.0, "{l:?}");
        // Played after all: most of the blame goes.
        s.record_source_attempt("abc:1", true).unwrap();
        let l = s.source_history(ME).unwrap().sources["abc:1"];
        assert!(l.ok > 0.99 && l.fail < 0.51, "{l:?}");
        // Six days on, a quarter is left; a month on, it is gone.
        s.conn
            .execute(
                "UPDATE link_stats SET updated_at = updated_at - ?1",
                [6 * 24 * 3600],
            )
            .unwrap();
        let l = s.source_history(ME).unwrap().sources["abc:1"];
        assert!(l.ok > 0.24 && l.ok < 0.26, "{l:?}");
        s.conn
            .execute(
                "UPDATE link_stats SET updated_at = updated_at - ?1",
                [30 * 24 * 3600],
            )
            .unwrap();
        assert_eq!(s.prune_source_records(30 * 24 * 3600).unwrap(), 1);
        s.record_source_attempt("x", true).unwrap();
        heard(&s, "a|direct", true, 900);
        s.clear_source_history().unwrap();
        let h = s.source_history(ME).unwrap();
        assert!(h.sources.is_empty() && h.addons.is_empty());
    }

    /// What a pick taught belongs to whoever picked, fades in months and goes with the rest.
    #[test]
    fn habits_are_each_persons_and_fade() {
        let s = Store::open_in_memory().unwrap();
        let other = s.create_profile("Ana", "#fff", None).unwrap().id;
        let liked = Leaning {
            mean: 0.8,
            var: 0.4,
        };
        s.save_source_habits(ME, &[("torrent".into(), liked)])
            .unwrap();
        let of = |profile| s.source_history(profile).unwrap().habits.leanings;
        assert_eq!(of(ME)["torrent"], liked);
        assert!(of(other).is_empty());
        s.conn
            .execute(
                "UPDATE source_habits SET updated_at = updated_at - ?1",
                [HABIT_HALF_LIFE],
            )
            .unwrap();
        let old = of(ME)["torrent"];
        assert!((old.mean - 0.4).abs() < 1e-3 && (old.var - 0.45).abs() < 1e-3);
        s.save_source_habits(other, &[("torrent".into(), liked)])
            .unwrap();
        s.delete_profile(other).unwrap();
        assert!(of(other).is_empty());
        s.clear_source_history().unwrap();
        assert!(of(ME).is_empty());
    }

    #[test]
    fn a_network_is_remembered_longer_than_a_server() {
        let s = Store::open_in_memory().unwrap();
        for key in ["a|direct", "a|direct|~nyx", "@home|a|direct|~nyx", "#av1"] {
            heard(&s, key, true, 900);
        }
        let left = |days: i64| {
            s.conn
                .execute(
                    "UPDATE source_stats SET updated_at = ?1",
                    [now() - days * 24 * 3600],
                )
                .unwrap();
            s.prune_source_records(30 * 24 * 3600).unwrap();
            let mut keys: Vec<String> = s.source_history(ME).unwrap().addons.into_keys().collect();
            keys.sort();
            keys
        };
        assert_eq!(left(60), ["#av1", "@home|a|direct|~nyx", "a|direct"]);
        assert_eq!(left(500), ["#av1", "a|direct"]);
    }
}
