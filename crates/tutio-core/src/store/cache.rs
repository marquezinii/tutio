//! The response cache (catalogs and title pages) and per-add-on source statistics.

use rusqlite::{OptionalExtension, params};

use super::{Store, now};
use crate::error::Result;

/// An addon's record halves in a month without new attempts.
const ADDON_HALF_LIFE: i64 = 30 * 24 * 3600;
/// A link's record halves in three days: a torrent with no peers tonight may have some next
/// week, and a debrid service that was down comes back.
const SOURCE_HALF_LIFE: i64 = 3 * 24 * 3600;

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
    /// would never get the chance to show it works now.
    pub fn source_history(&self) -> Result<crate::autopick::History> {
        let now = now();
        let mut history = crate::autopick::History::default();
        let mut stmt = self
            .conn
            .prepare("SELECT addon, ok, fail, avg_ms, updated_at FROM source_stats")?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, f64>(1)?,
                r.get::<_, f64>(2)?,
                r.get::<_, f64>(3)?,
                r.get::<_, i64>(4)?,
            ))
        })?;
        for row in rows {
            let (addon, ok, fail, avg_ms, at) = row?;
            let k = faded(now - at, ADDON_HALF_LIFE);
            history.addons.insert(
                addon,
                crate::autopick::AddonStat {
                    ok: ok * k,
                    fail: fail * k,
                    avg_ms,
                },
            );
        }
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
                crate::autopick::SourceStat {
                    ok: ok * k,
                    fail: fail * k,
                },
            );
        }
        Ok(history)
    }

    /// Record one attempt for `addon` (an [`addon_key`](crate::autopick::addon_key)). The
    /// counts it had are faded to now first (as [`Self::source_history`] reads them), then by
    /// x0.9 per attempt, so an addon that was broken last month gets a fair chance again;
    /// `avg_ms` is a moving average of time to picture.
    pub fn record_addon_attempt(&self, addon: &str, ok: bool, ms: u64) -> Result<()> {
        let now = now();
        let old: Option<(f64, f64, f64, i64)> = self
            .conn
            .query_row(
                "SELECT ok, fail, avg_ms, updated_at FROM source_stats WHERE addon = ?1",
                [addon],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;
        let (ok_n, fail_n, avg_ms) = old
            .map(|(o, f, avg, at)| {
                let k = faded(now - at, ADDON_HALF_LIFE);
                (o * k, f * k, avg)
            })
            .unwrap_or_default();
        let (ok_n, fail_n) = if ok {
            (ok_n * 0.9 + 1.0, fail_n * 0.9)
        } else {
            (ok_n * 0.9, fail_n * 0.9 + 1.0)
        };
        let avg_ms = match (ok && ms > 0, avg_ms > 0.0) {
            (false, _) => avg_ms,
            (true, false) => ms as f64,
            (true, true) => avg_ms * 0.7 + ms as f64 * 0.3,
        };
        self.conn.execute(
            "INSERT INTO source_stats (addon, ok, fail, avg_ms, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(addon) DO UPDATE SET
               ok = excluded.ok, fail = excluded.fail, avg_ms = excluded.avg_ms,
               updated_at = excluded.updated_at",
            params![addon, ok_n, fail_n, avg_ms, now],
        )?;
        Ok(())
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
    /// `max_age_secs` (called at startup). An add-on's own stays.
    pub fn prune_source_records(&self, max_age_secs: i64) -> Result<usize> {
        let before = now() - max_age_secs;
        let servers = self.conn.execute(
            "DELETE FROM source_stats WHERE updated_at < ?1 AND instr(addon, ?2) > 0",
            params![before, crate::autopick::SERVER_MARK],
        )?;
        let links = self
            .conn
            .execute("DELETE FROM link_stats WHERE updated_at < ?1", [before])?;
        Ok(links + servers)
    }

    pub fn clear_source_history(&self) -> Result<()> {
        self.conn.execute("DELETE FROM source_stats", [])?;
        self.conn.execute("DELETE FROM link_stats", [])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        s.record_addon_attempt("a|direct", false, 0).unwrap();
        s.record_addon_attempt("a|direct", false, 0).unwrap();
        let fresh = s.source_history().unwrap().addons["a|direct"];
        assert!((fresh.fail - 1.9).abs() < 1e-9);
        // Two months without an attempt: a quarter of it is left.
        s.conn
            .execute(
                "UPDATE source_stats SET updated_at = updated_at - ?1",
                [60 * 24 * 3600],
            )
            .unwrap();
        let old = s.source_history().unwrap().addons["a|direct"];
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
        let rate = |s: &Store| s.source_history().unwrap().addons["a|direct"].rate();
        // Broken two months ago, then one success: better than before, not worse.
        let s = Store::open_in_memory().unwrap();
        for _ in 0..10 {
            s.record_addon_attempt("a|direct", false, 0).unwrap();
        }
        age(&s, 60);
        let before = rate(&s);
        s.record_addon_attempt("a|direct", true, 3000).unwrap();
        assert!(rate(&s) > before, "{} <= {before}", rate(&s));
        // Fine two months ago, then one failure: worse than before, not better.
        let s = Store::open_in_memory().unwrap();
        for _ in 0..10 {
            s.record_addon_attempt("a|direct", true, 3000).unwrap();
        }
        age(&s, 60);
        let before = rate(&s);
        s.record_addon_attempt("a|direct", false, 0).unwrap();
        assert!(rate(&s) < before, "{} >= {before}", rate(&s));
        // The time to picture is still a moving average of successes only.
        let avg = s.source_history().unwrap().addons["a|direct"].avg_ms;
        assert!((avg - 3000.0).abs() < 1e-6, "{avg}");
    }

    #[test]
    fn link_records_fade_and_forgive() {
        let s = Store::open_in_memory().unwrap();
        s.record_source_attempt("", false).unwrap();
        assert!(s.source_history().unwrap().sources.is_empty());
        s.record_source_attempt("abc:1", false).unwrap();
        s.record_source_attempt("abc:1", false).unwrap();
        let l = s.source_history().unwrap().sources["abc:1"];
        assert!((l.fail - 2.0).abs() < 0.01 && l.ok == 0.0, "{l:?}");
        // Played after all: most of the blame goes.
        s.record_source_attempt("abc:1", true).unwrap();
        let l = s.source_history().unwrap().sources["abc:1"];
        assert!(l.ok > 0.99 && l.fail < 0.51, "{l:?}");
        // Six days on, a quarter is left; a month on, it is gone.
        s.conn
            .execute(
                "UPDATE link_stats SET updated_at = updated_at - ?1",
                [6 * 24 * 3600],
            )
            .unwrap();
        let l = s.source_history().unwrap().sources["abc:1"];
        assert!(l.ok > 0.24 && l.ok < 0.26, "{l:?}");
        s.conn
            .execute(
                "UPDATE link_stats SET updated_at = updated_at - ?1",
                [30 * 24 * 3600],
            )
            .unwrap();
        assert_eq!(s.prune_source_records(30 * 24 * 3600).unwrap(), 1);
        s.record_source_attempt("x", true).unwrap();
        s.record_addon_attempt("a|direct", true, 900).unwrap();
        s.clear_source_history().unwrap();
        let h = s.source_history().unwrap();
        assert!(h.sources.is_empty() && h.addons.is_empty());
    }
}
