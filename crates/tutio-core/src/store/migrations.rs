//! The database schema, one migration per version, and opening a store (which brings an
//! older database up to date).

use std::path::Path;

use rusqlite::Connection;

use super::Store;
use crate::error::Result;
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::tests::P;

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
