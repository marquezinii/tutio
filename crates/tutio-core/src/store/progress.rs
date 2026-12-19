//! Playback positions and "continue watching".

use rusqlite::{OptionalExtension, params};

use super::{Progress, Store, WatchedItem, now};
use crate::error::Result;
impl Store {
    // ---- progress -----------------------------------------------------------

    /// Save a position. Reaching the end also marks the video as watched.
    ///
    /// A position saved here (`updated_at` 0) becomes its title's newest, even when another
    /// device with a clock running ahead wrote a later time for another episode: what this
    /// device plays now is what "continue watching" shows. Saving an already finished video
    /// again (the player leaving during the credits) keeps its time, so it never overtakes
    /// the next episode queued meanwhile.
    pub fn save_progress(&self, profile: i64, p: &Progress) -> Result<()> {
        let at = if p.updated_at > 0 {
            p.updated_at
        } else {
            let newest: Option<i64> = self.conn.query_row(
                "SELECT MAX(updated_at) FROM progress WHERE profile_id = ?1 AND meta_id = ?2",
                params![profile, p.meta_id],
                |r| r.get(0),
            )?;
            now().max(newest.map_or(0, |n| n.saturating_add(1)))
        };
        let was_finished: bool = self
            .conn
            .query_row(
                "SELECT duration_secs > 0 AND position_secs / duration_secs >= 0.92
                 FROM progress WHERE profile_id = ?1 AND video_id = ?2",
                params![profile, p.video_id],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or(false);
        self.conn.execute(
            "INSERT INTO progress
               (profile_id, video_id, meta_id, meta_type, name, poster, background,
                position_secs, duration_secs, updated_at, stream)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9,
                     MAX(?10, COALESCE((SELECT deleted_at + 1 FROM tombstones
                       WHERE profile_id = ?1 AND kind = 'progress' AND item_key = ?2), 0)), ?11)
             ON CONFLICT(profile_id, video_id) DO UPDATE SET
               background    = COALESCE(excluded.background, background),
               stream        = COALESCE(excluded.stream, stream),
               poster        = COALESCE(excluded.poster, poster),
               position_secs = excluded.position_secs,
               duration_secs = excluded.duration_secs,
               updated_at    = CASE
                 WHEN duration_secs > 0 AND position_secs / duration_secs >= 0.92
                  AND excluded.duration_secs > 0
                  AND excluded.position_secs / excluded.duration_secs >= 0.92
                 THEN updated_at
                 ELSE MAX(excluded.updated_at, updated_at + 1) END,
               dirty         = 1",
            params![
                profile,
                p.video_id,
                p.meta_id,
                p.meta_type,
                p.name,
                p.poster,
                p.background,
                p.position_secs,
                p.duration_secs,
                at,
                p.stream
            ],
        )?;
        self.clear_tombstone(profile, "progress", &p.video_id)?;
        // Already finished before: the seen mark keeps its time too (see above).
        if p.is_finished() && !was_finished {
            self.set_watched(
                profile,
                &WatchedItem {
                    item_id: p.video_id.clone(),
                    meta_id: p.meta_id.clone(),
                    meta_type: p.meta_type.clone(),
                    name: p.name.clone(),
                    marked_at: at,
                },
            )?;
        }
        Ok(())
    }

    pub fn progress(&self, profile: i64, video_id: &str) -> Result<Option<Progress>> {
        Ok(self
            .conn
            .query_row(
                "SELECT video_id, meta_id, meta_type, name, poster, position_secs, duration_secs,
                        updated_at, background, stream
                 FROM progress WHERE profile_id = ?1 AND video_id = ?2",
                params![profile, video_id],
                row_to_progress,
            )
            .optional()?)
    }

    /// One entry per title, most recent first: the episode (or film) touched last, when it is
    /// unfinished and not marked as seen. A finished episode doesn't send the card back to an
    /// older one; the player queues the next episode instead (position 0).
    pub fn continue_watching(&self, profile: i64, limit: usize) -> Result<Vec<Progress>> {
        let mut stmt = self.conn.prepare(
            "SELECT video_id, meta_id, meta_type, name, poster, position_secs, duration_secs,
                    MAX(updated_at) AS updated_at, background, stream
             FROM progress p
             WHERE profile_id = ?1
               AND updated_at = (SELECT MAX(q.updated_at) FROM progress q
                                 WHERE q.profile_id = p.profile_id AND q.meta_id = p.meta_id)
               AND duration_secs > 0 AND position_secs / duration_secs < 0.92
               -- A seen mark hides it only when given after this position: watching an episode
               -- again (or skipping past its end and back) puts it back on the row.
               AND NOT EXISTS (SELECT 1 FROM watched w
                               WHERE w.profile_id = p.profile_id AND w.item_id = p.video_id
                                 AND w.marked_at >= p.updated_at)
             GROUP BY meta_id
             ORDER BY updated_at DESC
             LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![profile, limit as i64], row_to_progress)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Forget the position of finished videos that also have a seen mark (their cloud copy
    /// goes too): they never show in "continue watching" again, and progress would otherwise
    /// only grow. Returns how many were dropped.
    pub fn prune_finished_progress(&self) -> Result<usize> {
        let done: Vec<(i64, String)> = {
            let mut stmt = self.conn.prepare(
                "SELECT profile_id, video_id FROM progress p
                 WHERE duration_secs > 0 AND position_secs / duration_secs >= 0.92
                   AND EXISTS (SELECT 1 FROM watched w
                               WHERE w.profile_id = p.profile_id AND w.item_id = p.video_id)
                   -- The title's newest position stays: it is what keeps an older,
                   -- unfinished episode out of continue watching.
                   AND p.updated_at < (SELECT MAX(q.updated_at) FROM progress q
                                       WHERE q.profile_id = p.profile_id AND q.meta_id = p.meta_id)",
            )?;
            stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<Result<_, _>>()?
        };
        // One transaction: all of them or none, and one disk sync instead of one per row.
        let tx = self.conn.unchecked_transaction()?;
        for (profile, video) in &done {
            self.tombstone(*profile, "progress", video)?;
            self.conn.execute(
                "DELETE FROM progress WHERE profile_id = ?1 AND video_id = ?2",
                params![profile, video],
            )?;
        }
        tx.commit()?;
        Ok(done.len())
    }

    /// Drop a title from "continue watching" without touching its seen marks.
    pub fn remove_progress(&self, profile: i64, meta_id: &str) -> Result<()> {
        let videos: Vec<String> = {
            let mut stmt = self
                .conn
                .prepare("SELECT video_id FROM progress WHERE profile_id = ?1 AND meta_id = ?2")?;
            stmt.query_map(params![profile, meta_id], |r| r.get(0))?
                .collect::<Result<_, _>>()?
        };
        for v in videos {
            self.tombstone(profile, "progress", &v)?;
        }
        self.conn.execute(
            "DELETE FROM progress WHERE profile_id = ?1 AND meta_id = ?2",
            params![profile, meta_id],
        )?;
        Ok(())
    }

    pub(super) fn all_progress(&self, profile: i64) -> Result<Vec<Progress>> {
        let mut stmt = self.conn.prepare(
            "SELECT video_id, meta_id, meta_type, name, poster, position_secs, duration_secs,
                    updated_at, background, NULL
             FROM progress WHERE profile_id = ?1 ORDER BY updated_at DESC",
        )?;
        let rows = stmt.query_map([profile], row_to_progress)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }
}

fn row_to_progress(r: &rusqlite::Row<'_>) -> rusqlite::Result<Progress> {
    Ok(Progress {
        video_id: r.get(0)?,
        meta_id: r.get(1)?,
        meta_type: r.get(2)?,
        name: r.get(3)?,
        poster: r.get(4)?,
        position_secs: r.get(5)?,
        duration_secs: r.get(6)?,
        updated_at: r.get(7)?,
        background: r.get(8)?,
        stream: r.get(9)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::tests::{P, progress};

    /// Finished episodes that also carry a seen mark don't need their position any more:
    /// pruning them keeps the progress table (and its cloud copy) from growing for good.
    #[test]
    fn finished_and_seen_progress_is_pruned() {
        let s = Store::open_in_memory().unwrap();
        let seen = |id: &str| WatchedItem {
            item_id: id.into(),
            meta_id: "tt1".into(),
            meta_type: "series".into(),
            name: "One".into(),
            marked_at: 0,
        };
        s.save_progress(
            P,
            &Progress {
                updated_at: 1_000,
                ..progress("tt1:1:1", "tt1", 95.0)
            },
        )
        .unwrap();
        s.set_watched(P, &seen("tt1:1:1")).unwrap();
        s.save_progress(
            P,
            &Progress {
                updated_at: 2_000,
                ..progress("tt1:1:2", "tt1", 95.0)
            },
        )
        .unwrap();
        // Finishing marks it seen; the person took the mark off again: keep the position.
        s.unset_watched(P, "tt1:1:2").unwrap();
        s.save_progress(
            P,
            &Progress {
                updated_at: 3_000,
                ..progress("tt1:1:3", "tt1", 50.0)
            },
        )
        .unwrap();
        s.set_watched(P, &seen("tt1:1:3")).unwrap();
        assert_eq!(s.prune_finished_progress().unwrap(), 1);
        let left: Vec<String> = s
            .all_progress(P)
            .unwrap()
            .into_iter()
            .map(|p| p.video_id)
            .collect();
        assert_eq!(left.len(), 2);
        assert!(!left.contains(&"tt1:1:1".to_string()));
        let stones: i64 = s
            .conn
            .query_row(
                "SELECT COUNT(*) FROM tombstones WHERE kind = 'progress' AND item_key = 'tt1:1:1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(stones, 1, "the cloud copy goes too");
    }

    fn ids(s: &Store) -> Vec<String> {
        s.continue_watching(P, 10)
            .unwrap()
            .into_iter()
            .map(|p| p.video_id)
            .collect()
    }

    /// The player finishes episode 4, queues episode 5 at 0 and then saves episode 4 again
    /// as it leaves (credits, Back, the page closing): the series stays on the row, at 5.
    #[test]
    fn leaving_after_the_credits_keeps_the_queued_next_episode() {
        let s = Store::open_in_memory().unwrap();
        s.save_progress(P, &progress("tt1:1:4", "tt1", 50.0))
            .unwrap();
        s.save_progress(P, &progress("tt1:1:4", "tt1", 96.0))
            .unwrap();
        s.save_progress(
            P,
            &Progress {
                position_secs: 0.0,
                ..progress("tt1:1:5", "tt1", 0.0)
            },
        )
        .unwrap();
        assert_eq!(ids(&s), ["tt1:1:5"]);
        s.save_progress(P, &progress("tt1:1:4", "tt1", 97.0))
            .unwrap();
        s.save_progress(P, &progress("tt1:1:4", "tt1", 98.0))
            .unwrap();
        assert_eq!(ids(&s), ["tt1:1:5"]);
        assert_eq!(
            s.progress(P, "tt1:1:4").unwrap().unwrap().position_secs,
            98.0
        );
    }

    /// Another device whose clock runs ahead wrote episode 2 "in the future": what this
    /// device plays now still becomes the current episode.
    #[test]
    fn a_local_save_beats_a_clock_ahead_elsewhere() {
        let s = Store::open_in_memory().unwrap();
        let ahead = now() + 600;
        s.save_progress(
            P,
            &Progress {
                updated_at: ahead,
                ..progress("tt1:1:2", "tt1", 30.0)
            },
        )
        .unwrap();
        s.save_progress(P, &progress("tt1:1:3", "tt1", 10.0))
            .unwrap();
        assert_eq!(ids(&s), ["tt1:1:3"]);
    }

    /// Skipping to the end marks an episode seen; watching it again from earlier brings
    /// it back to the row.
    #[test]
    fn watching_again_after_a_seen_mark_shows_it_again() {
        let s = Store::open_in_memory().unwrap();
        let earlier = now() - 100;
        s.save_progress(
            P,
            &Progress {
                updated_at: earlier,
                ..progress("tt1:1:2", "tt1", 95.0)
            },
        )
        .unwrap();
        assert!(ids(&s).is_empty());
        s.save_progress(P, &progress("tt1:1:2", "tt1", 50.0))
            .unwrap();
        assert_eq!(ids(&s), ["tt1:1:2"]);
        // Marking it seen now hides it again.
        s.set_watched(
            P,
            &WatchedItem {
                item_id: "tt1:1:2".into(),
                meta_id: "tt1".into(),
                meta_type: "series".into(),
                name: "One".into(),
                marked_at: 0,
            },
        )
        .unwrap();
        assert!(ids(&s).is_empty());
    }

    #[test]
    fn continue_watching_uses_an_index() {
        let s = Store::open_in_memory().unwrap();
        let plan: String = s
            .conn
            .query_row(
                "EXPLAIN QUERY PLAN SELECT MAX(q.updated_at) FROM progress q
                 WHERE q.profile_id = 1 AND q.meta_id = 'tt1'",
                [],
                |r| r.get(3),
            )
            .unwrap();
        assert!(plan.contains("progress_meta"), "{plan}");
    }

    #[test]
    fn continue_watching_skips_finished_items() {
        let s = Store::open_in_memory().unwrap();
        s.save_progress(P, &progress("tt1:1:1", "tt1", 50.0))
            .unwrap();
        s.save_progress(P, &progress("tt2", "tt2", 95.0)).unwrap();
        let items = s.continue_watching(P, 10).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].meta_id, "tt1");
        assert!(s.progress(P, "tt2").unwrap().unwrap().is_finished());
        // Finishing marks the video as seen.
        assert_eq!(s.watched_for(P, "tt2").unwrap(), ["tt2"]);
    }

    /// The newest position of a title is what keeps an older, unfinished episode out of
    /// "continue watching": pruning it would bring that episode back, on every device.
    #[test]
    fn pruning_keeps_the_newest_position_of_each_title() {
        let s = Store::open_in_memory().unwrap();
        let at = |video: &str, pos: f64, when: i64| Progress {
            updated_at: when,
            ..progress(video, "tt1", pos)
        };
        let seen = |id: &str| WatchedItem {
            item_id: id.into(),
            meta_id: "tt1".into(),
            meta_type: "series".into(),
            name: "One".into(),
            marked_at: 0,
        };
        s.save_progress(P, &at("tt1:1:2", 40.0, 1_000)).unwrap();
        s.save_progress(P, &at("tt1:1:3", 98.0, 2_000)).unwrap();
        s.set_watched(P, &seen("tt1:1:3")).unwrap();
        s.save_progress(P, &at("tt1:1:4", 99.0, 3_000)).unwrap();
        s.set_watched(P, &seen("tt1:1:4")).unwrap();
        assert!(s.continue_watching(P, 10).unwrap().is_empty());
        assert_eq!(
            s.prune_finished_progress().unwrap(),
            1,
            "only episode 3 goes"
        );
        assert!(s.continue_watching(P, 10).unwrap().is_empty());
    }

    #[test]
    fn continue_watching_follows_the_latest_episode() {
        let s = Store::open_in_memory().unwrap();
        let at = |video: &str, pos: f64, when: i64| Progress {
            updated_at: when,
            ..progress(video, "tt1", pos)
        };
        // Episode 2 left halfway long ago, then episodes 3 and 4 watched to the end.
        s.save_progress(P, &at("tt1:1:2", 40.0, 1_000)).unwrap();
        s.save_progress(P, &at("tt1:1:3", 98.0, 2_000)).unwrap();
        s.save_progress(P, &at("tt1:1:4", 99.0, 3_000)).unwrap();
        // The series is done for now: no jumping back to the old episode 2.
        assert!(s.continue_watching(P, 10).unwrap().is_empty());
        // The player queues the next episode (position 0) when one finishes.
        s.save_progress(P, &at("tt1:1:5", 0.0, 3_000)).unwrap();
        let items = s.continue_watching(P, 10).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].video_id, "tt1:1:5");
        // Starting it moves the card along.
        s.save_progress(P, &at("tt1:1:5", 20.0, 3_100)).unwrap();
        assert_eq!(s.continue_watching(P, 10).unwrap()[0].position_secs, 20.0);
    }

    #[test]
    fn progress_keeps_background_when_a_later_save_has_none() {
        let s = Store::open_in_memory().unwrap();
        let mut p = progress("tt1:1:1", "tt1", 10.0);
        p.background = Some("https://img/bg.jpg".into());
        s.save_progress(P, &p).unwrap();
        s.save_progress(P, &progress("tt1:1:1", "tt1", 20.0))
            .unwrap();
        let got = s.progress(P, "tt1:1:1").unwrap().unwrap();
        assert_eq!(got.position_secs, 20.0);
        assert_eq!(got.background.as_deref(), Some("https://img/bg.jpg"));
        assert_eq!(
            s.continue_watching(P, 5).unwrap()[0].background.as_deref(),
            Some("https://img/bg.jpg")
        );
    }
}
