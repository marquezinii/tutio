//! Seen marks for films, series and single episodes.

use rusqlite::params;

use super::{SeenMark, Store, now};
use crate::error::Result;

impl Store {
    /// Mark a video (or a whole title) as seen. A `marked_at` of 0 means now; a mark that is
    /// already there only moves forward in time.
    pub fn mark_seen(&self, profile: i64, item: &SeenMark) -> Result<()> {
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

    pub fn unmark_seen(&self, profile: i64, item_id: &str) -> Result<()> {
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
    /// Answers the marks that weren't here before: what the connected services are told
    /// (R-TRK-3).
    pub fn set_seen_marks(
        &self,
        profile: i64,
        items: &[SeenMark],
        seen: bool,
    ) -> Result<Vec<SeenMark>> {
        self.atomically(|| {
            let mut new = Vec::new();
            for item in items {
                if seen {
                    if !self.is_seen(profile, &item.item_id)? {
                        new.push(item.clone());
                    }
                    self.mark_seen(profile, item)?;
                } else {
                    self.unmark_seen(profile, &item.item_id)?;
                }
            }
            Ok(new)
        })
    }

    /// Whether `profile` has a seen mark for this very film or episode.
    pub fn is_seen(&self, profile: i64, item_id: &str) -> Result<bool> {
        Ok(self.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM watched WHERE profile_id = ?1 AND item_id = ?2)",
            params![profile, item_id],
            |r| r.get(0),
        )?)
    }

    /// Seen marks for one title (the title itself and any of its episodes).
    pub fn seen_marks_for(&self, profile: i64, meta_id: &str) -> Result<Vec<String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT item_id FROM watched WHERE profile_id = ?1 AND meta_id = ?2")?;
        let rows = stmt.query_map(params![profile, meta_id], |r| r.get(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub(super) fn all_seen_marks(&self, profile: i64) -> Result<Vec<SeenMark>> {
        let mut stmt = self.conn.prepare(
            "SELECT item_id, meta_id, meta_type, name, marked_at FROM watched
             WHERE profile_id = ?1 ORDER BY marked_at DESC",
        )?;
        let rows = stmt.query_map([profile], |r| {
            Ok(SeenMark {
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

    /// Marking a season tells the services only about the episodes it marked: they count every
    /// one they are sent as another viewing (R-TRK-3).
    #[test]
    fn marking_seen_says_which_marks_are_new() {
        let s = Store::open_in_memory().unwrap();
        s.set_seen_marks(P, &[mark("tt1:1:1")], true).unwrap();
        let new = s
            .set_seen_marks(P, &[mark("tt1:1:1"), mark("tt1:1:2")], true)
            .unwrap();
        let new: Vec<&str> = new.iter().map(|m| m.item_id.as_str()).collect();
        assert_eq!(new, ["tt1:1:2"]);
        assert!(
            s.set_seen_marks(P, &[mark("tt1:1:1")], false)
                .unwrap()
                .is_empty()
        );
    }

    /// A mark for an episode of "tt1", dated when it is saved.
    fn mark(id: &str) -> SeenMark {
        SeenMark {
            item_id: id.into(),
            meta_id: "tt1".into(),
            meta_type: "series".into(),
            name: "One".into(),
            marked_at: 0,
        }
    }

    #[test]
    fn marking_seen_hides_from_continue_watching_and_can_be_undone() {
        let s = Store::open_in_memory().unwrap();
        s.save_progress(P, &progress("tt1:1:1", "tt1", 30.0))
            .unwrap();
        s.mark_seen(P, &mark("tt1:1:1")).unwrap();
        assert!(s.continue_watching(P, 10).unwrap().is_empty());
        s.unmark_seen(P, "tt1:1:1").unwrap();
        assert_eq!(s.continue_watching(P, 10).unwrap().len(), 1);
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
        s.mark_seen(P, &mark("tt1:1:2")).unwrap();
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
        assert!(s.set_seen_marks(P, &items, true).is_err());
        assert!(s.seen_marks_for(P, "tt1").unwrap().is_empty());
        s.conn.execute_batch("DROP TRIGGER refuse").unwrap();
        s.set_seen_marks(P, &items, true).unwrap();
        assert_eq!(s.seen_marks_for(P, "tt1").unwrap().len(), 3);
        s.set_seen_marks(P, &items[..2], false).unwrap();
        assert_eq!(s.seen_marks_for(P, "tt1").unwrap(), ["tt1:1:3"]);
    }
}
