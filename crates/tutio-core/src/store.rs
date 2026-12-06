//! Local-first persistence (SQLite). Everything the app needs works offline.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::addon::Addon;
use crate::error::Result;

const MIGRATIONS: &[&str] = &[r#"
    CREATE TABLE addons (
        transport_url TEXT PRIMARY KEY,
        position      INTEGER NOT NULL,
        manifest      TEXT NOT NULL
    );
    CREATE TABLE library (
        meta_id    TEXT PRIMARY KEY,
        meta_type  TEXT NOT NULL,
        name       TEXT NOT NULL,
        poster     TEXT,
        added_at   INTEGER NOT NULL
    );
    CREATE TABLE progress (
        video_id      TEXT PRIMARY KEY,
        meta_id       TEXT NOT NULL,
        meta_type     TEXT NOT NULL,
        name          TEXT NOT NULL,
        poster        TEXT,
        position_secs REAL NOT NULL,
        duration_secs REAL NOT NULL,
        updated_at    INTEGER NOT NULL
    );
    CREATE INDEX progress_updated ON progress(updated_at DESC);
    CREATE TABLE settings (
        key   TEXT PRIMARY KEY,
        value TEXT NOT NULL
    );
"#];

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or_default()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LibraryItem {
    pub meta_id: String,
    pub meta_type: String,
    pub name: String,
    pub poster: Option<String>,
    pub added_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub video_id: String,
    pub meta_id: String,
    pub meta_type: String,
    pub name: String,
    pub poster: Option<String>,
    pub position_secs: f64,
    pub duration_secs: f64,
    pub updated_at: i64,
}

impl Progress {
    /// Considered finished once 92% has been watched (credits usually start there).
    pub fn is_finished(&self) -> bool {
        self.duration_secs > 0.0 && self.position_secs / self.duration_secs >= 0.92
    }
}

pub struct Store {
    conn: Connection,
}

impl Store {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        Self::init(conn)
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(mut conn: Connection) -> Result<Self> {
        let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        let tx = conn.transaction()?;
        for (i, sql) in MIGRATIONS.iter().enumerate().skip(version.max(0) as usize) {
            tx.execute_batch(sql)?;
            tx.pragma_update(None, "user_version", (i + 1) as i64)?;
        }
        tx.commit()?;
        Ok(Self { conn })
    }

    // ---- addons -------------------------------------------------------------

    pub fn addons(&self) -> Result<Vec<Addon>> {
        let mut stmt = self
            .conn
            .prepare("SELECT transport_url, manifest FROM addons ORDER BY position")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        let mut out = Vec::new();
        for row in rows {
            let (transport_url, manifest) = row?;
            match serde_json::from_str(&manifest) {
                Ok(manifest) => out.push(Addon {
                    transport_url,
                    manifest,
                }),
                Err(e) => tracing::warn!(%transport_url, error = %e, "skipping corrupt addon row"),
            }
        }
        Ok(out)
    }

    /// Insert or refresh an addon. New addons go to the end of the list.
    pub fn upsert_addon(&self, addon: &Addon) -> Result<()> {
        let manifest = serde_json::to_string(&addon.manifest)?;
        self.conn.execute(
            "INSERT INTO addons (transport_url, position, manifest)
             VALUES (?1, (SELECT COALESCE(MAX(position) + 1, 0) FROM addons), ?2)
             ON CONFLICT(transport_url) DO UPDATE SET manifest = excluded.manifest",
            params![addon.transport_url, manifest],
        )?;
        Ok(())
    }

    pub fn remove_addon(&self, transport_url: &str) -> Result<()> {
        self.conn.execute(
            "DELETE FROM addons WHERE transport_url = ?1",
            [transport_url],
        )?;
        Ok(())
    }

    // ---- library ------------------------------------------------------------

    pub fn library(&self) -> Result<Vec<LibraryItem>> {
        let mut stmt = self.conn.prepare(
            "SELECT meta_id, meta_type, name, poster, added_at FROM library ORDER BY added_at DESC",
        )?;
        let rows = stmt.query_map([], |r| {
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
        meta_id: &str,
        meta_type: &str,
        name: &str,
        poster: Option<&str>,
    ) -> Result<()> {
        self.conn.execute(
            "INSERT INTO library (meta_id, meta_type, name, poster, added_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(meta_id) DO UPDATE SET name = excluded.name, poster = excluded.poster",
            params![meta_id, meta_type, name, poster, now()],
        )?;
        Ok(())
    }

    pub fn remove_from_library(&self, meta_id: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM library WHERE meta_id = ?1", [meta_id])?;
        Ok(())
    }

    // ---- progress -----------------------------------------------------------

    pub fn save_progress(&self, p: &Progress) -> Result<()> {
        self.conn.execute(
            "INSERT INTO progress
               (video_id, meta_id, meta_type, name, poster, position_secs, duration_secs, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(video_id) DO UPDATE SET
               position_secs = excluded.position_secs,
               duration_secs = excluded.duration_secs,
               updated_at    = excluded.updated_at",
            params![
                p.video_id,
                p.meta_id,
                p.meta_type,
                p.name,
                p.poster,
                p.position_secs,
                p.duration_secs,
                now()
            ],
        )?;
        Ok(())
    }

    pub fn progress(&self, video_id: &str) -> Result<Option<Progress>> {
        Ok(self
            .conn
            .query_row(
                "SELECT video_id, meta_id, meta_type, name, poster, position_secs, duration_secs,
                        updated_at
                 FROM progress WHERE video_id = ?1",
                [video_id],
                row_to_progress,
            )
            .optional()?)
    }

    /// Unfinished items, most recent first, one entry per title.
    pub fn continue_watching(&self, limit: usize) -> Result<Vec<Progress>> {
        let mut stmt = self.conn.prepare(
            "SELECT video_id, meta_id, meta_type, name, poster, position_secs, duration_secs,
                    MAX(updated_at) AS updated_at
             FROM progress
             WHERE duration_secs > 0 AND position_secs / duration_secs < 0.92
             GROUP BY meta_id
             ORDER BY updated_at DESC
             LIMIT ?1",
        )?;
        let rows = stmt.query_map([limit as i64], row_to_progress)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    // ---- settings -----------------------------------------------------------

    pub fn setting(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| {
                r.get(0)
            })
            .optional()?)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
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
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn addon(url: &str, id: &str) -> Addon {
        Addon {
            transport_url: url.into(),
            manifest: serde_json::from_value(serde_json::json!({"id": id, "name": id})).unwrap(),
        }
    }

    fn progress(video: &str, meta: &str, pos: f64) -> Progress {
        Progress {
            video_id: video.into(),
            meta_id: meta.into(),
            meta_type: "series".into(),
            name: meta.into(),
            poster: None,
            position_secs: pos,
            duration_secs: 100.0,
            updated_at: 0,
        }
    }

    #[test]
    fn addons_keep_insertion_order_and_upsert_in_place() {
        let s = Store::open_in_memory().unwrap();
        s.upsert_addon(&addon("https://a/manifest.json", "a"))
            .unwrap();
        s.upsert_addon(&addon("https://b/manifest.json", "b"))
            .unwrap();
        s.upsert_addon(&addon("https://a/manifest.json", "a2"))
            .unwrap();
        let ids: Vec<_> = s
            .addons()
            .unwrap()
            .into_iter()
            .map(|a| a.manifest.id)
            .collect();
        assert_eq!(ids, ["a2", "b"]);
        s.remove_addon("https://a/manifest.json").unwrap();
        assert_eq!(s.addons().unwrap().len(), 1);
    }

    #[test]
    fn continue_watching_skips_finished_items() {
        let s = Store::open_in_memory().unwrap();
        s.save_progress(&progress("tt1:1:1", "tt1", 50.0)).unwrap();
        s.save_progress(&progress("tt2", "tt2", 95.0)).unwrap();
        let items = s.continue_watching(10).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].meta_id, "tt1");
        assert!(s.progress("tt2").unwrap().unwrap().is_finished());
    }

    #[test]
    fn settings_round_trip() {
        let s = Store::open_in_memory().unwrap();
        assert_eq!(s.setting("theme").unwrap(), None);
        s.set_setting("theme", "dark").unwrap();
        s.set_setting("theme", "light").unwrap();
        assert_eq!(s.setting("theme").unwrap().as_deref(), Some("light"));
    }

    #[test]
    fn migrations_are_idempotent_on_reopen() {
        let dir = std::env::temp_dir().join(format!("tutio-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("t.db");
        Store::open(&path).unwrap().set_setting("k", "v").unwrap();
        assert_eq!(
            Store::open(&path).unwrap().setting("k").unwrap().as_deref(),
            Some("v")
        );
        std::fs::remove_dir_all(dir).ok();
    }
}
