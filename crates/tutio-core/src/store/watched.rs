//! Seen marks for films, series and single episodes.

use rusqlite::params;

use super::{Store, WatchedItem, now};
use crate::error::Result;
impl Store {
    // ---- watched ------------------------------------------------------------

    pub fn set_watched(&self, profile: i64, item: &WatchedItem) -> Result<()> {
        self.atomically(|| {
            let at = if item.marked_at > 0 {
                item.marked_at
            } else {
                // Never before the position it marks: "continue watching" hides a position
                // only behind a later mark, and one written by a device whose clock runs
                // ahead (or dated after the title's newest) would otherwise stay on the row.
                let shown: Option<i64> = self.conn.query_row(
                    "SELECT MAX(updated_at) FROM progress WHERE profile_id = ?1 AND video_id = ?2",
                    params![profile, item.item_id],
                    |r| r.get(0),
                )?;
                now().max(shown.unwrap_or(0))
            };
            self.conn.execute(
                "INSERT INTO watched (profile_id, item_id, meta_id, meta_type, name, marked_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, MAX(?6, COALESCE((SELECT deleted_at + 1 FROM tombstones
                   WHERE profile_id = ?1 AND kind = 'watched' AND item_key = ?2), 0)))
                 ON CONFLICT(profile_id, item_id) DO UPDATE SET
                   marked_at = MAX(marked_at, excluded.marked_at), dirty = 1",
                params![
                    profile,
                    item.item_id,
                    item.meta_id,
                    item.meta_type,
                    item.name,
                    at
                ],
            )?;
            self.clear_tombstone(profile, "watched", &item.item_id)
        })
    }

    pub fn unset_watched(&self, profile: i64, item_id: &str) -> Result<()> {
        self.atomically(|| {
            self.tombstone(profile, "watched", item_id)?;
            self.conn.execute(
                "DELETE FROM watched WHERE profile_id = ?1 AND item_id = ?2",
                params![profile, item_id],
            )?;
            Ok(())
        })
    }

    /// Set or clear several marks (an episode and the ones before it) as one change: all of
    /// them or none, so a failure can't leave some saved while the screen puts them all back.
    pub fn set_watched_items(&self, profile: i64, items: &[WatchedItem], seen: bool) -> Result<()> {
        self.atomically(|| {
            for item in items {
                if seen {
                    self.set_watched(profile, item)?;
                } else {
                    self.unset_watched(profile, &item.item_id)?;
                }
            }
            Ok(())
        })
    }

    /// Seen marks for one title (the title itself and any of its episodes).
    pub fn watched_for(&self, profile: i64, meta_id: &str) -> Result<Vec<String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT item_id FROM watched WHERE profile_id = ?1 AND meta_id = ?2")?;
        let rows = stmt.query_map(params![profile, meta_id], |r| r.get(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub(super) fn all_watched(&self, profile: i64) -> Result<Vec<WatchedItem>> {
        let mut stmt = self.conn.prepare(
            "SELECT item_id, meta_id, meta_type, name, marked_at FROM watched
             WHERE profile_id = ?1 ORDER BY marked_at DESC",
        )?;
        let rows = stmt.query_map([profile], |r| {
            Ok(WatchedItem {
                item_id: r.get(0)?,
                meta_id: r.get(1)?,
                meta_type: r.get(2)?,
                name: r.get(3)?,
                marked_at: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Progress;
    use crate::store::tests::{P, progress};

    #[test]
    fn marking_seen_hides_from_continue_watching_and_can_be_undone() {
        let s = Store::open_in_memory().unwrap();
        s.save_progress(P, &progress("tt1:1:1", "tt1", 30.0))
            .unwrap();
        let w = WatchedItem {
            item_id: "tt1:1:1".into(),
            meta_id: "tt1".into(),
            meta_type: "series".into(),
            name: "One".into(),
            marked_at: 0,
        };
        s.set_watched(P, &w).unwrap();
        assert!(s.continue_watching(P, 10).unwrap().is_empty());
        s.unset_watched(P, "tt1:1:1").unwrap();
        assert_eq!(s.continue_watching(P, 10).unwrap().len(), 1);
    }

    fn mark(id: &str) -> WatchedItem {
        WatchedItem {
            item_id: id.into(),
            meta_id: "tt1".into(),
            meta_type: "series".into(),
            name: "One".into(),
            marked_at: 0,
        }
    }

    /// The position came from a device whose clock runs ahead (or was dated after the title's
    /// newest one): marking it seen here still takes it off "continue watching", on every
    /// device, instead of waiting for this clock to catch up.
    #[test]
    fn marking_seen_hides_a_position_dated_ahead_of_this_clock() {
        let s = Store::open_in_memory().unwrap();
        s.save_progress(
            P,
            &Progress {
                updated_at: now() + 600,
                ..progress("tt1:1:2", "tt1", 30.0)
            },
        )
        .unwrap();
        s.set_watched(P, &mark("tt1:1:2")).unwrap();
        assert!(s.continue_watching(P, 10).unwrap().is_empty());
    }

    /// Several marks at once (an episode and the ones before it) land all together or not at
    /// all: a failure halfway left some saved while the screen put them all back.
    #[test]
    fn marks_set_together_land_together() {
        let s = Store::open_in_memory().unwrap();
        s.conn
            .execute_batch(
                "CREATE TEMP TRIGGER refuse AFTER INSERT ON watched WHEN NEW.item_id = 'tt1:1:3'
                 BEGIN SELECT RAISE(ABORT, 'refused'); END;",
            )
            .unwrap();
        let items = [mark("tt1:1:1"), mark("tt1:1:2"), mark("tt1:1:3")];
        assert!(s.set_watched_items(P, &items, true).is_err());
        assert!(s.watched_for(P, "tt1").unwrap().is_empty());
        s.conn.execute_batch("DROP TRIGGER refuse").unwrap();
        s.set_watched_items(P, &items, true).unwrap();
        assert_eq!(s.watched_for(P, "tt1").unwrap().len(), 3);
        s.set_watched_items(P, &items[..2], false).unwrap();
        assert_eq!(s.watched_for(P, "tt1").unwrap(), ["tt1:1:3"]);
    }
}
