//! Local-first persistence (SQLite). Everything the app needs works offline.
//!
//! Every per-person table is scoped by profile. Rows carry `updated_at` and deletions
//! leave a tombstone, so an optional cloud sync can later exchange only what changed.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::addon::Addon;
use crate::error::{Error, Result};

const MIGRATIONS: &[&str] = &[
    r#"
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
"#,
    r#"
    ALTER TABLE progress ADD COLUMN background TEXT;
"#,
    // v3: profiles, watched marks, addon toggles and tombstones for future sync.
    r#"
    CREATE TABLE profiles (
        id         INTEGER PRIMARY KEY AUTOINCREMENT,
        uid        TEXT NOT NULL UNIQUE DEFAULT (lower(hex(randomblob(16)))),
        name       TEXT NOT NULL,
        color      TEXT NOT NULL DEFAULT '#8CA0C8',
        position   INTEGER NOT NULL DEFAULT 0,
        created_at INTEGER NOT NULL,
        updated_at INTEGER NOT NULL
    );
    INSERT INTO profiles (id, name, color, position, created_at, updated_at)
    VALUES (1, 'Principal', '#8CA0C8', 0, strftime('%s','now'), strftime('%s','now'));

    CREATE TABLE library_v3 (
        profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
        meta_id    TEXT NOT NULL,
        meta_type  TEXT NOT NULL,
        name       TEXT NOT NULL,
        poster     TEXT,
        added_at   INTEGER NOT NULL,
        updated_at INTEGER NOT NULL,
        PRIMARY KEY (profile_id, meta_id)
    );
    INSERT INTO library_v3 SELECT 1, meta_id, meta_type, name, poster, added_at, added_at FROM library;
    DROP TABLE library;
    ALTER TABLE library_v3 RENAME TO library;

    CREATE TABLE progress_v3 (
        profile_id    INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
        video_id      TEXT NOT NULL,
        meta_id       TEXT NOT NULL,
        meta_type     TEXT NOT NULL,
        name          TEXT NOT NULL,
        poster        TEXT,
        background    TEXT,
        position_secs REAL NOT NULL,
        duration_secs REAL NOT NULL,
        updated_at    INTEGER NOT NULL,
        PRIMARY KEY (profile_id, video_id)
    );
    INSERT INTO progress_v3
        SELECT 1, video_id, meta_id, meta_type, name, poster, background,
               position_secs, duration_secs, updated_at
        FROM progress;
    DROP TABLE progress;
    ALTER TABLE progress_v3 RENAME TO progress;
    CREATE INDEX progress_updated ON progress(profile_id, updated_at DESC);

    CREATE TABLE watched (
        profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
        item_id    TEXT NOT NULL,
        meta_id    TEXT NOT NULL,
        meta_type  TEXT NOT NULL,
        name       TEXT NOT NULL,
        marked_at  INTEGER NOT NULL,
        PRIMARY KEY (profile_id, item_id)
    );
    CREATE INDEX watched_meta ON watched(profile_id, meta_id);

    CREATE TABLE tombstones (
        profile_id INTEGER NOT NULL,
        kind       TEXT NOT NULL,
        item_key   TEXT NOT NULL,
        deleted_at INTEGER NOT NULL,
        PRIMARY KEY (profile_id, kind, item_key)
    );

    ALTER TABLE addons ADD COLUMN enabled INTEGER NOT NULL DEFAULT 1;
"#,
    // v4: built-in avatar per profile.
    r#"
    ALTER TABLE profiles ADD COLUMN avatar TEXT;
"#,
    // v5: the stream last used for each video, so "continue watching" can resume in one click.
    r#"
    ALTER TABLE progress ADD COLUMN stream TEXT;
"#,
    // v6: last good addon responses, so the home screen paints instantly at launch.
    r#"
    CREATE TABLE cache (
        key        TEXT PRIMARY KEY,
        value      TEXT NOT NULL,
        fetched_at INTEGER NOT NULL
    );
"#,
    // v7: change tracking for cloud sync. `dirty` = changed locally since the last push.
    r#"
    ALTER TABLE profiles   ADD COLUMN dirty INTEGER NOT NULL DEFAULT 1;
    ALTER TABLE library    ADD COLUMN dirty INTEGER NOT NULL DEFAULT 1;
    ALTER TABLE progress   ADD COLUMN dirty INTEGER NOT NULL DEFAULT 1;
    ALTER TABLE watched    ADD COLUMN dirty INTEGER NOT NULL DEFAULT 1;
    ALTER TABLE tombstones ADD COLUMN dirty INTEGER NOT NULL DEFAULT 1;
    ALTER TABLE addons     ADD COLUMN updated_at INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE addons     ADD COLUMN dirty INTEGER NOT NULL DEFAULT 1;
"#,
    // v8: how each addon's links actually played on this device (automatic source choice).
    // Local only: it describes this network, not the account.
    r#"
    CREATE TABLE source_stats (
        addon      TEXT PRIMARY KEY,
        ok         REAL NOT NULL DEFAULT 0,
        fail       REAL NOT NULL DEFAULT 0,
        avg_ms     REAL NOT NULL DEFAULT 0,
        updated_at INTEGER NOT NULL
    );
    -- Account-level settings (`account.*`, e.g. the addon lock) sync to every device.
    ALTER TABLE settings ADD COLUMN updated_at INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE settings ADD COLUMN dirty INTEGER NOT NULL DEFAULT 0;
"#,
    // v9: whether the account in the cloud already has this profile. The server takes at most
    // 8 live profiles, so new ones only go up while there is room.
    r#"
    ALTER TABLE profiles ADD COLUMN in_cloud INTEGER NOT NULL DEFAULT 0;
"#,
    // v10: "continue watching" looks up each title's latest progress; without this index the
    // home screen scanned the table once per title.
    r#"
    CREATE INDEX progress_meta ON progress(profile_id, meta_id, updated_at);
"#,
];

/// Same cap as the cloud schema: one account, up to eight people.
/// Settings that belong to this device's sign-in and never go into backups.
pub fn is_device_secret(key: &str) -> bool {
    key.starts_with("sync.") || key == "active_profile"
}

pub const MAX_PROFILES: usize = 8;

/// The date of a local change: now, but always after the version it replaces (`previous`),
/// so a device whose clock runs behind still wins with the newer change.
fn stamp(previous: Option<i64>) -> i64 {
    previous.map_or(now(), |at| now().max(at.saturating_add(1)))
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or_default()
}

/// The profile everything belongs to until the person creates more.
pub const DEFAULT_PROFILE: i64 = 1;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub id: i64,
    pub uid: String,
    pub name: String,
    pub color: String,
    /// Built-in avatar id (e.g. `a07`), or `initial` for the letter on the colour;
    /// `None` lets the app draw one at random until somebody picks.
    #[serde(default)]
    pub avatar: Option<String>,
    pub position: i64,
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
    /// Wide artwork for landscape "continue watching" cards.
    #[serde(default)]
    pub background: Option<String>,
    pub position_secs: f64,
    pub duration_secs: f64,
    /// Unix seconds. `0` means "now" when saving.
    #[serde(default)]
    pub updated_at: i64,
    /// JSON of the addon stream last played. Local only: stream URLs can carry personal
    /// tokens, so backups and sync never include it.
    #[serde(default)]
    pub stream: Option<String>,
}

impl Progress {
    /// Considered finished once 92% has been watched (credits usually start there).
    pub fn is_finished(&self) -> bool {
        self.duration_secs > 0.0 && self.position_secs / self.duration_secs >= 0.92
    }
}

/// "Seen" mark for a movie, a whole series or a single episode (`item_id` is the video id).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WatchedItem {
    pub item_id: String,
    pub meta_id: String,
    pub meta_type: String,
    pub name: String,
    /// Unix seconds. `0` means "now" when saving.
    #[serde(default)]
    pub marked_at: i64,
}

/// One profile's personal data, as moved by import, export and backups.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProfileData {
    pub name: String,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub library: Vec<LibraryItem>,
    #[serde(default)]
    pub progress: Vec<Progress>,
    #[serde(default)]
    pub watched: Vec<WatchedItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AddonEntry {
    pub transport_url: String,
    #[serde(default = "yes")]
    pub enabled: bool,
}

fn yes() -> bool {
    true
}

/// Portable copy of everything Tutio stores (the "export my data" file).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Backup {
    pub format: String,
    pub version: u32,
    pub exported_at: i64,
    pub addons: Vec<AddonEntry>,
    pub profiles: Vec<ProfileData>,
    #[serde(default)]
    pub settings: BTreeMap<String, String>,
}

pub const BACKUP_FORMAT: &str = "tutio-backup";

/// What an import changed, for the confirmation shown to the person.
#[derive(Debug, Clone, Copy, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MergeCounts {
    pub library: usize,
    pub progress: usize,
    pub watched: usize,
}

pub struct Store {
    pub(crate) conn: Connection,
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
        conn.pragma_update(None, "foreign_keys", "ON")?;
        let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        let tx = conn.transaction()?;
        for (i, sql) in MIGRATIONS.iter().enumerate().skip(version.max(0) as usize) {
            tx.execute_batch(sql)?;
            tx.pragma_update(None, "user_version", (i + 1) as i64)?;
        }
        tx.commit()?;
        Ok(Self { conn })
    }

    /// Record a deletion. Call it before deleting the row: the deletion is dated after the
    /// row's own date even when this device's clock runs behind the one that wrote the row,
    /// or the cloud (last writer wins) would keep the row.
    fn tombstone(&self, profile: i64, kind: &str, key: &str) -> Result<()> {
        let row_at: Option<i64> = match kind {
            "profile" => self
                .conn
                .query_row(
                    "SELECT updated_at FROM profiles WHERE uid = ?1",
                    [key],
                    |r| r.get(0),
                )
                .optional()?,
            "addon" => self
                .conn
                .query_row(
                    "SELECT updated_at FROM addons WHERE transport_url = ?1",
                    [key],
                    |r| r.get(0),
                )
                .optional()?,
            "library" => self
                .conn
                .query_row(
                    "SELECT updated_at FROM library WHERE profile_id = ?1 AND meta_id = ?2",
                    params![profile, key],
                    |r| r.get(0),
                )
                .optional()?,
            "progress" => self
                .conn
                .query_row(
                    "SELECT updated_at FROM progress WHERE profile_id = ?1 AND video_id = ?2",
                    params![profile, key],
                    |r| r.get(0),
                )
                .optional()?,
            "watched" => self
                .conn
                .query_row(
                    "SELECT marked_at FROM watched WHERE profile_id = ?1 AND item_id = ?2",
                    params![profile, key],
                    |r| r.get(0),
                )
                .optional()?,
            _ => None,
        };
        self.conn.execute(
            "INSERT INTO tombstones (profile_id, kind, item_key, deleted_at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT DO UPDATE SET deleted_at = MAX(excluded.deleted_at, deleted_at + 1), dirty = 1",
            params![profile, kind, key, stamp(row_at)],
        )?;
        Ok(())
    }

    fn clear_tombstone(&self, profile: i64, kind: &str, key: &str) -> Result<()> {
        self.conn.execute(
            "DELETE FROM tombstones WHERE profile_id = ?1 AND kind = ?2 AND item_key = ?3",
            params![profile, kind, key],
        )?;
        Ok(())
    }

    // ---- profiles -----------------------------------------------------------

    pub fn profiles(&self) -> Result<Vec<Profile>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, uid, name, color, position, avatar FROM profiles ORDER BY position, id",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(Profile {
                id: r.get(0)?,
                uid: r.get(1)?,
                name: r.get(2)?,
                color: r.get(3)?,
                position: r.get(4)?,
                avatar: r.get(5)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn create_profile(&self, name: &str, color: &str, avatar: Option<&str>) -> Result<Profile> {
        let name = name.trim();
        if name.is_empty() {
            return Err(Error::Invalid("profile name is empty".into()));
        }
        if self.profiles()?.len() >= MAX_PROFILES {
            return Err(Error::Invalid("profile_limit".into()));
        }
        let t = now();
        self.conn.execute(
            "INSERT INTO profiles (name, color, avatar, position, created_at, updated_at)
             VALUES (?1, ?2, ?3, (SELECT COALESCE(MAX(position) + 1, 0) FROM profiles), ?4, ?4)",
            params![name, color, avatar, t],
        )?;
        let id = self.conn.last_insert_rowid();
        self.profiles()?
            .into_iter()
            .find(|p| p.id == id)
            .ok_or_else(|| Error::Invalid("profile vanished after insert".into()))
    }

    pub fn update_profile(
        &self,
        id: i64,
        name: &str,
        color: &str,
        avatar: Option<&str>,
    ) -> Result<()> {
        let name = name.trim();
        if name.is_empty() {
            return Err(Error::Invalid("profile name is empty".into()));
        }
        self.conn.execute(
            "UPDATE profiles SET name = ?2, color = ?3, avatar = ?4,
               updated_at = MAX(?5, updated_at + 1), dirty = 1
             WHERE id = ?1",
            params![id, name, color, avatar, now()],
        )?;
        Ok(())
    }

    /// Deletes a profile and all of its data. The last remaining profile cannot be deleted.
    pub fn delete_profile(&self, id: i64) -> Result<()> {
        let profiles = self.profiles()?;
        if profiles.len() <= 1 {
            return Err(Error::Invalid("the last profile cannot be deleted".into()));
        }
        if let Some(p) = profiles.iter().find(|p| p.id == id) {
            self.tombstone(0, "profile", &p.uid)?;
        }
        for table in ["library", "progress", "watched", "tombstones"] {
            self.conn
                .execute(&format!("DELETE FROM {table} WHERE profile_id = ?1"), [id])?;
        }
        self.conn
            .execute("DELETE FROM profiles WHERE id = ?1", [id])?;
        Ok(())
    }

    // ---- addons -------------------------------------------------------------

    /// Every installed addon in user order, enabled or not.
    pub fn addons(&self) -> Result<Vec<Addon>> {
        let mut stmt = self
            .conn
            .prepare("SELECT transport_url, manifest, enabled FROM addons ORDER BY position")?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, bool>(2)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (transport_url, manifest, enabled) = row?;
            match serde_json::from_str(&manifest) {
                Ok(manifest) => out.push(Addon {
                    transport_url,
                    manifest,
                    enabled,
                }),
                Err(e) => {
                    tracing::warn!(url = %crate::error::redact(&transport_url), error = %e, "skipping corrupt addon row")
                }
            }
        }
        Ok(out)
    }

    /// Insert or refresh an addon. New addons go to the end of the list.
    pub fn upsert_addon(&self, addon: &Addon) -> Result<()> {
        let manifest = serde_json::to_string(&addon.manifest)?;
        self.conn.execute(
            "INSERT INTO addons (transport_url, position, manifest, enabled, updated_at)
             VALUES (?1, (SELECT COALESCE(MAX(position) + 1, 0) FROM addons), ?2, ?3,
                     MAX(CAST(strftime('%s','now') AS INTEGER), COALESCE((SELECT deleted_at + 1 FROM tombstones
                       WHERE profile_id = 0 AND kind = 'addon' AND item_key = ?1), 0)))
             ON CONFLICT(transport_url) DO UPDATE SET manifest = excluded.manifest",
            params![addon.transport_url, manifest, addon.enabled],
        )?;
        // Installed again after a removal: the removal must not be synced any more.
        self.clear_tombstone(0, "addon", &addon.transport_url)
    }

    /// An add-on Tutio installed by itself (Cinemeta, OpenSubtitles) carries no decision of the
    /// person's: dated 0, it loses to whatever the account says (removed, disabled, moved).
    pub fn mark_default_addon(&self, transport_url: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE addons SET updated_at = 0 WHERE transport_url = ?1",
            [transport_url],
        )?;
        Ok(())
    }

    /// Whether the person removed this add-on (its deletion is remembered).
    pub fn addon_was_removed(&self, transport_url: &str) -> Result<bool> {
        Ok(self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM tombstones WHERE profile_id = 0 AND kind = 'addon'
               AND item_key = ?1)",
            [transport_url],
            |r| r.get(0),
        )?)
    }

    pub fn remove_addon(&self, transport_url: &str) -> Result<()> {
        self.tombstone(0, "addon", transport_url)?;
        self.conn.execute(
            "DELETE FROM addons WHERE transport_url = ?1",
            [transport_url],
        )?;
        Ok(())
    }

    pub fn set_addon_enabled(&self, transport_url: &str, enabled: bool) -> Result<()> {
        self.conn.execute(
            "UPDATE addons SET enabled = ?2,
               updated_at = MAX(CAST(strftime('%s','now') AS INTEGER), updated_at + 1), dirty = 1
             WHERE transport_url = ?1",
            params![transport_url, enabled],
        )?;
        Ok(())
    }

    /// Store a new order. URLs not listed keep their relative order after the listed ones.
    pub fn reorder_addons(&mut self, ordered: &[String]) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute("UPDATE addons SET position = position + 100000", [])?;
        for (i, url) in ordered.iter().enumerate() {
            tx.execute(
                "UPDATE addons SET position = ?2,
                   updated_at = MAX(CAST(strftime('%s','now') AS INTEGER), updated_at + 1), dirty = 1
                 WHERE transport_url = ?1",
                params![url, i as i64],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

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

    fn put_library(&self, profile: i64, item: &LibraryItem) -> Result<()> {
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

    // ---- progress -----------------------------------------------------------

    /// Save a position. Reaching the end also marks the video as watched.
    pub fn save_progress(&self, profile: i64, p: &Progress) -> Result<()> {
        let at = if p.updated_at > 0 {
            p.updated_at
        } else {
            now()
        };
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
               updated_at    = MAX(excluded.updated_at, updated_at + 1),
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
        if p.is_finished() {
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
               AND NOT EXISTS (SELECT 1 FROM watched w
                               WHERE w.profile_id = p.profile_id AND w.item_id = p.video_id)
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
                               WHERE w.profile_id = p.profile_id AND w.item_id = p.video_id)",
            )?;
            stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<Result<_, _>>()?
        };
        for (profile, video) in &done {
            self.tombstone(*profile, "progress", video)?;
            self.conn.execute(
                "DELETE FROM progress WHERE profile_id = ?1 AND video_id = ?2",
                params![profile, video],
            )?;
        }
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

    fn all_progress(&self, profile: i64) -> Result<Vec<Progress>> {
        let mut stmt = self.conn.prepare(
            "SELECT video_id, meta_id, meta_type, name, poster, position_secs, duration_secs,
                    updated_at, background, NULL
             FROM progress WHERE profile_id = ?1 ORDER BY updated_at DESC",
        )?;
        let rows = stmt.query_map([profile], row_to_progress)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    // ---- watched ------------------------------------------------------------

    pub fn set_watched(&self, profile: i64, item: &WatchedItem) -> Result<()> {
        let at = if item.marked_at > 0 {
            item.marked_at
        } else {
            now()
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
    }

    pub fn unset_watched(&self, profile: i64, item_id: &str) -> Result<()> {
        self.tombstone(profile, "watched", item_id)?;
        self.conn.execute(
            "DELETE FROM watched WHERE profile_id = ?1 AND item_id = ?2",
            params![profile, item_id],
        )?;
        Ok(())
    }

    /// Seen marks for one title (the title itself and any of its episodes).
    pub fn watched_for(&self, profile: i64, meta_id: &str) -> Result<Vec<String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT item_id FROM watched WHERE profile_id = ?1 AND meta_id = ?2")?;
        let rows = stmt.query_map(params![profile, meta_id], |r| r.get(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    fn all_watched(&self, profile: i64) -> Result<Vec<WatchedItem>> {
        let mut stmt = self.conn.prepare(
            "SELECT item_id, meta_id, meta_type, name, marked_at FROM watched
             WHERE profile_id = ?1 ORDER BY marked_at DESC",
        )?;
        let rows = stmt.query_map([profile], |r| {
            Ok(WatchedItem {
                item_id: r.get(0)?,
                meta_id: r.get(1)?,
                meta_type: r.get(2)?,
                name: r.get(3)?,
                marked_at: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    // ---- import / export ----------------------------------------------------

    /// Merge someone's data into `profile`. Existing positions only move forward in time:
    /// an imported progress row wins only when it is newer than the local one.
    pub fn merge_profile_data(&self, profile: i64, data: &ProfileData) -> Result<MergeCounts> {
        self.conn.execute_batch("BEGIN IMMEDIATE")?;
        match self.merge_inner(profile, data) {
            Ok(counts) => {
                self.conn.execute_batch("COMMIT")?;
                Ok(counts)
            }
            Err(e) => {
                self.conn.execute_batch("ROLLBACK").ok();
                Err(e)
            }
        }
    }

    fn merge_inner(&self, profile: i64, data: &ProfileData) -> Result<MergeCounts> {
        let mut counts = MergeCounts::default();
        for item in &data.library {
            self.put_library(profile, item)?;
            counts.library += 1;
        }
        for p in &data.progress {
            let newer = match self.progress(profile, &p.video_id)? {
                Some(local) => p.updated_at > local.updated_at,
                None => true,
            };
            if newer {
                self.save_progress(profile, p)?;
                counts.progress += 1;
            }
        }
        for w in &data.watched {
            self.set_watched(profile, w)?;
            counts.watched += 1;
        }
        Ok(counts)
    }

    pub fn export(&self) -> Result<Backup> {
        let mut profiles = Vec::new();
        for p in self.profiles()? {
            profiles.push(ProfileData {
                name: p.name.clone(),
                color: Some(p.color.clone()),
                library: self.library(p.id)?,
                progress: self.all_progress(p.id)?,
                watched: self.all_watched(p.id)?,
            });
        }
        let mut settings = BTreeMap::new();
        let mut stmt = self.conn.prepare("SELECT key, value FROM settings")?;
        for row in stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
            let (k, v) = row?;
            // Never write sign-in tokens or sync bookkeeping into a file people pass around.
            if !is_device_secret(&k) {
                settings.insert(k, v);
            }
        }
        Ok(Backup {
            format: BACKUP_FORMAT.into(),
            version: 1,
            exported_at: now(),
            addons: self
                .addons()?
                .into_iter()
                .map(|a| AddonEntry {
                    transport_url: a.transport_url,
                    enabled: a.enabled,
                })
                .collect(),
            profiles,
            settings,
        })
    }

    // ---- response cache -----------------------------------------------------

    /// Cached JSON for `key` and its age in seconds.
    pub fn cache_get(&self, key: &str) -> Result<Option<(String, i64)>> {
        Ok(self
            .conn
            .query_row(
                "SELECT value, fetched_at FROM cache WHERE key = ?1",
                [key],
                |r| Ok((r.get::<_, String>(0)?, now() - r.get::<_, i64>(1)?)),
            )
            .optional()?)
    }

    pub fn cache_put(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO cache (key, value, fetched_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, fetched_at = excluded.fetched_at",
            params![key, value, now()],
        )?;
        Ok(())
    }

    /// Drop cache entries older than `max_age_secs` (called at startup).
    /// Per-addon playback history used to rank sources.
    pub fn source_stats(
        &self,
    ) -> Result<std::collections::HashMap<String, crate::autopick::AddonStat>> {
        let mut stmt = self
            .conn
            .prepare("SELECT addon, ok, fail, avg_ms FROM source_stats")?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                crate::autopick::AddonStat {
                    ok: r.get(1)?,
                    fail: r.get(2)?,
                    avg_ms: r.get(3)?,
                },
            ))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Record one attempt. Old results fade (x0.9 per attempt) so an addon that was broken
    /// last month gets a fair chance again, and `avg_ms` is a moving average of time to picture.
    pub fn record_source(&self, addon: &str, ok: bool, ms: u64) -> Result<()> {
        self.conn.execute(
            "INSERT INTO source_stats (addon, ok, fail, avg_ms, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(addon) DO UPDATE SET
               ok = ok * 0.9 + excluded.ok,
               fail = fail * 0.9 + excluded.fail,
               avg_ms = CASE WHEN excluded.avg_ms <= 0 THEN avg_ms
                             WHEN avg_ms <= 0 THEN excluded.avg_ms
                             ELSE avg_ms * 0.7 + excluded.avg_ms * 0.3 END,
               updated_at = excluded.updated_at",
            rusqlite::params![
                addon,
                if ok { 1.0 } else { 0.0 },
                if ok { 0.0 } else { 1.0 },
                if ok { ms as f64 } else { 0.0 },
                now()
            ],
        )?;
        Ok(())
    }

    pub fn clear_source_stats(&self) -> Result<()> {
        self.conn.execute("DELETE FROM source_stats", [])?;
        Ok(())
    }

    /// Forget every cached catalog and title page (they are fetched again on demand).
    pub fn cache_clear(&self) -> Result<usize> {
        Ok(self.conn.execute("DELETE FROM cache", [])?)
    }

    pub fn cache_prune(&self, max_age_secs: i64) -> Result<usize> {
        Ok(self.conn.execute(
            "DELETE FROM cache WHERE fetched_at < ?1",
            [now() - max_age_secs],
        )?)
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
        // Only `account.*` keys travel to the cloud; the rest is per device.
        let account = key.starts_with(crate::sync::ACCOUNT_PREFIX);
        self.conn.execute(
            "INSERT INTO settings (key, value, updated_at, dirty) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value,
               updated_at = CASE WHEN excluded.dirty
                 THEN MAX(excluded.updated_at, settings.updated_at + 1) ELSE 0 END,
               dirty = excluded.dirty",
            rusqlite::params![key, value, if account { now() } else { 0 }, account],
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
        background: r.get(8)?,
        stream: r.get(9)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const P: i64 = DEFAULT_PROFILE;

    fn addon(url: &str, id: &str) -> Addon {
        Addon {
            transport_url: url.into(),
            manifest: serde_json::from_value(serde_json::json!({"id": id, "name": id})).unwrap(),
            enabled: true,
        }
    }

    fn progress(video: &str, meta: &str, pos: f64) -> Progress {
        Progress {
            video_id: video.into(),
            meta_id: meta.into(),
            meta_type: "series".into(),
            name: meta.into(),
            poster: None,
            background: None,
            position_secs: pos,
            duration_secs: 100.0,
            updated_at: 0,
            stream: None,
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
    fn addons_can_be_disabled_and_reordered() {
        let mut s = Store::open_in_memory().unwrap();
        for id in ["a", "b", "c"] {
            s.upsert_addon(&addon(&format!("https://{id}/manifest.json"), id))
                .unwrap();
        }
        s.set_addon_enabled("https://b/manifest.json", false)
            .unwrap();
        s.reorder_addons(&[
            "https://c/manifest.json".into(),
            "https://a/manifest.json".into(),
        ])
        .unwrap();
        let got: Vec<_> = s
            .addons()
            .unwrap()
            .into_iter()
            .map(|a| (a.manifest.id, a.enabled))
            .collect();
        assert_eq!(
            got,
            [("c".into(), true), ("a".into(), true), ("b".into(), false)]
        );
    }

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
        s.save_progress(P, &progress("tt1:1:1", "tt1", 95.0))
            .unwrap();
        s.set_watched(P, &seen("tt1:1:1")).unwrap();
        s.save_progress(P, &progress("tt1:1:2", "tt1", 95.0))
            .unwrap();
        // Finishing marks it seen; the person took the mark off again: keep the position.
        s.unset_watched(P, "tt1:1:2").unwrap();
        s.save_progress(P, &progress("tt1:1:3", "tt1", 50.0))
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
    fn marking_seen_hides_from_continue_watching_and_can_be_undone() {
        let s = Store::open_in_memory().unwrap();
        s.save_progress(P, &progress("tt1:1:1", "tt1", 30.0))
            .unwrap();
        let w = WatchedItem {
            item_id: "tt1:1:1".into(),
            meta_id: "tt1".into(),
            meta_type: "series".into(),
            name: "One".into(),
            marked_at: 0,
        };
        s.set_watched(P, &w).unwrap();
        assert!(s.continue_watching(P, 10).unwrap().is_empty());
        s.unset_watched(P, "tt1:1:1").unwrap();
        assert_eq!(s.continue_watching(P, 10).unwrap().len(), 1);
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

    #[test]
    fn last_stream_is_kept_locally_but_never_exported() {
        let s = Store::open_in_memory().unwrap();
        let mut p = progress("tt1", "tt1", 10.0);
        p.stream = Some(r#"{"url":"https://cdn/x?token=secret"}"#.into());
        s.save_progress(P, &p).unwrap();
        s.save_progress(P, &progress("tt1", "tt1", 20.0)).unwrap();
        let got = s.continue_watching(P, 5).unwrap();
        assert!(got[0].stream.as_deref().unwrap().contains("token"));
        let backup = serde_json::to_string(&s.export().unwrap()).unwrap();
        assert!(
            !backup.contains("secret"),
            "tokens must not leak into backups"
        );
    }

    #[test]
    fn profiles_keep_data_apart_and_delete_cleanly() {
        let s = Store::open_in_memory().unwrap();
        let kid = s.create_profile("Ana", "#ff0000", Some("fox")).unwrap();
        assert_eq!(kid.avatar.as_deref(), Some("fox"));
        s.add_to_library(P, "tt1", "movie", "One", None).unwrap();
        s.add_to_library(kid.id, "tt2", "movie", "Two", None)
            .unwrap();
        assert_eq!(s.library(P).unwrap().len(), 1);
        assert_eq!(s.library(kid.id).unwrap()[0].meta_id, "tt2");
        s.delete_profile(kid.id).unwrap();
        assert_eq!(s.profiles().unwrap().len(), 1);
        assert!(s.delete_profile(P).is_err(), "the last profile stays");
        assert!(s.create_profile("  ", "#000", None).is_err());
        for i in 0..7 {
            s.create_profile(&format!("p{i}"), "#000", None).unwrap();
        }
        assert_eq!(s.profiles().unwrap().len(), MAX_PROFILES);
        assert!(
            s.create_profile("ninth", "#000", None).is_err(),
            "eight at most"
        );
    }

    #[test]
    fn merge_only_moves_progress_forward_and_export_round_trips() {
        let s = Store::open_in_memory().unwrap();
        let mut local = progress("tt1", "tt1", 40.0);
        local.updated_at = 2_000;
        s.save_progress(P, &local).unwrap();

        let mut older = progress("tt1", "tt1", 10.0);
        older.updated_at = 1_000;
        let mut newer = progress("tt9", "tt9", 15.0);
        newer.updated_at = 3_000;
        let counts = s
            .merge_profile_data(
                P,
                &ProfileData {
                    name: "x".into(),
                    progress: vec![older, newer],
                    library: vec![LibraryItem {
                        meta_id: "tt5".into(),
                        meta_type: "movie".into(),
                        name: "Five".into(),
                        poster: None,
                        added_at: 0,
                    }],
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(counts.progress, 1);
        assert_eq!(s.progress(P, "tt1").unwrap().unwrap().position_secs, 40.0);
        let backup = s.export().unwrap();
        assert_eq!(backup.format, BACKUP_FORMAT);
        assert_eq!(backup.profiles[0].progress.len(), 2);
        assert_eq!(backup.profiles[0].library[0].meta_id, "tt5");
    }

    #[test]
    fn cache_round_trip_and_prune() {
        let s = Store::open_in_memory().unwrap();
        assert!(s.cache_get("k").unwrap().is_none());
        s.cache_put("k", "[1]").unwrap();
        let (v, age) = s.cache_get("k").unwrap().unwrap();
        assert_eq!(v, "[1]");
        assert!(age <= 1);
        assert_eq!(
            s.cache_prune(-10).unwrap(),
            1,
            "everything is older than the future"
        );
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

    #[test]
    fn v2_databases_migrate_into_the_default_profile() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(MIGRATIONS[0]).unwrap();
        conn.execute_batch(MIGRATIONS[1]).unwrap();
        conn.pragma_update(None, "user_version", 2).unwrap();
        conn.execute(
            "INSERT INTO progress VALUES ('tt1', 'tt1', 'movie', 'One', NULL, 5.0, 100.0, 7, NULL)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO library VALUES ('tt2', 'movie', 'Two', NULL, 9)",
            [],
        )
        .unwrap();
        let s = Store::init(conn).unwrap();
        assert_eq!(s.progress(P, "tt1").unwrap().unwrap().position_secs, 5.0);
        assert_eq!(s.library(P).unwrap()[0].meta_id, "tt2");
        assert!(s.addons().unwrap().is_empty());
    }
}
