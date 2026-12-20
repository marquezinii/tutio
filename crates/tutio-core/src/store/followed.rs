//! The series a profile follows: the ones in its library or in Continue watching (R-LIB-8).

use std::collections::{BTreeMap, HashSet};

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
    /// The latest of its library date, positions and seen marks: the most recent come first.
    pub(crate) recent: i64,
}

impl Store {
    /// The series in the profile's library or in its Continue watching (any saved position),
    /// the most recently added, watched or marked first, at most `limit` of them.
    pub fn followed_series(&self, profile: i64, limit: usize) -> Result<Vec<FollowedSeries>> {
        let mut found: BTreeMap<String, FollowedSeries> = BTreeMap::new();
        let mut add =
            |meta_id: String, meta_type: String, name: String, poster: Option<String>, at: i64| {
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
            };
        // The library first: its name and poster are the ones the person saved.
        let mut stmt = self.conn.prepare(
            "SELECT meta_id, meta_type, name, poster, added_at FROM library
             WHERE profile_id = ?1 AND meta_type IN (?2, ?3)",
        )?;
        let rows = stmt.query_map(params![profile, EPISODIC[0], EPISODIC[1]], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })?;
        for row in rows {
            let (id, kind, name, poster, at) = row?;
            add(id, kind, name, poster, at);
        }
        let mut stmt = self.conn.prepare(
            "SELECT meta_id, meta_type, name, poster, updated_at FROM progress
             WHERE profile_id = ?1 AND meta_type IN (?2, ?3)",
        )?;
        let rows = stmt.query_map(params![profile, EPISODIC[0], EPISODIC[1]], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })?;
        for row in rows {
            let (id, kind, name, poster, at) = row?;
            add(id, kind, name, poster, at);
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
                f.seen.insert(item_id);
                f.recent = f.recent.max(at);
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
