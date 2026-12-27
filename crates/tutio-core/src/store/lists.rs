//! Each profile's own lists ("Saturday films", "For the kids"), besides the library (R-LIB-8).
//! A list has a random uid, a name and a place; its titles are kept like the library's. Both
//! sync per profile, and their deletions leave tombstones: kind `list` (key: the list's uid)
//! and `list_item` (key: `<list uid>|<title id>`; a uid never holds `|`).

use rusqlite::{OptionalExtension, params};

use super::{CustomList, LibraryItem, Store, now};
use crate::error::{Error, Result};

/// Lists one profile keeps. With eight profiles, the server's cap of 200 live lists (the
/// `lists` table in supabase/migrations; model.test.mjs keeps them equal).
pub const MAX_LISTS: usize = 25;
/// Titles one profile keeps in all its lists together. With eight profiles, the server's cap
/// of 20000 live list items.
pub const MAX_LIST_ITEMS: usize = 2500;
/// Characters in a list's name (the server allows 60).
pub const MAX_LIST_NAME: usize = 40;

/// A list's name as kept: trimmed and cut to [`MAX_LIST_NAME`] characters. Empty is refused
/// (`list_name_empty`).
pub fn list_name(raw: &str) -> Result<String> {
    let name: String = raw.trim().chars().take(MAX_LIST_NAME).collect();
    let name = name.trim_end().to_owned();
    if name.is_empty() {
        return Err(Error::Invalid("list_name_empty".into()));
    }
    Ok(name)
}

/// Whether `uid` can name a list everywhere: 1 to 64 of `A-Z a-z 0-9 _ -` (so it never holds
/// the `|` of a list item's tombstone key).
pub(crate) fn is_list_uid(uid: &str) -> bool {
    (1..=64).contains(&uid.len())
        && uid
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// The tombstone key of title `meta_id` in list `list_uid`.
pub(crate) fn item_key(list_uid: &str, meta_id: &str) -> String {
    format!("{list_uid}|{meta_id}")
}

impl Store {
    /// The profile's lists, in their order, each with how many titles it holds.
    pub fn lists(&self, profile: i64) -> Result<Vec<CustomList>> {
        let mut stmt = self.conn.prepare(
            "SELECT l.uid, l.name, l.position,
                    (SELECT COUNT(*) FROM list_items i
                      WHERE i.profile_id = l.profile_id AND i.list_uid = l.uid)
             FROM lists l WHERE l.profile_id = ?1 ORDER BY l.position, l.uid",
        )?;
        let rows = stmt.query_map([profile], |r| {
            Ok(CustomList {
                uid: r.get(0)?,
                name: r.get(1)?,
                position: r.get(2)?,
                items: r.get(3)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    fn has_list(&self, profile: i64, uid: &str) -> Result<bool> {
        Ok(self
            .conn
            .query_row(
                "SELECT 1 FROM lists WHERE profile_id = ?1 AND uid = ?2",
                params![profile, uid],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
    }

    fn missing_list(&self, profile: i64, uid: &str) -> Result<()> {
        if self.has_list(profile, uid)? {
            Ok(())
        } else {
            Err(Error::Invalid("list_not_found".into()))
        }
    }

    /// A new, empty list at the end. At most [`MAX_LISTS`] per profile (`list_limit`).
    pub fn create_list(&self, profile: i64, name: &str) -> Result<CustomList> {
        let name = list_name(name)?;
        if self.lists(profile)?.len() >= MAX_LISTS {
            return Err(Error::Invalid("list_limit".into()));
        }
        let uid: String = self.conn.query_row(
            "INSERT INTO lists (profile_id, uid, name, position, updated_at)
             VALUES (?1, lower(hex(randomblob(16))), ?2,
                     (SELECT COALESCE(MAX(position) + 1, 0) FROM lists WHERE profile_id = ?1), ?3)
             RETURNING uid",
            params![profile, name, now()],
            |r| r.get(0),
        )?;
        self.lists(profile)?
            .into_iter()
            .find(|l| l.uid == uid)
            .ok_or_else(|| Error::Invalid("list_not_found".into()))
    }

    pub fn rename_list(&self, profile: i64, uid: &str, name: &str) -> Result<()> {
        let name = list_name(name)?;
        self.missing_list(profile, uid)?;
        self.conn.execute(
            "UPDATE lists SET name = ?3, updated_at = MAX(?4, updated_at + 1), dirty = 1
             WHERE profile_id = ?1 AND uid = ?2 AND name IS NOT ?3",
            params![profile, uid, name, now()],
        )?;
        Ok(())
    }

    /// Delete a list and its titles (each leaves a deletion for the other devices).
    pub fn delete_list(&self, profile: i64, uid: &str) -> Result<()> {
        self.atomically(|| {
            let ids: Vec<String> = {
                let mut stmt = self.conn.prepare(
                    "SELECT meta_id FROM list_items WHERE profile_id = ?1 AND list_uid = ?2",
                )?;
                stmt.query_map(params![profile, uid], |r| r.get(0))?
                    .collect::<rusqlite::Result<_>>()?
            };
            for id in ids {
                self.tombstone(profile, "list_item", &item_key(uid, &id))?;
            }
            if self.has_list(profile, uid)? {
                self.tombstone(profile, "list", uid)?;
            }
            self.conn.execute(
                "DELETE FROM list_items WHERE profile_id = ?1 AND list_uid = ?2",
                params![profile, uid],
            )?;
            self.conn.execute(
                "DELETE FROM lists WHERE profile_id = ?1 AND uid = ?2",
                params![profile, uid],
            )?;
            Ok(())
        })
    }

    /// The titles of one list, the last added first.
    pub fn list_items(&self, profile: i64, uid: &str) -> Result<Vec<LibraryItem>> {
        let mut stmt = self.conn.prepare(
            "SELECT meta_id, meta_type, name, poster, added_at FROM list_items
             WHERE profile_id = ?1 AND list_uid = ?2 ORDER BY added_at DESC, meta_id",
        )?;
        let rows = stmt.query_map(params![profile, uid], |r| {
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

    /// The uids of the profile's lists that hold title `meta_id`.
    pub fn lists_with(&self, profile: i64, meta_id: &str) -> Result<Vec<String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT list_uid FROM list_items WHERE profile_id = ?1 AND meta_id = ?2")?;
        let rows = stmt.query_map(params![profile, meta_id], |r| r.get(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Put a title in a list. One already there keeps its date and type (its name and poster
    /// are refreshed). At most [`MAX_LIST_ITEMS`] titles across the profile's lists
    /// (`list_full`).
    pub fn add_to_list(&self, profile: i64, uid: &str, item: &LibraryItem) -> Result<()> {
        self.missing_list(profile, uid)?;
        let there: bool = self
            .conn
            .query_row(
                "SELECT 1 FROM list_items WHERE profile_id = ?1 AND list_uid = ?2 AND meta_id = ?3",
                params![profile, uid, item.meta_id],
                |_| Ok(()),
            )
            .optional()?
            .is_some();
        if !there {
            let held: i64 = self.conn.query_row(
                "SELECT COUNT(*) FROM list_items WHERE profile_id = ?1",
                [profile],
                |r| r.get(0),
            )?;
            if held as usize >= MAX_LIST_ITEMS {
                return Err(Error::Invalid("list_full".into()));
            }
        }
        let key = item_key(uid, &item.meta_id);
        let added = if item.added_at > 0 {
            item.added_at
        } else {
            now()
        };
        self.conn.execute(
            "INSERT INTO list_items (profile_id, list_uid, meta_id, meta_type, name, poster,
                                     added_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, MAX(?8, COALESCE((SELECT deleted_at + 1
               FROM tombstones WHERE profile_id = ?1 AND kind = 'list_item' AND item_key = ?9), 0)))
             ON CONFLICT(profile_id, list_uid, meta_id) DO UPDATE SET
               name = excluded.name, poster = COALESCE(excluded.poster, poster),
               updated_at = MAX(excluded.updated_at, updated_at + 1), dirty = 1",
            params![
                profile,
                uid,
                item.meta_id,
                item.meta_type,
                item.name,
                item.poster,
                added,
                now(),
                key
            ],
        )?;
        self.clear_tombstone(profile, "list_item", &key)
    }

    pub fn remove_from_list(&self, profile: i64, uid: &str, meta_id: &str) -> Result<()> {
        let key = item_key(uid, meta_id);
        let there = self.conn.query_row(
            "SELECT COUNT(*) FROM list_items WHERE profile_id = ?1 AND list_uid = ?2 AND meta_id = ?3",
            params![profile, uid, meta_id],
            |r| r.get::<_, i64>(0),
        )? > 0;
        if !there {
            return Ok(());
        }
        self.tombstone(profile, "list_item", &key)?;
        self.conn.execute(
            "DELETE FROM list_items WHERE profile_id = ?1 AND list_uid = ?2 AND meta_id = ?3",
            params![profile, uid, meta_id],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::tests::P;

    fn title(id: &str) -> LibraryItem {
        LibraryItem {
            meta_id: id.into(),
            meta_type: "movie".into(),
            name: id.into(),
            poster: None,
            added_at: 0,
        }
    }

    fn stones(s: &Store, kind: &str) -> Vec<String> {
        let mut stmt = s
            .conn
            .prepare("SELECT item_key FROM tombstones WHERE kind = ?1 ORDER BY item_key")
            .unwrap();
        stmt.query_map([kind], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }

    #[test]
    fn names_are_trimmed_cut_and_never_empty() {
        assert_eq!(list_name("  Sábado  ").unwrap(), "Sábado");
        assert_eq!(list_name(&"é".repeat(50)).unwrap().chars().count(), 40);
        assert!(list_name("   ").is_err());
        assert!(is_list_uid("0a1b-c_D"));
        assert!(!is_list_uid("a|b") && !is_list_uid("") && !is_list_uid(&"a".repeat(65)));
    }

    #[test]
    fn a_list_keeps_titles_and_leaves_deletions_behind() {
        let s = Store::open_in_memory().unwrap();
        let weekend = s.create_list(P, "Weekend").unwrap();
        let kids = s.create_list(P, "Kids").unwrap();
        assert!(is_list_uid(&weekend.uid));
        assert_eq!((weekend.position, kids.position), (0, 1));
        s.add_to_list(P, &weekend.uid, &title("tt1")).unwrap();
        s.add_to_list(P, &weekend.uid, &title("tt2")).unwrap();
        s.add_to_list(P, &kids.uid, &title("tt1")).unwrap();
        // Adding again changes nothing but the name.
        s.add_to_list(P, &weekend.uid, &title("tt1")).unwrap();
        assert_eq!(s.list_items(P, &weekend.uid).unwrap().len(), 2);
        let mut with = s.lists_with(P, "tt1").unwrap();
        with.sort();
        let mut both = vec![weekend.uid.clone(), kids.uid.clone()];
        both.sort();
        assert_eq!(with, both);
        assert_eq!(s.lists(P).unwrap()[0].items, 2);

        s.remove_from_list(P, &weekend.uid, "tt2").unwrap();
        assert_eq!(stones(&s, "list_item"), [item_key(&weekend.uid, "tt2")]);
        // Back again: the deletion goes, the title is dated after it.
        s.add_to_list(P, &weekend.uid, &title("tt2")).unwrap();
        assert!(stones(&s, "list_item").is_empty());

        s.rename_list(P, &kids.uid, " Kids' films ").unwrap();
        assert_eq!(s.lists(P).unwrap()[1].name, "Kids' films");
        s.delete_list(P, &weekend.uid).unwrap();
        assert_eq!(stones(&s, "list"), [weekend.uid.as_str()]);
        assert_eq!(stones(&s, "list_item").len(), 2);
        assert_eq!(s.lists(P).unwrap().len(), 1);
        assert!(s.list_items(P, &weekend.uid).unwrap().is_empty());
        assert!(s.add_to_list(P, &weekend.uid, &title("tt9")).is_err());
        assert!(s.rename_list(P, &weekend.uid, "Gone").is_err());
    }

    #[test]
    fn lists_and_their_titles_have_limits() {
        let s = Store::open_in_memory().unwrap();
        for i in 0..MAX_LISTS {
            s.create_list(P, &format!("L{i}")).unwrap();
        }
        assert_eq!(
            s.create_list(P, "One more").unwrap_err().to_string(),
            Error::Invalid("list_limit".into()).to_string()
        );
        let uid = s.lists(P).unwrap()[0].uid.clone();
        s.conn
            .execute(
                &format!(
                    "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < {MAX_LIST_ITEMS})
                     INSERT INTO list_items (profile_id, list_uid, meta_id, meta_type, name, added_at, updated_at)
                     SELECT {P}, '{uid}', 'tt' || i, 'movie', 'x', 1, 1 FROM n"
                ),
                [],
            )
            .unwrap();
        assert!(s.add_to_list(P, &uid, &title("tt-new")).is_err());
        // One already there can still be refreshed.
        s.add_to_list(P, &uid, &title("tt1")).unwrap();
    }

    /// A list as big as they get, deleted while another is as big, and the next sync's look at
    /// what is left to send: both held the store for seconds when each title was looked up by
    /// its two keys joined (the app's commands wait on the same lock).
    #[test]
    fn deleting_a_big_list_is_quick() {
        let s = Store::open_in_memory().unwrap();
        let [gone, stays] = ["Gone", "Stays"].map(|n| s.create_list(P, n).unwrap().uid);
        for uid in [&gone, &stays] {
            s.conn
                .execute(
                    "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 2500)
                     INSERT INTO list_items (profile_id, list_uid, meta_id, meta_type, name, added_at, updated_at)
                     SELECT ?1, ?2, 'tt|' || i, 'movie', 'x', 1, 5000000000 FROM n",
                    params![P, uid],
                )
                .unwrap();
        }
        let started = std::time::Instant::now();
        s.delete_list(P, &gone).unwrap();
        let sent = s.outbox().unwrap().list_items;
        let took = started.elapsed();
        assert_eq!(sent.iter().filter(|r| r.deleted).count(), 2500);
        // Dated after the row, though its date is ahead of this clock.
        assert!(
            sent.iter()
                .all(|r| r.updated_at == 5_000_000_000 + i64::from(r.deleted))
        );
        assert!(took < std::time::Duration::from_millis(1500), "{took:?}");

        // One that is there again (pulled from another device): its deletion goes.
        s.conn
            .execute(
                "INSERT INTO list_items (profile_id, list_uid, meta_id, meta_type, name, added_at, updated_at)
                 VALUES (?1, ?2, 'tt|7', 'movie', 'x', 1, 5000000002)",
                params![P, gone],
            )
            .unwrap();
        s.outbox().unwrap();
        let left = stones(&s, "list_item");
        assert_eq!(left.len(), 2499);
        assert!(!left.contains(&item_key(&gone, "tt|7")));
    }

    #[test]
    fn a_deleted_profile_takes_its_lists() {
        let s = Store::open_in_memory().unwrap();
        let kid = s.create_profile("Kid", "#fff", None).unwrap().id;
        let list = s.create_list(kid, "Mine").unwrap();
        s.add_to_list(kid, &list.uid, &title("tt1")).unwrap();
        s.delete_profile(kid).unwrap();
        for table in ["lists", "list_items"] {
            let n: i64 = s
                .conn
                .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
                .unwrap();
            assert_eq!(n, 0, "{table}");
        }
    }
}
