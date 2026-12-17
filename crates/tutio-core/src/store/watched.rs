//! Seen marks for films, series and single episodes.

use rusqlite::params;

use super::{Store, WatchedItem, now};
use crate::error::Result;
impl Store {
    // ---- watched ------------------------------------------------------------

    pub fn set_watched(&self, profile: i64, item: &WatchedItem) -> Result<()> {
        let at = if item.marked_at > 0 {
            item.marked_at
        } else {
            now()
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
    }

    pub fn unset_watched(&self, profile: i64, item_id: &str) -> Result<()> {
        self.tombstone(profile, "watched", item_id)?;
        self.conn.execute(
            "DELETE FROM watched WHERE profile_id = ?1 AND item_id = ?2",
            params![profile, item_id],
        )?;
        Ok(())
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
}
