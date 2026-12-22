//! What the Discover page keeps (R-DESC-5, R-DESC-8, R-DESC-10): what a profile said about titles there
//! ("not interested", "titles you like"), the titles gathered to suggest from, and what is
//! known about the titles of its history. It also reads that history the way taste needs it.
//!
//! On this device only: nothing here has a sync column. A profile's marks go with it into
//! backups (they are choices made by hand, like a list); all of it goes with the profile, and
//! with the account when signing out.

use std::collections::{BTreeMap, HashMap};

use rusqlite::{OptionalExtension, params};

use super::{Store, TasteMark, now};
use crate::error::{Error, Result};
use crate::taste::{Facts, Opinion, Reached, TitleHistory};

/// Marks one profile keeps: past it the oldest go (a mark from years ago says little).
pub const MAX_TASTE_MARKS: usize = 1000;

/// What the titles' kinds are for taste: live channels say nothing about films and series.
const KINDS: &str = "('movie', 'series', 'anime')";

fn opinion_text(o: Opinion) -> &'static str {
    match o {
        Opinion::Like => "like",
        Opinion::NotInterested => "no",
    }
}

fn opinion_from(text: &str) -> Opinion {
    if text == "like" {
        Opinion::Like
    } else {
        Opinion::NotInterested
    }
}

/// The title a row (its id, kind, name and poster first) belongs to, made on first sight.
fn entry<'a>(
    found: &'a mut BTreeMap<String, TitleHistory>,
    r: &rusqlite::Row<'_>,
) -> rusqlite::Result<&'a mut TitleHistory> {
    let id: String = r.get(0)?;
    let h = match found.entry(id) {
        std::collections::btree_map::Entry::Occupied(e) => e.into_mut(),
        std::collections::btree_map::Entry::Vacant(e) => {
            let new = TitleHistory {
                id: e.key().clone(),
                kind: r.get(1)?,
                name: r.get(2)?,
                ..TitleHistory::default()
            };
            e.insert(new)
        }
    };
    h.poster = h.poster.take().or(r.get(3)?);
    Ok(h)
}

impl Store {
    /// What `profile` said about titles on the Discover page, the last ones first.
    pub fn taste_marks(&self, profile: i64) -> Result<Vec<TasteMark>> {
        let mut stmt = self.conn.prepare(
            "SELECT meta_id, meta_type, name, poster, opinion, marked_at FROM taste_marks
             WHERE profile_id = ?1 ORDER BY marked_at DESC, meta_id",
        )?;
        let rows = stmt.query_map([profile], |r| {
            Ok(TasteMark {
                meta_id: r.get(0)?,
                meta_type: r.get(1)?,
                name: r.get(2)?,
                poster: r.get(3)?,
                opinion: opinion_from(&r.get::<_, String>(4)?),
                marked_at: r.get(5)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Records what `profile` says about a title, in place of what it said before.
    pub fn set_taste_mark(&self, profile: i64, mark: &TasteMark) -> Result<()> {
        if mark.meta_id.trim().is_empty() {
            return Err(Error::Invalid("taste_mark_empty".into()));
        }
        let at = if mark.marked_at > 0 {
            mark.marked_at
        } else {
            now()
        };
        self.atomically(|| {
            self.conn.execute(
                "INSERT INTO taste_marks
                   (profile_id, meta_id, meta_type, name, poster, opinion, marked_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT(profile_id, meta_id) DO UPDATE SET
                   meta_type = excluded.meta_type, name = excluded.name,
                   poster = COALESCE(excluded.poster, poster),
                   opinion = excluded.opinion, marked_at = excluded.marked_at",
                params![
                    profile,
                    mark.meta_id,
                    mark.meta_type,
                    mark.name,
                    mark.poster,
                    opinion_text(mark.opinion),
                    at
                ],
            )?;
            self.conn.execute(
                "DELETE FROM taste_marks WHERE profile_id = ?1 AND meta_id NOT IN (
                   SELECT meta_id FROM taste_marks WHERE profile_id = ?1
                   ORDER BY marked_at DESC, meta_id LIMIT ?2)",
                params![profile, MAX_TASTE_MARKS as i64],
            )?;
            Ok(())
        })
    }

    /// Takes back what `profile` said about a title.
    pub fn clear_taste_mark(&self, profile: i64, meta_id: &str) -> Result<()> {
        self.conn.execute(
            "DELETE FROM taste_marks WHERE profile_id = ?1 AND meta_id = ?2",
            params![profile, meta_id],
        )?;
        Ok(())
    }

    /// A mark from a backup: the newer opinion of the title stays.
    pub(super) fn merge_taste_mark(&self, profile: i64, mark: &TasteMark) -> Result<()> {
        let here: Option<i64> = self
            .conn
            .query_row(
                "SELECT marked_at FROM taste_marks WHERE profile_id = ?1 AND meta_id = ?2",
                params![profile, mark.meta_id],
                |r| r.get(0),
            )
            .optional()?;
        if mark.meta_id.trim().is_empty() || here.is_some_and(|at| at >= mark.marked_at) {
            return Ok(());
        }
        self.set_taste_mark(profile, mark)
    }

    /// Everything `profile` did with each title: watched, reached, saved, said. The name and
    /// poster are the ones saved with it.
    pub fn taste_history(&self, profile: i64) -> Result<Vec<TitleHistory>> {
        let mut found: BTreeMap<String, TitleHistory> = BTreeMap::new();
        // Saved first: the library and the lists hold the names and posters the person kept.
        let mut stmt = self.conn.prepare(&format!(
            "SELECT meta_id, meta_type, name, poster, added_at FROM library
             WHERE profile_id = ?1 AND meta_type IN {KINDS}
             UNION ALL
             SELECT meta_id, meta_type, name, poster, added_at FROM list_items
             WHERE profile_id = ?1 AND meta_type IN {KINDS}"
        ))?;
        let mut rows = stmt.query([profile])?;
        while let Some(r) = rows.next()? {
            let h = entry(&mut found, r)?;
            h.saved_at = h.saved_at.max(Some(r.get(4)?));
        }
        let mut stmt = self.conn.prepare(&format!(
            "SELECT meta_id, meta_type, name, poster, updated_at, video_id, position_secs,
                    duration_secs
             FROM progress WHERE profile_id = ?1 AND meta_type IN {KINDS}"
        ))?;
        let mut rows = stmt.query([profile])?;
        while let Some(r) = rows.next()? {
            let (position, duration): (f64, f64) = (r.get(6)?, r.get(7)?);
            entry(&mut found, r)?.reached.push(Reached {
                video: r.get(5)?,
                share: (duration > 0.0).then(|| (position / duration).clamp(0.0, 1.0)),
                at: r.get(4)?,
            });
        }
        let mut stmt = self.conn.prepare(&format!(
            "SELECT meta_id, meta_type, name, NULL, marked_at, item_id
             FROM watched WHERE profile_id = ?1 AND meta_type IN {KINDS}"
        ))?;
        let mut rows = stmt.query([profile])?;
        while let Some(r) = rows.next()? {
            entry(&mut found, r)?.seen.push((r.get(5)?, r.get(4)?));
        }
        for mark in self.taste_marks(profile)? {
            let h = found
                .entry(mark.meta_id.clone())
                .or_insert_with(|| TitleHistory {
                    id: mark.meta_id,
                    kind: mark.meta_type,
                    name: mark.name,
                    ..TitleHistory::default()
                });
            h.poster = h.poster.take().or(mark.poster);
            h.opinion = Some((mark.opinion, mark.marked_at));
        }
        Ok(found.into_values().collect())
    }

    /// The titles gathered for `profile` to suggest from (JSON of `for_you::Pool`), and their
    /// age in seconds.
    pub fn taste_pool(&self, profile: i64) -> Result<Option<(String, i64)>> {
        Ok(self
            .conn
            .query_row(
                "SELECT value, fetched_at FROM taste_pool WHERE profile_id = ?1",
                [profile],
                |r| Ok((r.get::<_, String>(0)?, now() - r.get::<_, i64>(1)?)),
            )
            .optional()?)
    }

    pub fn put_taste_pool(&self, profile: i64, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO taste_pool (profile_id, value, fetched_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(profile_id) DO UPDATE SET
               value = excluded.value, fetched_at = excluded.fetched_at",
            params![profile, value, now()],
        )?;
        Ok(())
    }

    /// Remembers what is known about a title of somebody's history: title pages leave the
    /// cache after a month, the taste they explain doesn't.
    pub fn put_title_facts(&self, meta_id: &str, facts: &Facts) -> Result<()> {
        self.conn.execute(
            "INSERT INTO title_facts (meta_id, value, fetched_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(meta_id) DO UPDATE SET
               value = excluded.value, fetched_at = excluded.fetched_at",
            params![meta_id, serde_json::to_string(facts)?, now()],
        )?;
        Ok(())
    }

    /// The newest saved page of a title, whichever add-ons it came from (JSON of `Meta`), when
    /// it is newer than what is known about the title ([`Store::title_facts`]).
    pub fn unread_title_page(&self, kind: &str, meta_id: &str) -> Result<Option<String>> {
        // A range over the key's index: ids may hold LIKE's wildcards.
        let from = format!("meta|{kind}|{meta_id}|");
        let to = format!("meta|{kind}|{meta_id}}}");
        Ok(self
            .conn
            .query_row(
                "SELECT value FROM cache WHERE key >= ?1 AND key < ?2
                   AND fetched_at > COALESCE(
                     (SELECT fetched_at FROM title_facts WHERE meta_id = ?3), -1)
                 ORDER BY fetched_at DESC LIMIT 1",
                [from.as_str(), to.as_str(), meta_id],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// The lists of titles offered to pick from that this device keeps (JSON).
    pub fn cached_starters(&self) -> Result<Vec<String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT value FROM cache WHERE key >= 'starters|' AND key < 'starters}'")?;
        let rows = stmt.query_map([], |r| r.get(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Forgets the facts of titles no profile has anything to do with any more.
    pub fn prune_title_facts(&self) -> Result<usize> {
        Ok(self.conn.execute(
            "DELETE FROM title_facts WHERE meta_id NOT IN (
               SELECT meta_id FROM library UNION SELECT meta_id FROM list_items
               UNION SELECT meta_id FROM progress UNION SELECT meta_id FROM watched
               UNION SELECT meta_id FROM taste_marks)",
            [],
        )?)
    }

    /// What is known about titles of the profiles' histories, by title id.
    pub fn title_facts(&self) -> Result<HashMap<String, Facts>> {
        let mut stmt = self
            .conn
            .prepare("SELECT meta_id, value FROM title_facts")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        let mut out = HashMap::new();
        for row in rows {
            let (id, json) = row?;
            if let Ok(facts) = serde_json::from_str(&json) {
                out.insert(id, facts);
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::tests::{P, progress};
    use crate::store::{LibraryItem, ProfileData, SeenMark};

    fn mark(id: &str, opinion: Opinion, at: i64) -> TasteMark {
        TasteMark {
            meta_id: id.into(),
            meta_type: "movie".into(),
            name: format!("Title {id}"),
            poster: Some(format!("https://img/{id}.jpg")),
            opinion,
            marked_at: at,
        }
    }

    fn seen(item: &str, meta: &str, kind: &str, at: i64) -> SeenMark {
        SeenMark {
            item_id: item.into(),
            meta_id: meta.into(),
            meta_type: kind.into(),
            name: meta.into(),
            marked_at: at,
        }
    }

    #[test]
    fn a_mark_is_kept_changed_and_taken_back() {
        let s = Store::open_in_memory().unwrap();
        s.set_taste_mark(P, &mark("tt1", Opinion::NotInterested, 0))
            .unwrap();
        s.set_taste_mark(P, &mark("tt2", Opinion::Like, 5)).unwrap();
        let all = s.taste_marks(P).unwrap();
        assert_eq!(all[0].meta_id, "tt1", "0 means now: the last one said");
        assert!(all[0].marked_at > 5);
        s.set_taste_mark(P, &mark("tt1", Opinion::Like, 9)).unwrap();
        assert_eq!(s.taste_marks(P).unwrap()[0].opinion, Opinion::Like);
        s.clear_taste_mark(P, "tt1").unwrap();
        s.clear_taste_mark(P, "tt1").unwrap();
        assert_eq!(s.taste_marks(P).unwrap().len(), 1);
        assert!(s.set_taste_mark(P, &mark(" ", Opinion::Like, 1)).is_err());
        assert!(
            s.set_taste_mark(99, &mark("tt1", Opinion::Like, 1))
                .is_err(),
            "no such profile"
        );
    }

    #[test]
    fn the_oldest_marks_go_past_the_cap() {
        let s = Store::open_in_memory().unwrap();
        for i in 0..=MAX_TASTE_MARKS as i64 {
            s.set_taste_mark(P, &mark(&format!("tt{i}"), Opinion::NotInterested, i + 1))
                .unwrap();
        }
        let all = s.taste_marks(P).unwrap();
        assert_eq!(all.len(), MAX_TASTE_MARKS);
        assert!(!all.iter().any(|m| m.meta_id == "tt0"));
    }

    #[test]
    fn the_history_gathers_everything_done_with_each_title() {
        let s = Store::open_in_memory().unwrap();
        s.add_to_library(P, "tt1", "movie", "One", Some("p1"))
            .unwrap();
        let l = s.create_list(P, "Later").unwrap();
        s.add_to_list(
            P,
            &l.uid,
            &LibraryItem {
                meta_id: "tt3".into(),
                meta_type: "movie".into(),
                name: "Three".into(),
                poster: None,
                added_at: 7,
            },
        )
        .unwrap();
        let mut p = progress("tt2:1:3", "tt2", 30.0);
        p.updated_at = 500;
        s.save_progress(P, &p).unwrap();
        s.mark_seen(P, &seen("tt2:1:1", "tt2", "series", 400))
            .unwrap();
        s.mark_seen(P, &seen("tt2:1:2", "tt2", "series", 450))
            .unwrap();
        s.add_to_library(P, "news", "tv", "A channel", None)
            .unwrap();
        s.set_taste_mark(P, &mark("tt4", Opinion::Like, 9)).unwrap();
        s.set_taste_mark(P, &mark("tt1", Opinion::NotInterested, 9))
            .unwrap();
        let h = s.taste_history(P).unwrap();
        assert_eq!(
            h.iter().map(|h| h.id.as_str()).collect::<Vec<_>>(),
            ["tt1", "tt2", "tt3", "tt4"],
            "live channels say nothing about films and series"
        );
        assert!(h[0].saved_at.is_some());
        assert_eq!(h[0].poster.as_deref(), Some("p1"));
        assert_eq!(h[0].opinion, Some((Opinion::NotInterested, 9)));
        assert_eq!(h[1].seen.len(), 2);
        assert_eq!(h[1].reached[0].share, Some(0.3));
        assert_eq!(h[2].saved_at, Some(7));
        assert_eq!(h[3].name, "Title tt4");
        assert!(s.taste_history(99).unwrap().is_empty());
    }

    /// Nothing of a deleted profile's taste stays, and signing out leaves none at all.
    #[test]
    fn taste_goes_with_its_profile_and_with_the_account() {
        let s = Store::open_in_memory().unwrap();
        let ana = s.create_profile("Ana", "#fff", None).unwrap().id;
        for p in [P, ana] {
            s.set_taste_mark(p, &mark("tt1", Opinion::Like, 1)).unwrap();
            s.put_taste_pool(p, "{}").unwrap();
        }
        s.put_title_facts("tt1", &Facts::default()).unwrap();
        s.delete_profile(ana).unwrap();
        assert!(s.taste_marks(ana).unwrap().is_empty());
        assert!(s.taste_pool(ana).unwrap().is_none());
        assert_eq!(s.taste_marks(P).unwrap().len(), 1);
        s.forget_account("Main", &[]).unwrap();
        assert!(s.taste_marks(P).unwrap().is_empty());
        assert!(s.taste_pool(P).unwrap().is_none());
        assert!(s.title_facts().unwrap().is_empty());
    }

    /// Marks are the profile's own choices: a backup carries them, and restoring keeps the
    /// newer opinion of each title. What was gathered doesn't travel.
    #[test]
    fn backups_carry_the_marks() {
        let s = Store::open_in_memory().unwrap();
        s.set_taste_mark(P, &mark("tt1", Opinion::NotInterested, 50))
            .unwrap();
        s.set_taste_mark(P, &mark("tt2", Opinion::Like, 50))
            .unwrap();
        s.put_taste_pool(P, "{\"secret\":1}").unwrap();
        let backup = s.export().unwrap();
        let json = serde_json::to_string(&backup).unwrap();
        assert!(json.contains("notInterested") && !json.contains("secret"));

        let other = Store::open_in_memory().unwrap();
        other
            .set_taste_mark(P, &mark("tt1", Opinion::Like, 80))
            .unwrap();
        let data: ProfileData =
            serde_json::from_value(serde_json::to_value(&backup).unwrap()["profiles"][0].clone())
                .unwrap();
        other.merge_profile_data(P, &data).unwrap();
        let all = other.taste_marks(P).unwrap();
        assert_eq!((all[0].opinion, all[0].marked_at), (Opinion::Like, 80));
        assert_eq!((all[1].meta_id.as_str(), all[1].marked_at), ("tt2", 50));
        // A profile that said nothing writes no field: the file is what it always was.
        let quiet = serde_json::to_value(ProfileData::default()).unwrap();
        assert!(quiet.get("taste").is_none());
    }

    /// Facts outlive the title page they were read from, and go with the last profile that had
    /// the title. "Clear saved catalogs" drops what was gathered, never what was said.
    #[test]
    fn facts_follow_the_history() {
        let s = Store::open_in_memory().unwrap();
        s.add_to_library(P, "tt1", "movie", "One", None).unwrap();
        s.set_taste_mark(P, &mark("tt3", Opinion::Like, 1)).unwrap();
        for id in ["tt1", "tt2", "tt3"] {
            let facts = Facts {
                year: Some(2017),
                ..Facts::default()
            };
            s.put_title_facts(id, &facts).unwrap();
        }
        assert_eq!(s.prune_title_facts().unwrap(), 1);
        let facts = s.title_facts().unwrap();
        assert_eq!(facts.len(), 2);
        assert_eq!(facts["tt1"].year, Some(2017));
        s.put_taste_pool(P, "{}").unwrap();
        s.cache_clear().unwrap();
        assert!(s.title_facts().unwrap().is_empty());
        assert!(s.taste_pool(P).unwrap().is_none());
        assert_eq!(s.taste_marks(P).unwrap().len(), 1);
    }

    #[test]
    fn a_saved_title_page_is_found_whatever_the_add_ons() {
        let s = Store::open_in_memory().unwrap();
        s.cache_put("meta|movie|tt1|https://a", "old").unwrap();
        s.conn
            .execute("UPDATE cache SET fetched_at = 5", [])
            .unwrap();
        s.cache_put("meta|movie|tt1|https://b,https://a", "new")
            .unwrap();
        s.cache_put("meta|movie|tt11|https://a", "another").unwrap();
        assert_eq!(
            s.unread_title_page("movie", "tt1").unwrap().as_deref(),
            Some("new")
        );
        assert!(s.unread_title_page("series", "tt1").unwrap().is_none());
        // Read into what is known: only a newer one is worth reading.
        s.put_title_facts("tt1", &Facts::default()).unwrap();
        assert!(s.unread_title_page("movie", "tt1").unwrap().is_none());
        s.conn
            .execute("UPDATE title_facts SET fetched_at = 6", [])
            .unwrap();
        assert!(s.unread_title_page("movie", "tt1").unwrap().is_some());
    }
}
