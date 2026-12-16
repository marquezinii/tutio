//! Each profile's library ("my list").

use rusqlite::params;

use super::{LibraryItem, Store, now};
use crate::error::Result;
impl Store {
    // ---- library ------------------------------------------------------------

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
