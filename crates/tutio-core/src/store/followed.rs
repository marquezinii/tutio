//! The series a profile follows: the ones in its library or in Continue watching (R-DESC-1).

use std::collections::{BTreeMap, HashMap, HashSet};

use rusqlite::params;

use super::Store;
use crate::error::Result;

/// Kinds of title whose episodes come out over time. Movies don't, and Stremio's `tv` is live
/// channels.
pub const EPISODIC: [&str; 2] = ["series", "anime"];

/// A series the profile follows, with what it has seen of it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FollowedSeries {
    pub meta_id: String,
    pub meta_type: String,
    /// The name and poster saved with it (the add-on's, when it was saved).
    pub name: String,
    pub poster: Option<String>,
    /// Episodes marked as seen.
    pub seen: HashSet<String>,
    /// Episodes the profile got to: marked as seen, or played a bit (a position past 0; the
    /// next episode the player queues at 0 isn't watched yet).
    pub watched: HashSet<String>,
    /// The last time it watched or marked anything of the series (Unix seconds); `None` when
    /// it only sits in the library. With nothing but a queued episode (a series brought from
    /// Stremio, which doesn't say what came before), the date it was queued.
    pub last_activity: Option<i64>,
    /// The latest of its library date, positions and seen marks: the most recent come first.
    pub(crate) recent: i64,
}

/// The entry for a series, made on first sight.
fn entry(
    found: &mut BTreeMap<String, FollowedSeries>,
    (meta_id, meta_type, name, poster, at): (String, String, String, Option<String>, i64),
) -> &mut FollowedSeries {
    let f = found
        .entry(meta_id.clone())
        .or_insert_with(|| FollowedSeries {
            meta_id,
            meta_type,
            name,
            ..FollowedSeries::default()
        });
    f.poster = f.poster.take().or(poster);
    f.recent = f.recent.max(at);
    f
}

impl FollowedSeries {
    fn watched_at(&mut self, item_id: String, at: i64) {
        self.watched.insert(item_id);
        self.last_activity = Some(self.last_activity.map_or(at, |t| t.max(at)));
    }
}

impl Store {
    /// The series in the profile's library or in its Continue watching (any saved position),
    /// the most recently added, watched or marked first, at most `limit` of them.
    pub fn followed_series(&self, profile: i64, limit: usize) -> Result<Vec<FollowedSeries>> {
        let mut found: BTreeMap<String, FollowedSeries> = BTreeMap::new();
        // The library first: its name and poster are the ones the person saved.
        let mut stmt = self.conn.prepare(
            "SELECT meta_id, meta_type, name, poster, added_at FROM library
             WHERE profile_id = ?1 AND meta_type IN (?2, ?3)",
        )?;
        let rows = stmt.query_map(params![profile, EPISODIC[0], EPISODIC[1]], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })?;
        for row in rows {
            entry(&mut found, row?);
        }
        let mut stmt = self.conn.prepare(
            "SELECT meta_id, meta_type, name, poster, updated_at, video_id, position_secs > 0
             FROM progress WHERE profile_id = ?1 AND meta_type IN (?2, ?3)",
        )?;
        let rows = stmt.query_map(params![profile, EPISODIC[0], EPISODIC[1]], |r| {
            let series = (r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?);
            Ok((series, r.get::<_, String>(5)?, r.get::<_, bool>(6)?))
        })?;
        let mut queued: HashMap<String, i64> = HashMap::new();
        for row in rows {
            let (series, video_id, played) = row?;
            let at = series.4;
            let f = entry(&mut found, series);
            if played {
                f.watched_at(video_id, at);
            } else {
                let newest = queued.entry(f.meta_id.clone()).or_insert(at);
                *newest = at.max(*newest);
            }
        }
        // Seen marks count only for series already followed: a series marked seen long ago
        // and dropped from the library is not followed any more.
        let mut stmt = self.conn.prepare(
            "SELECT meta_id, item_id, marked_at FROM watched
             WHERE profile_id = ?1 AND meta_type IN (?2, ?3)",
        )?;
        let rows = stmt.query_map(params![profile, EPISODIC[0], EPISODIC[1]], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })?;
        for row in rows {
            let (meta_id, item_id, at) = row?;
            if let Some(f) = found.get_mut(&meta_id) {
                f.seen.insert(item_id.clone());
                f.watched_at(item_id, at);
                f.recent = f.recent.max(at);
            }
        }
        for (meta_id, at) in queued {
            if let Some(f) = found.get_mut(&meta_id) {
                f.last_activity.get_or_insert(at);
            }
        }
        let mut list: Vec<FollowedSeries> = found.into_values().collect();
        // Newest first; the id breaks ties so the cap always keeps the same ones.
        list.sort_by(|a, b| {
            b.recent
                .cmp(&a.recent)
                .then_with(|| a.meta_id.cmp(&b.meta_id))
        });
        list.truncate(limit);
        Ok(list)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::SeenMark;
    use crate::store::tests::{P, progress};

    fn seen(item: &str, meta: &str) -> SeenMark {
        SeenMark {
            item_id: item.into(),
            meta_id: meta.into(),
            meta_type: "series".into(),
            name: meta.into(),
            marked_at: 0,
        }
    }

    /// Followed: series in the library or with a saved position; never movies, never a series
    /// only marked seen, never another profile's.
    #[test]
    fn followed_series_are_the_librarys_and_continue_watchings() {
        let s = Store::open_in_memory().unwrap();
        s.add_to_library(P, "tt1", "series", "One", Some("one.jpg"))
            .unwrap();
        s.add_to_library(P, "tt9", "movie", "Film", None).unwrap();
        s.save_progress(P, &progress("tt2:1:3", "tt2", 30.0))
            .unwrap();
        s.mark_seen(P, &seen("tt1:1:1", "tt1")).unwrap();
        s.mark_seen(P, &seen("tt3:1:1", "tt3")).unwrap();
        let other = s.create_profile("Ana", "#fff", None).unwrap().id;
        s.add_to_library(other, "tt4", "series", "Four", None)
            .unwrap();

        let list = s.followed_series(P, 10).unwrap();
        let ids: Vec<&str> = list.iter().map(|f| f.meta_id.as_str()).collect();
        assert_eq!(ids.len(), 2);
        assert!(ids.contains(&"tt1") && ids.contains(&"tt2"), "{ids:?}");
        let one = list.iter().find(|f| f.meta_id == "tt1").unwrap();
        assert_eq!(one.name, "One");
        assert_eq!(one.poster.as_deref(), Some("one.jpg"));
        assert_eq!(one.seen, HashSet::from(["tt1:1:1".to_owned()]));
        assert!(
            list.iter()
                .find(|f| f.meta_id == "tt2")
                .unwrap()
                .seen
                .is_empty()
        );
        // Only in the library: nothing watched, no activity.
        let one_seen = list.iter().find(|f| f.meta_id == "tt1").unwrap();
        assert_eq!(one_seen.watched, one_seen.seen);
        assert!(one_seen.last_activity.is_some());
    }

    /// Watched: marked seen or played a bit. The next episode the player queues (position 0)
    /// isn't, and its date isn't activity either.
    #[test]
    fn a_queued_next_episode_is_not_watched() {
        let s = Store::open_in_memory().unwrap();
        s.save_progress(
            P,
            &crate::store::Progress {
                updated_at: 1_000,
                ..progress("tt1:1:5", "tt1", 30.0)
            },
        )
        .unwrap();
        s.save_progress(
            P,
            &crate::store::Progress {
                updated_at: 2_000,
                ..progress("tt1:1:6", "tt1", 0.0)
            },
        )
        .unwrap();
        s.add_to_library(P, "tt2", "series", "Two", None).unwrap();
        let list = s.followed_series(P, 10).unwrap();
        let one = list.iter().find(|f| f.meta_id == "tt1").unwrap();
        assert_eq!(one.watched, HashSet::from(["tt1:1:5".to_owned()]));
        assert_eq!(one.last_activity, Some(1_000));
        let two = list.iter().find(|f| f.meta_id == "tt2").unwrap();
        assert!(two.watched.is_empty());
        assert_eq!(two.last_activity, None);
    }

    /// A series brought from Stremio between two episodes: the next one waits and nothing says
    /// what came before. What comes out after that is a new episode (R-DESC-2); what was out
    /// already isn't.
    #[test]
    fn a_series_with_only_a_queued_episode_has_new_ones_from_then_on() {
        let s = Store::open_in_memory().unwrap();
        s.save_progress(
            P,
            &crate::store::Progress {
                updated_at: 1_800_000_000,
                ..progress("tt1:1:2", "tt1", 0.0)
            },
        )
        .unwrap();
        let list = s.followed_series(P, 10).unwrap();
        assert!(list[0].watched.is_empty());
        assert_eq!(list[0].last_activity, Some(1_800_000_000));
        let videos = |third: &str| -> Vec<crate::types::Video> {
            serde_json::from_value(serde_json::json!([
                {"id": "tt1:1:1", "season": 1, "episode": 1, "released": "2026-12-01T20:00:00Z"},
                {"id": "tt1:1:2", "season": 1, "episode": 2, "released": "2026-12-08T20:00:00Z"},
                {"id": "tt1:1:3", "season": 1, "episode": 3, "released": third},
            ]))
            .unwrap()
        };
        // 1_800_000_000 is 2027-01-15.
        let now = 1_800_000_000 + 20 * 86_400;
        let new = |third| crate::episodes::has_new_episode(&list[0], &videos(third), now);
        assert!(new("2027-01-22T20:00:00Z"));
        assert!(!new("2026-12-15T20:00:00Z"));
    }

    /// Over the cap, the series touched most recently stay.
    #[test]
    fn the_cap_keeps_the_most_recent() {
        let s = Store::open_in_memory().unwrap();
        for (i, id) in ["tt1", "tt2", "tt3"].iter().enumerate() {
            s.save_progress(
                P,
                &crate::store::Progress {
                    updated_at: 1_000 + i as i64,
                    ..progress(&format!("{id}:1:1"), id, 10.0)
                },
            )
            .unwrap();
        }
        let list = s.followed_series(P, 2).unwrap();
        let ids: Vec<&str> = list.iter().map(|f| f.meta_id.as_str()).collect();
        assert_eq!(ids, ["tt3", "tt2"]);
    }
}
