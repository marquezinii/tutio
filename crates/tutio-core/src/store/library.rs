//! Each profile's library ("my list").

use rusqlite::params;

use super::{LibraryItem, Store, now};
use crate::error::Result;

/// The titles one import of a list takes; the interface leaves the rest for a next one.
pub const MAX_IMPORTED: usize = 10_000;

impl Store {
    pub fn library(&self, profile: i64) -> Result<Vec<LibraryItem>> {
        let mut stmt = self.conn.prepare(
            "SELECT meta_id, meta_type, name, poster, added_at FROM library
             WHERE profile_id = ?1 ORDER BY added_at DESC",
        )?;
        let rows = stmt.query_map([profile], |r| {
            Ok(LibraryItem {
                meta_id: r.get(0)?,
                meta_type: r.get(1)?,
                name: r.get(2)?,
                poster: r.get(3)?,
                added_at: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Merge a portable list of titles. Only IMDb IDs, kinds and names cross this boundary.
    /// Never accept an image URL or timestamp from the file, or overwrite a saved title.
    pub fn import_watchlist(
        &self,
        profile: i64,
        uid: &str,
        items: &[LibraryItem],
    ) -> Result<usize> {
        use crate::error::Error;
        self.check_viewer(profile, uid)?;
        self.check_manage_device(profile)?;
        if items.len() > MAX_IMPORTED {
            return Err(Error::Invalid("backup_invalid".into()));
        }
        self.atomically(|| {
            let mut known: std::collections::HashSet<_> = self
                .library(profile)?
                .into_iter()
                .map(|i| i.meta_id)
                .collect();
            let mut count = 0;
            for item in items {
                let valid = item.meta_id.strip_prefix("tt").is_some_and(|n| {
                    (7..=12).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit())
                });
                let name = item.name.trim();
                if !valid
                    || !matches!(item.meta_type.as_str(), "movie" | "series")
                    || name.is_empty()
                    || name.chars().count() > 512
                    || name.chars().any(char::is_control)
                {
                    return Err(Error::Invalid("backup_invalid".into()));
                }
                if known.insert(item.meta_id.clone()) {
                    self.add_to_library(profile, &item.meta_id, &item.meta_type, name, None)?;
                    count += 1;
                }
            }
            Ok(count)
        })
    }

    /// Keep a title for later. Adding one that is already there refreshes its name (and its
    /// poster, when one is given); the date it was first added and its type stay.
    pub fn add_to_library(
        &self,
        profile: i64,
        meta_id: &str,
        meta_type: &str,
        name: &str,
        poster: Option<&str>,
    ) -> Result<()> {
        self.put_library(
            profile,
            &LibraryItem {
                meta_id: meta_id.into(),
                meta_type: meta_type.into(),
                name: name.into(),
                poster: poster.map(Into::into),
                added_at: now(),
            },
        )
    }

    /// [`Self::add_to_library`] for an entry that may bring its own date (a backup, an import):
    /// an `added_at` of 0 means now.
    pub(super) fn put_library(&self, profile: i64, item: &LibraryItem) -> Result<()> {
        let added = if item.added_at > 0 {
            item.added_at
        } else {
            now()
        };
        self.conn.execute(
            "INSERT INTO library (profile_id, meta_id, meta_type, name, poster, added_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, MAX(?7, COALESCE((SELECT deleted_at + 1 FROM tombstones
               WHERE profile_id = ?1 AND kind = 'library' AND item_key = ?2), 0)))
             ON CONFLICT(profile_id, meta_id) DO UPDATE SET
               name = excluded.name, poster = COALESCE(excluded.poster, poster),
               updated_at = MAX(excluded.updated_at, updated_at + 1), dirty = 1",
            params![
                profile,
                item.meta_id,
                item.meta_type,
                item.name,
                item.poster,
                added,
                now()
            ],
        )?;
        self.clear_tombstone(profile, "library", &item.meta_id)
    }

    pub fn remove_from_library(&self, profile: i64, meta_id: &str) -> Result<()> {
        self.tombstone(profile, "library", meta_id)?;
        self.conn.execute(
            "DELETE FROM library WHERE profile_id = ?1 AND meta_id = ?2",
            params![profile, meta_id],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::tests::P;

    #[test]
    fn portable_list_is_atomic_additive_and_bound_to_its_viewer() {
        let s = Store::open_in_memory().unwrap();
        let p = s.create_profile("Ana", "#111111", None).unwrap();
        let item = LibraryItem {
            meta_id: "tt1234567".into(),
            meta_type: "movie".into(),
            name: "Film".into(),
            poster: Some("ignored".into()),
            added_at: 42,
        };
        let import = |items: &[LibraryItem]| s.import_watchlist(p.id, &p.uid, items);
        let bad = LibraryItem {
            meta_id: "bad".into(),
            ..item.clone()
        };
        assert!(import(&[item.clone(), bad]).is_err());
        assert!(import(&vec![item.clone(); MAX_IMPORTED + 1]).is_err());
        assert!(s.library(p.id).unwrap().is_empty());
        assert_eq!(import(&[item.clone(), item.clone()]).unwrap(), 1);
        assert_eq!(
            import(&[LibraryItem {
                name: "Other".into(),
                ..item.clone()
            }])
            .unwrap(),
            0
        );
        let saved = &s.library(p.id).unwrap()[0];
        assert_eq!(saved.name, "Film");
        assert!(saved.poster.is_none());
        assert_ne!(saved.added_at, 42);
        assert!(s.import_watchlist(P, &p.uid, &[]).is_err());
        s.set_account_kids(p.id, true).unwrap();
        assert_eq!(import(&[item]).unwrap_err().to_string(), "kids_profile");
    }

    fn dated(s: &Store, meta_id: &str, added_at: i64) {
        s.put_library(
            P,
            &LibraryItem {
                meta_id: meta_id.into(),
                meta_type: "movie".into(),
                name: meta_id.into(),
                poster: None,
                added_at,
            },
        )
        .unwrap();
    }

    fn updated_at(s: &Store, profile: i64, meta_id: &str) -> i64 {
        s.conn
            .query_row(
                "SELECT updated_at FROM library WHERE profile_id = ?1 AND meta_id = ?2",
                params![profile, meta_id],
                |r| r.get(0),
            )
            .unwrap()
    }

    fn stones(s: &Store, profile: i64, meta_id: &str) -> i64 {
        s.conn
            .query_row(
                "SELECT COUNT(*) FROM tombstones
                 WHERE profile_id = ?1 AND kind = 'library' AND item_key = ?2",
                params![profile, meta_id],
                |r| r.get(0),
            )
            .unwrap()
    }

    /// "My list" shows the newest addition first, whatever order the rows were written in.
    #[test]
    fn the_list_is_newest_first() {
        let s = Store::open_in_memory().unwrap();
        dated(&s, "tt2", 2_000);
        dated(&s, "tt3", 3_000);
        dated(&s, "tt1", 1_000);
        let ids: Vec<_> = s
            .library(P)
            .unwrap()
            .into_iter()
            .map(|i| i.meta_id)
            .collect();
        assert_eq!(ids, ["tt3", "tt2", "tt1"]);
    }

    /// A backup or an import keeps the date the title was added on; a fresh add is dated now.
    #[test]
    fn an_imported_item_keeps_its_date_and_a_new_one_is_dated_now() {
        let s = Store::open_in_memory().unwrap();
        dated(&s, "tt1", 1_234);
        dated(&s, "tt2", 0);
        s.add_to_library(P, "tt3", "series", "Three", Some("p.jpg"))
            .unwrap();
        let list = s.library(P).unwrap();
        let at = |id: &str| list.iter().find(|i| i.meta_id == id).unwrap().added_at;
        assert_eq!(at("tt1"), 1_234);
        assert!(at("tt2") >= now() - 5, "0 means now");
        assert!(at("tt3") >= now() - 5);
        let three = list.iter().find(|i| i.meta_id == "tt3").unwrap();
        assert_eq!(
            (
                three.meta_type.as_str(),
                three.name.as_str(),
                three.poster.as_deref()
            ),
            ("series", "Three", Some("p.jpg"))
        );
    }

    /// Adding a title that is already there refreshes its name, keeps the poster it had when
    /// the new one is missing, and keeps the date it was first added and its type.
    #[test]
    fn adding_again_updates_the_name_and_keeps_poster_date_and_type() {
        let s = Store::open_in_memory().unwrap();
        dated(&s, "tt1", 1_000);
        s.add_to_library(P, "tt1", "movie", "Old", Some("old.jpg"))
            .unwrap();
        let first = updated_at(&s, P, "tt1");
        s.add_to_library(P, "tt1", "series", "New", None).unwrap();
        let item = &s.library(P).unwrap()[0];
        assert_eq!(item.name, "New");
        assert_eq!(item.poster.as_deref(), Some("old.jpg"));
        assert_eq!(item.added_at, 1_000);
        assert_eq!(item.meta_type, "movie", "the first type stays");
        assert!(
            updated_at(&s, P, "tt1") > first,
            "each change gets a newer date"
        );
        s.add_to_library(P, "tt1", "movie", "New", Some("new.jpg"))
            .unwrap();
        assert_eq!(s.library(P).unwrap()[0].poster.as_deref(), Some("new.jpg"));
    }

    /// Removing leaves a tombstone so the deletion can travel; adding back takes it away and
    /// dates the row after it.
    #[test]
    fn removing_leaves_a_tombstone_and_adding_back_clears_it() {
        let s = Store::open_in_memory().unwrap();
        s.add_to_library(P, "tt1", "movie", "One", None).unwrap();
        s.remove_from_library(P, "tt1").unwrap();
        assert!(s.library(P).unwrap().is_empty());
        assert_eq!(stones(&s, P, "tt1"), 1);
        let deleted_at: i64 = s
            .conn
            .query_row(
                "SELECT deleted_at FROM tombstones WHERE kind = 'library' AND item_key = 'tt1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        s.add_to_library(P, "tt1", "movie", "One", None).unwrap();
        assert_eq!(stones(&s, P, "tt1"), 0);
        assert!(updated_at(&s, P, "tt1") > deleted_at);
    }

    /// Current behaviour: removing a title that isn't in the list still records a deletion
    /// (harmless: it only tells other devices to drop something they may not have).
    #[test]
    fn removing_an_absent_title_still_records_a_deletion() {
        let s = Store::open_in_memory().unwrap();
        s.remove_from_library(P, "tt404").unwrap();
        assert_eq!(stones(&s, P, "tt404"), 1);
    }

    /// Each profile has its own list: the same title, added and removed in one, is untouched
    /// in the other.
    #[test]
    fn lists_are_per_profile() {
        let s = Store::open_in_memory().unwrap();
        let kid = s.create_profile("Kid", "#000000", None).unwrap();
        s.add_to_library(P, "tt1", "movie", "Mine", None).unwrap();
        s.add_to_library(kid.id, "tt1", "movie", "Theirs", None)
            .unwrap();
        s.remove_from_library(kid.id, "tt1").unwrap();
        assert_eq!(s.library(P).unwrap()[0].name, "Mine");
        assert!(s.library(kid.id).unwrap().is_empty());
        assert_eq!(stones(&s, P, "tt1"), 0);
        assert_eq!(stones(&s, kid.id, "tt1"), 1);
    }
}
