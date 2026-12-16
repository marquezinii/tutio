//! The response cache (catalogs and title pages) and per-add-on source statistics.

use rusqlite::{OptionalExtension, params};

use super::{Store, now};
use crate::error::Result;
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

    /// Drop cache entries older than `max_age_secs` (called at startup).
    /// Per-addon playback history used to rank sources.
    pub fn source_stats(
        &self,
    ) -> Result<std::collections::HashMap<String, crate::autopick::AddonStat>> {
        let mut stmt = self
            .conn
            .prepare("SELECT addon, ok, fail, avg_ms FROM source_stats")?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                crate::autopick::AddonStat {
                    ok: r.get(1)?,
                    fail: r.get(2)?,
                    avg_ms: r.get(3)?,
                },
            ))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Record one attempt. Old results fade (x0.9 per attempt) so an addon that was broken
    /// last month gets a fair chance again, and `avg_ms` is a moving average of time to picture.
    pub fn record_source(&self, addon: &str, ok: bool, ms: u64) -> Result<()> {
        self.conn.execute(
            "INSERT INTO source_stats (addon, ok, fail, avg_ms, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(addon) DO UPDATE SET
               ok = ok * 0.9 + excluded.ok,
               fail = fail * 0.9 + excluded.fail,
               avg_ms = CASE WHEN excluded.avg_ms <= 0 THEN avg_ms
                             WHEN avg_ms <= 0 THEN excluded.avg_ms
                             ELSE avg_ms * 0.7 + excluded.avg_ms * 0.3 END,
               updated_at = excluded.updated_at",
            rusqlite::params![
                addon,
                if ok { 1.0 } else { 0.0 },
                if ok { 0.0 } else { 1.0 },
                if ok { ms as f64 } else { 0.0 },
                now()
            ],
        )?;
        Ok(())
    }

    pub fn clear_source_stats(&self) -> Result<()> {
        self.conn.execute("DELETE FROM source_stats", [])?;
        Ok(())
    }

    /// Forget every cached catalog and title page (they are fetched again on demand).
    pub fn cache_clear(&self) -> Result<usize> {
        Ok(self.conn.execute("DELETE FROM cache", [])?)
    }

    pub fn cache_prune(&self, max_age_secs: i64) -> Result<usize> {
        Ok(self.conn.execute(
            "DELETE FROM cache WHERE fetched_at < ?1",
            [now() - max_age_secs],
        )?)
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
}
