//! Playback positions and "continue watching".

use rusqlite::{OptionalExtension, params};

use super::{FINISHED_AT, Progress, SeenMark, Store, now};
use crate::error::Result;

impl Store {
    /// Save a position. Reaching the end also marks the video as watched.
    ///
    /// A position saved here (`updated_at` 0) becomes its title's newest, even when another
    /// device with a clock running ahead wrote a later time for another episode: what this
    /// device plays now is what "continue watching" shows. It is also dated after the video's
    /// own seen mark, so watching it again brings it back to the row on every device. Saving
    /// an already finished video again (the player leaving during the credits) keeps its time,
    /// so it never overtakes the next episode queued meanwhile.
    ///
    /// A position the player couldn't read (not a finite number) is ignored: the last good
    /// one stays instead of the save failing.
    pub fn save_progress(&self, profile: i64, p: &Progress) -> Result<()> {
        if !p.position_secs.is_finite() || !p.duration_secs.is_finite() {
            return Ok(());
        }
        self.atomically(|| self.save_progress_inner(profile, p))
    }

    fn save_progress_inner(&self, profile: i64, p: &Progress) -> Result<()> {
        let at = if p.updated_at > 0 {
            p.updated_at
        } else {
            let (newest, seen): (Option<i64>, Option<i64>) = self.conn.query_row(
                "SELECT (SELECT MAX(updated_at) FROM progress WHERE profile_id = ?1 AND meta_id = ?2),
                        (SELECT marked_at FROM watched WHERE profile_id = ?1 AND item_id = ?3)",
                params![profile, p.meta_id, p.video_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            let after = |t: Option<i64>| t.map_or(0, |t| t.saturating_add(1));
            now().max(after(newest)).max(after(seen))
        };
        let was_finished: bool = self
            .conn
            .query_row(
                "SELECT duration_secs > 0 AND position_secs / duration_secs >= ?3
                 FROM progress WHERE profile_id = ?1 AND video_id = ?2",
                params![profile, p.video_id, FINISHED_AT],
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
                 WHEN duration_secs > 0 AND position_secs / duration_secs >= ?12
                  AND excluded.duration_secs > 0
                  AND excluded.position_secs / excluded.duration_secs >= ?12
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
                p.stream,
                FINISHED_AT
            ],
        )?;
        self.clear_tombstone(profile, "progress", &p.video_id)?;
        // Already finished before: the seen mark keeps its time too (see above).
        if p.is_finished() && !was_finished {
            self.mark_seen(
                profile,
                &SeenMark {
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

    /// Latest activity per title, including seen marks after pruning. A queued episode
    /// at zero is not a viewing. The date on the card is the activity time, in seconds.
    pub fn watch_history(&self, profile: i64) -> Result<Vec<super::LibraryItem>> {
        let mut stmt = self.conn.prepare(
            "WITH activity AS (
                SELECT meta_id, meta_type, name, poster, updated_at AS at, video_id AS video, 0 AS source
                  FROM progress WHERE profile_id = ?1 AND position_secs > 0
                UNION ALL
                SELECT meta_id, meta_type, name, NULL, marked_at, item_id, 1
                  FROM watched WHERE profile_id = ?1
             ), ranked AS (
                SELECT *, ROW_NUMBER() OVER (
                    PARTITION BY meta_id ORDER BY at DESC, source, video DESC
                ) AS rank, MAX(poster) OVER (PARTITION BY meta_id) AS art FROM activity
             )
             SELECT r.meta_id, r.meta_type, r.name, COALESCE(r.poster, r.art, l.poster), r.at
             FROM ranked r LEFT JOIN library l ON l.profile_id = ?1 AND l.meta_id = r.meta_id
             WHERE r.rank = 1 ORDER BY r.at DESC, r.meta_id",
        )?;
        let rows = stmt.query_map([profile], |r| {
            Ok(super::LibraryItem {
                meta_id: r.get(0)?,
                meta_type: r.get(1)?,
                name: r.get(2)?,
                poster: r.get(3)?,
                added_at: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Forget a whole title on all devices, the time watched too, without touching saved titles,
    /// lists or taste marks. The account's page does the same (R-SYNC-13).
    pub fn forget_title(&self, profile: i64, uid: &str, meta_id: &str) -> Result<()> {
        self.check_viewer(profile, uid)?;
        self.atomically(|| {
            // One stopped near its end has no mark here and does in the connected services
            // (R-TRK-4): without this the next import would put the title back.
            for id in self.remove_from_continue_watching_inner(profile, meta_id)? {
                self.tombstone(profile, "watched", &id)?;
            }
            for id in self.seen_marks_for(profile, meta_id)? {
                self.unmark_seen(profile, &id)?;
            }
            self.forget_viewing(profile, Some(meta_id))
        })
    }

    /// The most cards "Continue watching" shows (R-LIB-4).
    pub const CONTINUE_WATCHING_CARDS: usize = 20;

    /// One entry per title, most recent first: the episode (or film) touched last, when it is
    /// unfinished and not marked as seen. A finished episode doesn't send the card back to an
    /// older one; the player queues the next episode instead (position 0).
    pub fn continue_watching(&self, profile: i64, limit: usize) -> Result<Vec<Progress>> {
        let mut stmt = self.conn.prepare(CONTINUE_WATCHING)?;
        let rows = stmt.query_map(params![profile, limit as i64, FINISHED_AT], row_to_progress)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Forget the position of finished videos that also have a seen mark (their cloud copy
    /// goes too): they never show in "continue watching" again, and progress would otherwise
    /// only grow. Not one finished within a day: its player may still be open, and saving it
    /// anew would date it after the next episode, waiting in "continue watching" since the
    /// credits. Returns how many were dropped.
    pub fn prune_finished_progress(&self) -> Result<usize> {
        let done: Vec<(i64, String)> = {
            let mut stmt = self.conn.prepare(
                "SELECT profile_id, video_id FROM progress p
                 WHERE duration_secs > 0 AND position_secs / duration_secs >= ?1
                   AND EXISTS (SELECT 1 FROM watched w
                               WHERE w.profile_id = p.profile_id AND w.item_id = p.video_id)
                   -- The title's newest position stays: it is what keeps an older,
                   -- unfinished episode out of continue watching.
                   AND p.updated_at < (SELECT MAX(q.updated_at) FROM progress q
                                       WHERE q.profile_id = p.profile_id AND q.meta_id = p.meta_id)
                   AND p.updated_at < ?2",
            )?;
            stmt.query_map(params![FINISHED_AT, now() - 24 * 3600], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?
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
    pub fn remove_from_continue_watching(&self, profile: i64, meta_id: &str) -> Result<()> {
        self.atomically(|| self.remove_from_continue_watching_inner(profile, meta_id))
            .map(|_| ())
    }

    /// Answers the videos it forgot.
    fn remove_from_continue_watching_inner(
        &self,
        profile: i64,
        meta_id: &str,
    ) -> Result<Vec<String>> {
        let videos: Vec<String> = {
            let mut stmt = self
                .conn
                .prepare("SELECT video_id FROM progress WHERE profile_id = ?1 AND meta_id = ?2")?;
            stmt.query_map(params![profile, meta_id], |r| r.get(0))?
                .collect::<Result<_, _>>()?
        };
        for v in &videos {
            self.tombstone(profile, "progress", v)?;
        }
        self.conn.execute(
            "DELETE FROM progress WHERE profile_id = ?1 AND meta_id = ?2",
            params![profile, meta_id],
        )?;
        Ok(videos)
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

/// One row per title for "continue watching" (see [`Store::continue_watching`]).
const CONTINUE_WATCHING: &str =
    "SELECT video_id, meta_id, meta_type, name, poster, position_secs, duration_secs,
           updated_at, background, stream
    FROM progress p
    WHERE profile_id = ?1
      AND updated_at = (SELECT MAX(q.updated_at) FROM progress q
                        WHERE q.profile_id = p.profile_id AND q.meta_id = p.meta_id)
      AND duration_secs > 0 AND position_secs / duration_secs < ?3
      -- Two episodes from the same second (two devices) that could both show: the
      -- highest id, so every device shows the same one. (`+` keeps the lookup on the
      -- title's index: on the primary key it read every later video id, 30x slower.)
      AND NOT EXISTS (SELECT 1 FROM progress t
                      WHERE t.profile_id = p.profile_id AND t.meta_id = p.meta_id
                        AND t.updated_at = p.updated_at AND +t.video_id > p.video_id
                        AND t.duration_secs > 0
                        AND t.position_secs / t.duration_secs < ?3
                        AND NOT EXISTS (SELECT 1 FROM watched v
                                        WHERE v.profile_id = t.profile_id
                                          AND v.item_id = t.video_id
                                          AND v.marked_at >= t.updated_at))
      -- A seen mark hides it only when given after this position: watching an episode
      -- again (or skipping past its end and back) puts it back on the row.
      AND NOT EXISTS (SELECT 1 FROM watched w
                      WHERE w.profile_id = p.profile_id AND w.item_id = p.video_id
                        AND w.marked_at >= p.updated_at)
    ORDER BY updated_at DESC, meta_id
    LIMIT ?2";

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

    #[test]
    fn history_groups_episodes_ignores_the_queue_and_forgets_only_this_viewers_title() {
        let s = Store::open_in_memory().unwrap();
        let p = s.create_profile("Ana", "#111111", None).unwrap();
        for (id, at, pos) in [("a", 1, 98.), ("b", 2, 42.), ("c", 3, 0.)] {
            s.save_progress(
                p.id,
                &Progress {
                    updated_at: at,
                    ..progress(id, "show", pos)
                },
            )
            .unwrap();
        }
        s.save_progress(p.id, &progress("queued", "next", 0.))
            .unwrap();
        s.save_progress(P, &progress("a", "show", 30.)).unwrap();
        s.mark_seen(
            p.id,
            &SeenMark {
                item_id: "film".into(),
                meta_id: "film".into(),
                name: "Film".into(),
                meta_type: "movie".into(),
                marked_at: 4,
            },
        )
        .unwrap();
        s.add_to_library(p.id, "show", "series", "Show", None)
            .unwrap();
        s.prune_finished_progress().unwrap();
        let h = s.watch_history(p.id).unwrap();
        assert_eq!(h.len(), 2);
        assert_eq!(h[0].meta_id, "film");
        assert_eq!(h[1].added_at, 2);
        assert!(s.forget_title(P, &p.uid, "show").is_err());
        s.forget_title(p.id, &p.uid, "show").unwrap();
        assert_eq!(s.watch_history(p.id).unwrap().len(), 1);
        assert_eq!(s.watch_history(P).unwrap().len(), 1);
        assert_eq!(s.library(p.id).unwrap().len(), 1);
        assert!(s.seen_marks_for(p.id, "show").unwrap().is_empty());
        assert!(s.progress(p.id, "c").unwrap().is_none());
        assert_eq!(s.conn.query_row("SELECT COUNT(*) FROM tombstones WHERE profile_id=?1 AND kind='watched' AND item_key='a'",[p.id], |r| r.get::<_,i64>(0)).unwrap(),1);
    }

    /// Finished episodes that also carry a seen mark don't need their position any more:
    /// pruning them keeps the progress table (and its cloud copy) from growing for good.
    #[test]
    fn finished_and_seen_progress_is_pruned() {
        let s = Store::open_in_memory().unwrap();
        let seen = |id: &str| SeenMark {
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
        s.mark_seen(P, &seen("tt1:1:1")).unwrap();
        s.save_progress(
            P,
            &Progress {
                updated_at: 2_000,
                ..progress("tt1:1:2", "tt1", 95.0)
            },
        )
        .unwrap();
        // Finishing marks it seen; the person took the mark off again: keep the position.
        s.unmark_seen(P, "tt1:1:2").unwrap();
        s.save_progress(
            P,
            &Progress {
                updated_at: 3_000,
                ..progress("tt1:1:3", "tt1", 50.0)
            },
        )
        .unwrap();
        s.mark_seen(P, &seen("tt1:1:3")).unwrap();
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
        s.mark_seen(
            P,
            &SeenMark {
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

    /// The seen mark came from a device whose clock runs ahead: watching the episode again
    /// here still brings it back to the row, as it does when the clocks agree.
    #[test]
    fn watching_again_beats_a_seen_mark_dated_ahead_of_this_clock() {
        let s = Store::open_in_memory().unwrap();
        s.save_progress(
            P,
            &Progress {
                updated_at: now() - 100,
                ..progress("tt1:1:2", "tt1", 50.0)
            },
        )
        .unwrap();
        s.mark_seen(
            P,
            &SeenMark {
                item_id: "tt1:1:2".into(),
                meta_id: "tt1".into(),
                meta_type: "series".into(),
                name: "One".into(),
                marked_at: now() + 600,
            },
        )
        .unwrap();
        assert!(ids(&s).is_empty());
        s.save_progress(P, &progress("tt1:1:2", "tt1", 60.0))
            .unwrap();
        assert_eq!(ids(&s), ["tt1:1:2"]);
    }

    /// Two devices wrote two episodes of one title in the same second: every device shows the
    /// same one (an unfinished one over a finished one, then the highest id), not whichever
    /// row SQLite happened to read first.
    #[test]
    fn a_tie_between_episodes_settles_the_same_everywhere() {
        let at = |video: &str, pos: f64| Progress {
            updated_at: 1_000,
            ..progress(video, "tt1", pos)
        };
        for order in [["tt1:1:4", "tt1:1:5"], ["tt1:1:5", "tt1:1:4"]] {
            let s = Store::open_in_memory().unwrap();
            for v in order {
                s.save_progress(P, &at(v, 30.0)).unwrap();
            }
            assert_eq!(ids(&s), ["tt1:1:5"], "{order:?}");
        }
        // Finished and unfinished at the same time: the unfinished one stays on the row.
        let s = Store::open_in_memory().unwrap();
        s.save_progress(P, &at("tt1:1:9", 97.0)).unwrap();
        s.save_progress(P, &at("tt1:1:10", 0.0)).unwrap();
        assert_eq!(ids(&s), ["tt1:1:10"]);
        // The one that wins the tie is marked seen: the other shows, the title stays.
        let s = Store::open_in_memory().unwrap();
        s.save_progress(P, &at("tt1:1:4", 30.0)).unwrap();
        s.save_progress(P, &at("tt1:1:5", 30.0)).unwrap();
        s.mark_seen(
            P,
            &SeenMark {
                item_id: "tt1:1:5".into(),
                meta_id: "tt1".into(),
                meta_type: "series".into(),
                name: "One".into(),
                marked_at: 2_000,
            },
        )
        .unwrap();
        assert_eq!(ids(&s), ["tt1:1:4"]);
    }

    /// A save is one change: when part of it fails (the seen mark that finishing adds), the
    /// position is not left behind half done.
    #[test]
    fn a_save_lands_whole_or_not_at_all() {
        let s = Store::open_in_memory().unwrap();
        s.save_progress(P, &progress("tt2", "tt2", 50.0)).unwrap();
        s.conn
            .execute_batch(
                "CREATE TEMP TRIGGER refuse BEFORE INSERT ON watched
                 BEGIN SELECT RAISE(ABORT, 'refused'); END;",
            )
            .unwrap();
        assert!(s.save_progress(P, &progress("tt2", "tt2", 95.0)).is_err());
        assert_eq!(s.progress(P, "tt2").unwrap().unwrap().position_secs, 50.0);
    }

    /// A position the player couldn't read (NaN, infinite) is not a place to come back to:
    /// it is ignored instead of failing, and the last good one stays.
    #[test]
    fn an_unreadable_position_keeps_the_last_good_one() {
        let s = Store::open_in_memory().unwrap();
        s.save_progress(P, &progress("tt2", "tt2", 50.0)).unwrap();
        for (pos, len) in [(f64::NAN, 100.0), (10.0, f64::INFINITY), (10.0, f64::NAN)] {
            let p = Progress {
                position_secs: pos,
                duration_secs: len,
                ..progress("tt2", "tt2", 0.0)
            };
            s.save_progress(P, &p).unwrap();
        }
        assert_eq!(s.progress(P, "tt2").unwrap().unwrap().position_secs, 50.0);
        assert_eq!(ids(&s), ["tt2"]);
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
        // The tie-break looks the title up by its index too, not along the primary key.
        let mut stmt = s
            .conn
            .prepare(&format!("EXPLAIN QUERY PLAN {CONTINUE_WATCHING}"))
            .unwrap();
        let steps: Vec<String> = stmt
            .query_map(params![P, 20, FINISHED_AT], |r| r.get(3))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert!(
            steps
                .iter()
                .any(|l| l.starts_with("SEARCH t USING INDEX progress_meta")),
            "{steps:#?}"
        );
    }

    /// A sync during the credits forgets finished episodes, but not the one still open in the
    /// player: saved once more as the app closes, it would come back as the title's newest and
    /// take the next episode's place (R-LIB-5).
    #[test]
    fn a_sync_in_the_credits_keeps_the_next_episode_waiting() {
        let s = Store::open_in_memory().unwrap();
        let at = |video: &str, position: f64| progress(video, "tt9", position);
        s.save_progress(P, &at("tt9:1:1", 95.0)).unwrap();
        s.save_progress(P, &at("tt9:1:2", 0.0)).unwrap();
        s.prune_finished_progress().unwrap();
        s.save_progress(P, &at("tt9:1:1", 97.0)).unwrap();
        let waiting = s.continue_watching(P, 10).unwrap();
        assert_eq!(
            waiting.first().map(|p| p.video_id.as_str()),
            Some("tt9:1:2")
        );
    }

    /// The home screen asks for the row at every visit: on a long history (the cloud keeps up
    /// to 20,000 positions) it must stay quick, tie-break included.
    #[test]
    fn continue_watching_is_quick_on_a_long_history() {
        let s = Store::open_in_memory().unwrap();
        let tx = s.conn.unchecked_transaction().unwrap();
        for title in 0..400 {
            for ep in 0..50 {
                let meta = format!("tt{title:05}");
                s.save_progress(
                    P,
                    &Progress {
                        updated_at: 1_000 + ep,
                        ..progress(&format!("{meta}:1:{ep}"), &meta, 30.0)
                    },
                )
                .unwrap();
            }
        }
        tx.commit().unwrap();
        let took = (0..3)
            .map(|_| {
                let t = std::time::Instant::now();
                assert_eq!(s.continue_watching(P, 20).unwrap().len(), 20);
                t.elapsed()
            })
            .min()
            .unwrap();
        // ~18 ms in a debug build (500 ms when the tie lookup used the wrong index).
        let limit = if cfg!(debug_assertions) { 150 } else { 40 };
        assert!(took < std::time::Duration::from_millis(limit), "{took:?}");
    }

    /// Exactly the threshold is finished, in the query as in `is_finished`: the card leaves
    /// "continue watching" and the video gets its seen mark; a hair under it stays.
    #[test]
    fn exactly_the_threshold_counts_as_finished() {
        let s = Store::open_in_memory().unwrap();
        let at = FINISHED_AT * 100.0;
        s.save_progress(P, &progress("tt1", "tt1", at)).unwrap();
        s.save_progress(P, &progress("tt2", "tt2", at - 0.1))
            .unwrap();
        assert!(s.progress(P, "tt1").unwrap().unwrap().is_finished());
        let row: Vec<String> = s
            .continue_watching(P, 10)
            .unwrap()
            .into_iter()
            .map(|p| p.meta_id)
            .collect();
        assert_eq!(row, ["tt2"]);
        assert_eq!(s.seen_marks_for(P, "tt1").unwrap(), ["tt1"]);
        assert!(s.seen_marks_for(P, "tt2").unwrap().is_empty());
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
        assert_eq!(s.seen_marks_for(P, "tt2").unwrap(), ["tt2"]);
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
        let seen = |id: &str| SeenMark {
            item_id: id.into(),
            meta_id: "tt1".into(),
            meta_type: "series".into(),
            name: "One".into(),
            marked_at: 0,
        };
        s.save_progress(P, &at("tt1:1:2", 40.0, 1_000)).unwrap();
        s.save_progress(P, &at("tt1:1:3", 98.0, 2_000)).unwrap();
        s.mark_seen(P, &seen("tt1:1:3")).unwrap();
        s.save_progress(P, &at("tt1:1:4", 99.0, 3_000)).unwrap();
        s.mark_seen(P, &seen("tt1:1:4")).unwrap();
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
