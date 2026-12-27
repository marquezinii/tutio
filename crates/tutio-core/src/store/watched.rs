//! Seen marks for films, series and single episodes.

use std::collections::{HashMap, HashSet};

use rusqlite::params;

use super::{EPISODIC, SeenMark, Store, now};
use crate::error::Result;

/// A series a profile marked something of, with every mark it has there.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SeenSeries {
    pub meta_id: String,
    /// The episodes marked as seen (and the series' own id, when it was marked whole).
    pub marks: HashSet<String>,
    /// The date of the newest mark: the most recent series come first.
    pub(crate) recent: i64,
}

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
    /// Marking what is already marked keeps its date, unless it was played again since: a whole
    /// season marked at its tenth episode doesn't say that the first nine were seen today.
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
                    } else if item.marked_at <= 0
                        && self.seen_since_played(profile, &item.item_id)?
                    {
                        continue;
                    }
                    self.mark_seen(profile, item)?;
                } else {
                    self.unmark_seen(profile, &item.item_id)?;
                }
            }
            Ok(new)
        })
    }

    /// Whether this video's mark is as new as its saved position, or it has none: "continue
    /// watching" hides that position already.
    fn seen_since_played(&self, profile: i64, item_id: &str) -> Result<bool> {
        Ok(self.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM watched WHERE profile_id = ?1 AND item_id = ?2
               AND marked_at >= COALESCE((SELECT MAX(updated_at) FROM progress
                 WHERE profile_id = ?1 AND video_id = ?2), 0))",
            params![profile, item_id],
            |r| r.get(0),
        )?)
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

    /// What the profile's marks say, by title: the films it marked, and the series it marked
    /// something of, the most recently marked first, at most `limit` of them.
    pub fn seen_by_title(
        &self,
        profile: i64,
        limit: usize,
    ) -> Result<(HashSet<String>, Vec<SeenSeries>)> {
        let mut films = HashSet::new();
        let mut series: HashMap<String, SeenSeries> = HashMap::new();
        let mut stmt = self.conn.prepare(
            "SELECT meta_id, meta_type, item_id, marked_at FROM watched WHERE profile_id = ?1",
        )?;
        let mut rows = stmt.query([profile])?;
        while let Some(r) = rows.next()? {
            let (meta_id, kind, item_id): (String, String, String) =
                (r.get(0)?, r.get(1)?, r.get(2)?);
            if item_id == meta_id && !EPISODIC.contains(&kind.as_str()) {
                films.insert(meta_id);
                continue;
            }
            let s = series
                .entry(meta_id)
                .or_insert_with_key(|meta_id| SeenSeries {
                    meta_id: meta_id.clone(),
                    ..SeenSeries::default()
                });
            s.marks.insert(item_id);
            s.recent = s.recent.max(r.get(3)?);
        }
        let mut series: Vec<SeenSeries> = series.into_values().collect();
        // The id breaks ties, so the cap always keeps the same ones.
        series.sort_by(|a, b| {
            b.recent
                .cmp(&a.recent)
                .then_with(|| a.meta_id.cmp(&b.meta_id))
        });
        series.truncate(limit);
        Ok((films, series))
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

    /// A film is seen by its own id; an episode belongs to its series, and a series marked whole
    /// is still a series. The cap keeps the ones marked last.
    #[test]
    fn marks_are_grouped_by_title() {
        let s = Store::open_in_memory().unwrap();
        let of = |item: &str, meta: &str, kind: &str, at: i64| SeenMark {
            meta_type: kind.into(),
            marked_at: at,
            meta_id: meta.into(),
            ..mark(item)
        };
        for m in [
            of("tt1", "tt1", "movie", 5),
            of("tt2:1:1", "tt2", "series", 10),
            of("tt2:1:2", "tt2", "series", 30),
            of("tt3", "tt3", "series", 20),
        ] {
            s.mark_seen(P, &m).unwrap();
        }
        let (films, series) = s.seen_by_title(P, 10).unwrap();
        assert_eq!(films, HashSet::from(["tt1".to_owned()]));
        let ids: Vec<&str> = series.iter().map(|s| s.meta_id.as_str()).collect();
        assert_eq!(ids, ["tt2", "tt3"]);
        assert_eq!(series[0].marks.len(), 2);
        assert_eq!(s.seen_by_title(P, 1).unwrap().1.len(), 1);
        assert_eq!(s.seen_by_title(P + 1, 10).unwrap(), Default::default());
    }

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

    /// Marking a whole season at its second episode: the first keeps the day it was seen, and
    /// isn't sent to the account again.
    #[test]
    fn marking_a_season_leaves_the_dates_already_there() {
        let s = Store::open_in_memory().unwrap();
        let long_ago = SeenMark {
            marked_at: 1_000,
            ..mark("tt1:1:1")
        };
        s.mark_seen(P, &long_ago).unwrap();
        s.conn.execute("UPDATE watched SET dirty = 0", []).unwrap();
        let season = [mark("tt1:1:1"), mark("tt1:1:2")];
        s.set_seen_marks(P, &season, true).unwrap();
        let row = |id: &str| -> (i64, bool) {
            s.conn
                .query_row(
                    "SELECT marked_at, dirty FROM watched WHERE item_id = ?1",
                    [id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .unwrap()
        };
        assert_eq!(row("tt1:1:1"), (1_000, false));
        assert!(row("tt1:1:2").0 > 1_000 && row("tt1:1:2").1);

        // Played again since, and left in the middle: marking takes it off "continue watching".
        s.save_progress(P, &progress("tt1:1:1", "tt1", 30.0))
            .unwrap();
        assert_eq!(s.continue_watching(P, 10).unwrap().len(), 1);
        s.set_seen_marks(P, &season, true).unwrap();
        assert!(s.continue_watching(P, 10).unwrap().is_empty());
        assert!(row("tt1:1:1").0 > 1_000);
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
