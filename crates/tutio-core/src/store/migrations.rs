//! The database schema, one migration per version, and opening a store (which brings an
//! older database up to date).

use std::path::{Path, PathBuf};

use rusqlite::{Connection, TransactionBehavior};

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
    // v11: profiles synced before v9 still said they weren't in the cloud, so the first sign-in
    // steps could drop the account's own default profile. `dirty = 0` is only ever set by a
    // push or a pull, so those profiles are the account's.
    r#"
    UPDATE profiles SET in_cloud = 1 WHERE dirty = 0 AND in_cloud = 0;
"#,
    // v12: the shell offers the stock Cinemeta add-on until `defaults.cinemeta` says it was
    // offered. Copies from before that marker only offered it to an empty install: one that
    // was used and has no Cinemeta had it removed (perhaps on another device, whose removal
    // synced without leaving a trace here), so it must not come back by itself.
    r#"
    INSERT OR IGNORE INTO settings (key, value)
    SELECT 'defaults.cinemeta', '1'
    WHERE EXISTS (SELECT 1 FROM addons)
       OR EXISTS (SELECT 1 FROM settings WHERE key IN ('defaults.opensubtitles', 'welcome_done'));
"#,
    // v13: how each link played on this device lately (automatic source choice): one that just
    // failed is tried after the others the next time. Local only, like `source_stats`; rows
    // fade in days and old ones are dropped at startup.
    r#"
    CREATE TABLE link_stats (
        link       TEXT PRIMARY KEY,
        ok         REAL NOT NULL DEFAULT 0,
        fail       REAL NOT NULL DEFAULT 0,
        updated_at INTEGER NOT NULL
    );
"#,
    // v14: repairs older versions could leave behind.
    // - Profiles sharing a position (a backup restored before 2026-12-20 copied its positions
    //   as they were): with no main profile recorded, the first in `position, uid` is the main
    //   one, and older versions broke the tie by local id instead. Positions are numbered
    //   again in the order those versions showed, so the main profile stays who it was. Only
    //   on a device that never synced and records no main profile: elsewhere the account
    //   names it, and local ids, which differ between devices, must not reorder the family.
    // - Dates and positions a damaged or hand-edited backup pushed past the largest integer
    //   became decimals with the next change, which can't be read back as dates.
    r#"
    CREATE TEMP TABLE profile_order AS
        SELECT q.id,
               (SELECT COUNT(*) FROM profiles p
                 WHERE p.position < q.position OR (p.position = q.position AND p.id < q.id)) AS pos
        FROM profiles q
        WHERE (EXISTS (SELECT 1 FROM profiles a JOIN profiles b
                         ON a.position = b.position AND a.id <> b.id)
               OR EXISTS (SELECT 1 FROM profiles WHERE typeof(position) <> 'integer'))
          AND NOT EXISTS (SELECT 1 FROM profiles WHERE in_cloud = 1)
          AND NOT EXISTS (SELECT 1 FROM settings s JOIN profiles p ON p.uid = s.value
                          WHERE s.key = 'account.owner');
    UPDATE profiles SET
        position = (SELECT pos FROM profile_order o WHERE o.id = profiles.id),
        updated_at = MIN(MAX(CAST(updated_at AS INTEGER) + 1, CAST(strftime('%s','now') AS INTEGER)),
                         253402300799),
        dirty = 1
    WHERE id IN (SELECT o.id FROM profile_order o JOIN profiles p ON p.id = o.id
                 WHERE p.position IS NOT o.pos OR typeof(p.position) <> 'integer');
    DROP TABLE profile_order;
    UPDATE profiles   SET position   = CAST(MIN(MAX(position, 0), 1000) AS INTEGER) WHERE typeof(position) = 'real';

    UPDATE profiles   SET created_at = CAST(MIN(MAX(created_at, 0), 253402300799) AS INTEGER) WHERE typeof(created_at) = 'real';
    UPDATE profiles   SET updated_at = CAST(MIN(MAX(updated_at, 0), 253402300799) AS INTEGER) WHERE typeof(updated_at) = 'real';
    UPDATE library    SET added_at   = CAST(MIN(MAX(added_at, 0), 253402300799) AS INTEGER) WHERE typeof(added_at) = 'real';
    UPDATE library    SET updated_at = CAST(MIN(MAX(updated_at, 0), 253402300799) AS INTEGER) WHERE typeof(updated_at) = 'real';
    UPDATE progress   SET updated_at = CAST(MIN(MAX(updated_at, 0), 253402300799) AS INTEGER) WHERE typeof(updated_at) = 'real';
    UPDATE watched    SET marked_at  = CAST(MIN(MAX(marked_at, 0), 253402300799) AS INTEGER) WHERE typeof(marked_at) = 'real';
    UPDATE tombstones SET deleted_at = CAST(MIN(MAX(deleted_at, 0), 253402300799) AS INTEGER) WHERE typeof(deleted_at) = 'real';
    UPDATE addons     SET updated_at = CAST(MIN(MAX(updated_at, 0), 253402300799) AS INTEGER) WHERE typeof(updated_at) = 'real';
    UPDATE settings   SET updated_at = CAST(MIN(MAX(updated_at, 0), 253402300799) AS INTEGER) WHERE typeof(updated_at) = 'real';
"#,
    // v15: a profile's PIN, as the hash the account's web page wrote (`store/pin.rs`). Comes
    // only from the account (sync); this device never writes or sends it.
    r#"
    ALTER TABLE profiles ADD COLUMN pin TEXT;
"#,
    // v16: kids profiles (`kids.rs`), marked on the account's web page like the PIN: comes only
    // from the account (sync), never written or sent by this device.
    r#"
    ALTER TABLE profiles ADD COLUMN kids INTEGER NOT NULL DEFAULT 0;
"#,
    // v17: each profile's own lists (`lists.rs`), synced like the library.
    r#"
    CREATE TABLE lists (
        profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
        uid        TEXT NOT NULL,
        name       TEXT NOT NULL,
        position   INTEGER NOT NULL DEFAULT 0,
        updated_at INTEGER NOT NULL,
        dirty      INTEGER NOT NULL DEFAULT 1,
        PRIMARY KEY (profile_id, uid)
    );
    CREATE TABLE list_items (
        profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
        list_uid   TEXT NOT NULL,
        meta_id    TEXT NOT NULL,
        meta_type  TEXT NOT NULL,
        name       TEXT NOT NULL,
        poster     TEXT,
        added_at   INTEGER NOT NULL,
        updated_at INTEGER NOT NULL,
        dirty      INTEGER NOT NULL DEFAULT 1,
        PRIMARY KEY (profile_id, list_uid, meta_id)
    );
    CREATE INDEX list_items_meta ON list_items(profile_id, meta_id);
"#,
    // v18: a profile's connections to Trakt and SIMKL (`store/trackers.rs`) and the seen marks
    // still to be sent to them. Device-local (C-1): never synced, never in a backup, gone with
    // the profile (and with the account, which takes its profiles).
    r#"
    CREATE TABLE tracker_accounts (
        profile_id      INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
        service         TEXT NOT NULL,
        access_token    TEXT NOT NULL,
        refresh_token   TEXT,
        expires_at      INTEGER,
        username        TEXT,
        needs_reconnect INTEGER NOT NULL DEFAULT 0,
        connected_at    INTEGER NOT NULL,
        imported_at     INTEGER,
        activity        TEXT,
        left_out        INTEGER NOT NULL DEFAULT 0,
        PRIMARY KEY (profile_id, service)
    );
    CREATE TABLE tracker_queue (
        profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
        service    TEXT NOT NULL,
        item_id    TEXT NOT NULL,
        meta_type  TEXT NOT NULL,
        watched_at INTEGER NOT NULL,
        tries      INTEGER NOT NULL DEFAULT 0,
        next_at    INTEGER NOT NULL DEFAULT 0,
        PRIMARY KEY (profile_id, service, item_id)
    );
"#,
    // v19: the Discover page (`store/taste.rs`). What a profile said about titles there
    // (`taste_marks`), the titles gathered to suggest from (`taste_pool`), and what is known
    // about the titles of its history (`title_facts`), which taste is worked out from. On this
    // device only: never synced; the marks are the profile's own choices, so they go into
    // backups, the other two are fetched again.
    r#"
    CREATE TABLE taste_marks (
        profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
        meta_id    TEXT NOT NULL,
        meta_type  TEXT NOT NULL,
        name       TEXT NOT NULL,
        poster     TEXT,
        opinion    TEXT NOT NULL,
        marked_at  INTEGER NOT NULL,
        PRIMARY KEY (profile_id, meta_id)
    );
    CREATE TABLE taste_pool (
        profile_id INTEGER PRIMARY KEY REFERENCES profiles(id) ON DELETE CASCADE,
        value      TEXT NOT NULL,
        fetched_at INTEGER NOT NULL
    );
    CREATE TABLE title_facts (
        meta_id    TEXT PRIMARY KEY,
        value      TEXT NOT NULL,
        fetched_at INTEGER NOT NULL
    );
"#,
    // v20: the account's profiles and settings are read from the start once more. Up to v14 a
    // device read profiles without the PIN and the kids mark (v15, v16) and moved its cursor
    // past them, so one set on the account's page before the update never got here. Moved back,
    // not removed: without a cursor the next sync would count as the first and join the
    // account's profiles by name again (`sync_once`).
    r#"
    UPDATE settings SET value = '1970-01-02T00:00:00+00:00'
    WHERE key LIKE 'sync.cursor.%.profiles' OR key LIKE 'sync.cursor.%.settings';
"#,
    // v21: dates saved before they were kept in range as they arrive (`sync/wire.rs` `date`).
    // One at the end of what fits an integer leaves no room for the next change, dated one second
    // after it: that one came out as a decimal, and the row couldn't be read again. The range is
    // the one dates from the account are kept in, not a backup's year 9999 nor today: the server
    // settles changes by the dates it holds, and would refuse whatever is made here after a date
    // shortened below its own. Nothing is sent again for it.
    r#"
    UPDATE profiles   SET created_at = CAST(MIN(MAX(created_at, 0), 4611686018427387903) AS INTEGER) WHERE created_at NOT BETWEEN 0 AND 4611686018427387903;
    UPDATE profiles   SET updated_at = CAST(MIN(MAX(updated_at, 0), 4611686018427387903) AS INTEGER) WHERE updated_at NOT BETWEEN 0 AND 4611686018427387903;
    UPDATE library    SET added_at   = CAST(MIN(MAX(added_at, 0), 4611686018427387903) AS INTEGER) WHERE added_at NOT BETWEEN 0 AND 4611686018427387903;
    UPDATE library    SET updated_at = CAST(MIN(MAX(updated_at, 0), 4611686018427387903) AS INTEGER) WHERE updated_at NOT BETWEEN 0 AND 4611686018427387903;
    UPDATE progress   SET updated_at = CAST(MIN(MAX(updated_at, 0), 4611686018427387903) AS INTEGER) WHERE updated_at NOT BETWEEN 0 AND 4611686018427387903;
    UPDATE watched    SET marked_at  = CAST(MIN(MAX(marked_at, 0), 4611686018427387903) AS INTEGER) WHERE marked_at NOT BETWEEN 0 AND 4611686018427387903;
    UPDATE lists      SET updated_at = CAST(MIN(MAX(updated_at, 0), 4611686018427387903) AS INTEGER) WHERE updated_at NOT BETWEEN 0 AND 4611686018427387903;
    UPDATE list_items SET added_at   = CAST(MIN(MAX(added_at, 0), 4611686018427387903) AS INTEGER) WHERE added_at NOT BETWEEN 0 AND 4611686018427387903;
    UPDATE list_items SET updated_at = CAST(MIN(MAX(updated_at, 0), 4611686018427387903) AS INTEGER) WHERE updated_at NOT BETWEEN 0 AND 4611686018427387903;
    UPDATE tombstones SET deleted_at = CAST(MIN(MAX(deleted_at, 0), 4611686018427387903) AS INTEGER) WHERE deleted_at NOT BETWEEN 0 AND 4611686018427387903;
    UPDATE addons     SET updated_at = CAST(MIN(MAX(updated_at, 0), 4611686018427387903) AS INTEGER) WHERE updated_at NOT BETWEEN 0 AND 4611686018427387903;
    UPDATE settings   SET updated_at = CAST(MIN(MAX(updated_at, 0), 4611686018427387903) AS INTEGER) WHERE updated_at NOT BETWEEN 0 AND 4611686018427387903;
"#,
    // v22: how each person listens, reads and goes on to the next episode follows the profile
    // (`store::prefs`), out of the device's one `player` object, which every profile shared.
    // Each profile here starts with what this device used, only where it isn't the default, and
    // dated so far back that anything its account already holds wins. The language isn't among
    // them: nothing tells one that was chosen from the system's, and it goes on as the device's.
    r#"
    INSERT OR IGNORE INTO settings (key, value, updated_at, dirty)
    SELECT 'account.prefs.' || p.uid, moved.value, 1, 1
    FROM profiles p, (
        SELECT COUNT(*) AS fields,
               json_group_object(f.key, CASE f.type WHEN 'true' THEN json('true')
                                                    WHEN 'false' THEN json('false')
                                                    ELSE f.value END) AS value
        FROM settings s,
             json_each(CASE WHEN json_valid(s.value) THEN s.value ELSE '{}' END) f
        WHERE s.key = 'player' AND (
              (f.key IN ('audioLangs', 'subLangs') AND f.type = 'text' AND f.value <> '')
           OR (f.key IN ('subsOff', 'subBold') AND f.type = 'true')
           OR (f.key = 'autoNext' AND f.type = 'false')
           OR (f.key = 'subScale' AND f.type IN ('integer', 'real') AND f.value <> 1)
           OR (f.key = 'subPos' AND f.type IN ('integer', 'real') AND f.value <> 100)
           OR (f.key = 'subColor' AND f.type = 'text' AND UPPER(f.value) <> '#FFFFFF')
           OR (f.key = 'subStyle' AND f.type = 'text' AND f.value <> 'outline'))
    ) moved
    WHERE moved.fields > 0;
    UPDATE settings SET value = json_remove(value, '$.audioLangs', '$.subLangs', '$.subsOff',
        '$.subScale', '$.subColor', '$.subStyle', '$.subPos', '$.subBold', '$.autoNext')
    WHERE key = 'player' AND json_valid(value);
"#,
    // v23: the start drops old cached answers without reading the whole cache.
    r#"
    CREATE INDEX cache_fetched ON cache(fetched_at);
"#,
    // v24: the viewing log (`store/viewing.rs`, R-LIB-14): the seconds each profile really watched
    // of each title, by day (counted from 1970-01-01, where the person was) and block of three
    // hours, and how many of its videos reached the end; `began_at` and `last_at` are when the
    // row was made and last added to. `dirty`: not yet in this device's rows of the account's
    // copy. `viewing_titles` keeps what a look back needs of each title.
    r#"
    CREATE TABLE viewing (
        profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
        day        INTEGER NOT NULL,
        meta_id    TEXT NOT NULL,
        finished   INTEGER NOT NULL DEFAULT 0,
        b0 INTEGER NOT NULL DEFAULT 0,
        b1 INTEGER NOT NULL DEFAULT 0,
        b2 INTEGER NOT NULL DEFAULT 0,
        b3 INTEGER NOT NULL DEFAULT 0,
        b4 INTEGER NOT NULL DEFAULT 0,
        b5 INTEGER NOT NULL DEFAULT 0,
        b6 INTEGER NOT NULL DEFAULT 0,
        b7 INTEGER NOT NULL DEFAULT 0,
        began_at   INTEGER NOT NULL,
        last_at    INTEGER NOT NULL,
        dirty      INTEGER NOT NULL DEFAULT 1,
        PRIMARY KEY (profile_id, day, meta_id)
    );
    CREATE TABLE viewing_titles (
        profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
        meta_id    TEXT NOT NULL,
        meta_type  TEXT NOT NULL,
        name       TEXT NOT NULL,
        facts      TEXT,
        PRIMARY KEY (profile_id, meta_id)
    );
"#,
    // v25: what each profile picks by hand over automatic mode's choice (`autopick::habits`): how
    // much it likes each trait of a source, and how unsure that is. Local only, like
    // `source_stats`, which since then also holds what this device learned of its networks and of
    // the formats it decodes (`autopick::learn` has their keys).
    r#"
    CREATE TABLE source_habits (
        profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
        trait      TEXT NOT NULL,
        mean       REAL NOT NULL,
        var        REAL NOT NULL,
        updated_at INTEGER NOT NULL,
        PRIMARY KEY (profile_id, trait)
    );
"#,
    // v26: how each source add-on answered and how its sources played, by the hour (counted from
    // 1970-01-01), for a person to read (`health.rs`, R-ADD-12). `addon` is a hash of its address,
    // `what` a name of `health::What`, `ms` the time of all `count` together, and `streak` how many of
    // those failures came since it last answered. Local only, like `source_stats`.
    r#"
    CREATE TABLE source_health (
        addon  TEXT NOT NULL,
        hour   INTEGER NOT NULL,
        what   TEXT NOT NULL,
        count  INTEGER NOT NULL,
        ms     INTEGER NOT NULL,
        streak INTEGER NOT NULL,
        PRIMARY KEY (addon, hour, what)
    ) WITHOUT ROWID;
"#,
    // v27: what an add-on failed on since it last answered anything, by title (a hash too), and how the
    // last time: three titles are an add-on that is down, one title three times is that title. It
    // takes the place of `streak`, which counted the requests.
    r#"
    ALTER TABLE source_health DROP COLUMN streak;
    CREATE TABLE source_failing (
        addon TEXT NOT NULL,
        title TEXT NOT NULL,
        hour  INTEGER NOT NULL,
        what  TEXT NOT NULL,
        PRIMARY KEY (addon, title)
    ) WITHOUT ROWID;
"#,
];

/// The copy of the database taken before migrating from `version` (see [`back_up_before`]).
fn backup_path(db: &Path, version: i64) -> PathBuf {
    let mut name = db.as_os_str().to_owned();
    name.push(format!(".v{version}.bak"));
    PathBuf::from(name)
}

/// Copy an existing database before migrating it, so a migration that goes wrong on someone's
/// data can be undone by hand. Only the latest copy is kept, until whoever it belongs to signs
/// out ([`Store::remove_migration_copies`]). Never stops the app from starting:
/// a copy that fails is logged and the migration goes ahead.
fn back_up_before(conn: &Connection, db: &Path, version: i64) {
    let target = backup_path(db, version);
    let mut partial = target.as_os_str().to_owned();
    partial.push(".tmp");
    let partial = PathBuf::from(partial);
    // VACUUM INTO refuses to write over a file.
    let _ = std::fs::remove_file(&partial);
    if let Err(e) = conn.execute("VACUUM INTO ?1", [partial.to_string_lossy()]) {
        tracing::warn!(error = %e, "could not copy the database before migrating it");
        let _ = std::fs::remove_file(&partial);
        return;
    }
    // Older copies go once the new one is complete.
    remove_copies(db);
    if let Err(e) = std::fs::rename(&partial, &target) {
        tracing::warn!(error = %e, "could not keep the copy of the database");
        let _ = std::fs::remove_file(&partial);
    }
}

/// Delete every copy of `db` taken before a migration (`<db>.v<number>.bak`, see
/// [`backup_path`]). Best effort: a copy that can't be removed stays.
fn remove_copies(db: &Path) {
    let (Some(dir), Some(file)) = (db.parent(), db.file_name()) else {
        return;
    };
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let prefix = format!("{}.v", file.to_string_lossy());
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let is_copy = name
            .strip_prefix(&prefix)
            .and_then(|rest| rest.strip_suffix(".bak"))
            .is_some_and(|version| version.parse::<i64>().is_ok());
        if is_copy {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

impl Store {
    #[cfg(not(target_arch = "wasm32"))]
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        Self::init(conn, Some(path))
    }

    /// In a browser the database lives in the VFS the web app registered as SQLite's default
    /// (OPFS), which has no shared memory, so no WAL; and there is no file system to copy it to
    /// before a migration, so none is taken.
    #[cfg(target_arch = "wasm32")]
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        Self::init(Connection::open(path.as_ref())?, None)
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?, None)
    }

    /// Delete the copy taken before an update's migration: the whole database, with every
    /// profile's history, the add-ons' keys and the connected services' tokens.
    pub(crate) fn remove_migration_copies(&self) {
        // Empty for a database in memory.
        if let Some(db) = self.conn.path().filter(|p| !p.is_empty()) {
            remove_copies(Path::new(db));
        }
    }

    /// Bring the schema up to date. `path` is the database file, for the copy taken before an
    /// existing database is migrated (`None`: in memory, nothing to copy).
    fn init(mut conn: Connection, path: Option<&Path>) -> Result<Self> {
        conn.pragma_update(None, "foreign_keys", "ON")?;
        let target = MIGRATIONS.len() as i64;
        let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        // VACUUM can't run inside a transaction, so the copy comes first.
        if let Some(path) = path
            && version > 0
            && version < target
        {
            back_up_before(&conn, path, version);
        }
        // The version is read again under the write lock: two copies of the app starting at
        // once would otherwise both see the old version and run the same migrations twice.
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let version: i64 = tx.pragma_query_value(None, "user_version", |r| r.get(0))?;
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
        let s = Store::init(conn, None).unwrap();
        assert_eq!(s.progress(P, "tt1").unwrap().unwrap().position_secs, 5.0);
        assert_eq!(s.library(P).unwrap()[0].meta_id, "tt2");
        assert!(s.addons().unwrap().is_empty());
    }

    /// A database as an older Tutio left it.
    fn at_version(conn: &Connection, version: usize) {
        for sql in &MIGRATIONS[..version] {
            conn.execute_batch(sql).unwrap();
        }
        conn.pragma_update(None, "user_version", version as i64)
            .unwrap();
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tutio-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn profiles_synced_before_v9_count_as_the_accounts() {
        let conn = Connection::open_in_memory().unwrap();
        at_version(&conn, 10);
        conn.execute_batch(
            "UPDATE profiles SET dirty = 0;
             INSERT INTO profiles (name, created_at, updated_at, dirty) VALUES ('New', 1, 1, 1);",
        )
        .unwrap();
        let s = Store::init(conn, None).unwrap();
        let in_cloud: Vec<(String, bool)> = s
            .conn
            .prepare("SELECT name, in_cloud FROM profiles ORDER BY id")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(
            in_cloud,
            [("Principal".to_string(), true), ("New".to_string(), false)]
        );
    }

    /// What a test build of v26 wrote stays, and more is added to it.
    #[test]
    fn source_health_goes_on_from_its_first_shape() {
        let conn = Connection::open_in_memory().unwrap();
        at_version(&conn, 26);
        conn.execute_batch(
            "INSERT INTO source_health VALUES ('a', 1, 'found', 2, 900, 0), ('a', 2, 'timeout', 3, 9, 3);",
        )
        .unwrap();
        let s = Store::init(conn, None).unwrap();
        let kept: (i64, i64) = s
            .conn
            .query_row(
                "SELECT (SELECT SUM(count) FROM source_health), (SELECT COUNT(*) FROM source_failing)",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(kept, (5, 0));
        s.clear_source_history().unwrap();
    }

    #[test]
    fn a_used_database_does_not_get_cinemeta_back() {
        let conn = Connection::open_in_memory().unwrap();
        at_version(&conn, 10);
        conn.execute(
            "INSERT INTO settings (key, value) VALUES ('welcome_done', '1')",
            [],
        )
        .unwrap();
        let s = Store::init(conn, None).unwrap();
        assert_eq!(
            s.setting("defaults.cinemeta").unwrap().as_deref(),
            Some("1")
        );

        let conn = Connection::open_in_memory().unwrap();
        at_version(&conn, 10);
        conn.execute(
            "INSERT INTO addons (transport_url, position, manifest) VALUES ('https://a', 0, '{}')",
            [],
        )
        .unwrap();
        let s = Store::init(conn, None).unwrap();
        assert!(s.setting("defaults.cinemeta").unwrap().is_some());
    }

    #[test]
    fn a_new_or_untouched_database_still_gets_cinemeta() {
        // A first launch offline (nothing installed, the welcome not finished) tries again.
        let conn = Connection::open_in_memory().unwrap();
        at_version(&conn, 10);
        let s = Store::init(conn, None).unwrap();
        assert!(s.setting("defaults.cinemeta").unwrap().is_none());
        let fresh = Store::open_in_memory().unwrap();
        assert!(fresh.setting("defaults.cinemeta").unwrap().is_none());
    }

    #[test]
    fn an_existing_database_is_copied_before_migrating() {
        let dir = temp_dir("backup");
        let path = dir.join("t.db");
        {
            let conn = Connection::open(&path).unwrap();
            at_version(&conn, 10);
            conn.execute("INSERT INTO settings (key, value) VALUES ('k', 'v')", [])
                .unwrap();
        }
        std::fs::write(dir.join("t.db.v3.bak"), b"older copy").unwrap();
        Store::open(&path).unwrap();
        let copy = dir.join("t.db.v10.bak");
        assert!(copy.exists(), "copy taken before migrating");
        assert!(
            !dir.join("t.db.v3.bak").exists(),
            "only the latest copy is kept"
        );
        let old = Connection::open(&copy).unwrap();
        let version: i64 = old
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .unwrap();
        assert_eq!(version, 10, "the copy is the database as it was");
        let kept: String = old
            .query_row("SELECT value FROM settings WHERE key = 'k'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(kept, "v");
        drop(old);
        // Up to date: opening again copies nothing.
        std::fs::remove_file(&copy).unwrap();
        Store::open(&path).unwrap();
        assert!(!copy.exists());
        // A new database has nothing to copy.
        Store::open(dir.join("new.db")).unwrap();
        assert!(!dir.join("new.db.v0.bak").exists());
        std::fs::remove_dir_all(dir).ok();
    }

    /// The copy holds everything the account had here, so signing out takes it too.
    #[test]
    fn signing_out_takes_the_copy_with_it() {
        let dir = temp_dir("sign-out");
        let path = dir.join("t.db");
        at_version(&Connection::open(&path).unwrap(), 10);
        let s = Store::open(&path).unwrap();
        let copy = dir.join("t.db.v10.bak");
        assert!(copy.exists());
        s.forget_account("Me", &[]).unwrap();
        assert!(!copy.exists());
        assert_eq!(s.profiles().unwrap()[0].name, "Me");
        drop(s);
        std::fs::remove_dir_all(dir).ok();
    }

    /// What the box on Windows says to do (`tutio-shell/src/start_box.rs`): the damaged file is
    /// renamed, and Tutio opened again. Its `-wal` and `-shm`, left by a power cut, stay where
    /// they are and must not end up in the new database.
    #[test]
    fn a_damaged_database_put_aside_leaves_a_fresh_one() {
        let dir = temp_dir("aside");
        let path = dir.join("t.db");
        let left = |suffix: &str| dir.join(format!("t.db{suffix}"));
        let cut = |suffix: &str| dir.join(format!("cut{suffix}"));
        let s = Store::open(&path).unwrap();
        s.create_profile("Ana", "#fff", None).unwrap();
        for suffix in ["-wal", "-shm"] {
            std::fs::copy(left(suffix), cut(suffix)).unwrap();
        }
        drop(s);
        std::fs::write(&path, "not a database any more".repeat(400)).unwrap();
        let error = Store::open(&path).err().unwrap().to_string();
        assert!(error.starts_with("storage_damaged: "), "{error}");

        for suffix in ["-wal", "-shm"] {
            std::fs::copy(cut(suffix), left(suffix)).unwrap();
        }
        std::fs::rename(&path, dir.join("old.db")).unwrap();
        let s = Store::open(&path).unwrap();
        assert_eq!(s.profiles().unwrap().len(), 1);
        s.create_profile("Bia", "#fff", None).unwrap();
        drop(s);
        let names = Store::open(&path).unwrap().profiles().unwrap();
        assert!(names.iter().all(|p| p.name != "Ana"));
        std::fs::remove_dir_all(dir).ok();
    }

    /// Only this database's own copies (`<name>.v<number>.bak`) make way for the new one.
    #[test]
    fn files_that_are_not_this_databases_copies_are_left_alone() {
        let dir = temp_dir("bystanders");
        let path = dir.join("t.db");
        at_version(&Connection::open(&path).unwrap(), 10);
        let bystanders = ["t.db.vold.bak", "t.db.v3.bak.tmp", "other.db.v3.bak"];
        for name in bystanders {
            std::fs::write(dir.join(name), b"not ours").unwrap();
        }
        std::fs::write(dir.join("t.db.v10.bak"), b"an earlier try").unwrap();
        Store::open(&path).unwrap();
        for name in bystanders {
            assert!(dir.join(name).exists(), "{name}");
        }
        let copy = std::fs::read(dir.join("t.db.v10.bak")).unwrap();
        assert!(
            copy.starts_with(b"SQLite format 3"),
            "the earlier try was replaced"
        );
        assert!(!dir.join("t.db.v10.bak.tmp").exists());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn two_copies_of_the_app_starting_at_once_migrate_once() {
        let dir = temp_dir("race");
        let path = dir.join("t.db");
        {
            let conn = Connection::open(&path).unwrap();
            conn.pragma_update(None, "journal_mode", "WAL").unwrap();
        }
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(4));
        let threads: Vec<_> = (0..4)
            .map(|_| {
                let (path, barrier) = (path.clone(), barrier.clone());
                std::thread::spawn(move || {
                    barrier.wait();
                    Store::open(&path).map(|_| ()).map_err(|e| e.to_string())
                })
            })
            .collect();
        for t in threads {
            t.join().unwrap().unwrap();
        }
        let s = Store::open(&path).unwrap();
        assert_eq!(s.profiles().unwrap().len(), 1);
        drop(s);
        std::fs::remove_dir_all(dir).ok();
    }

    /// A restore before v14 left two profiles at position 0; older versions made the oldest
    /// the main one. After the update it still is, whatever their uids.
    #[test]
    fn tied_profiles_keep_the_main_one_older_versions_showed() {
        let conn = Connection::open_in_memory().unwrap();
        at_version(&conn, 13);
        conn.execute_batch(
            "UPDATE profiles SET name = 'Ana', uid = 'ffff', dirty = 0 WHERE id = 1;
             INSERT INTO profiles (name, uid, position, created_at, updated_at, dirty)
             VALUES ('Bia', '0000', 0, 1, 1, 0), ('Caio', '5555', 1, 1, 1, 0);",
        )
        .unwrap();
        let s = Store::init(conn, None).unwrap();
        assert_eq!(s.main_profile_id().unwrap(), Some(1));
        let names: Vec<String> = s.profiles().unwrap().into_iter().map(|p| p.name).collect();
        assert_eq!(names, ["Ana", "Bia", "Caio"]);
        let dirty: i64 = s
            .conn
            .query_row("SELECT SUM(dirty) FROM profiles", [], |r| r.get(0))
            .unwrap();
        assert_eq!(dirty, 2, "the two that moved go up again");
    }

    /// An overflowed position on a synced device is still made readable.
    #[test]
    fn a_synced_overflowed_position_is_clamped() {
        let conn = Connection::open_in_memory().unwrap();
        at_version(&conn, 13);
        conn.execute_batch("UPDATE profiles SET in_cloud = 1, position = 9.3e18;")
            .unwrap();
        let s = Store::init(conn, None).unwrap();
        assert_eq!(s.profiles().unwrap()[0].position, 1000);
    }

    /// Up to v14 a device read the account's profiles without their PIN and kids mark, and its
    /// cursor moved past those rows: they are read again, or the marks would never get here.
    #[test]
    fn an_updated_device_reads_the_accounts_profiles_and_settings_again() {
        let conn = Connection::open_in_memory().unwrap();
        at_version(&conn, 14);
        conn.execute_batch(
            "INSERT INTO settings (key, value) VALUES
               ('sync.cursor.me.profiles', '2026-12-20T10:00:00+00:00'),
               ('sync.cursor.me.settings', '2026-12-20T10:00:00+00:00'),
               ('sync.cursor.me.library', '2026-12-20T10:00:00+00:00');",
        )
        .unwrap();
        let s = Store::init(conn, None).unwrap();
        let cursor = |table| s.setting(&crate::keys::cursor("me", table)).unwrap();
        for table in ["profiles", "settings"] {
            let again = cursor(table).expect("a cursor gone would join the account again");
            // Before any account existed, and still not the start, which means "never synced".
            assert!(
                again.as_str() < "2000-01-01" && again != crate::sync::EPOCH,
                "{table}: {again}"
            );
        }
        // Whole libraries are not fetched again for it.
        assert_eq!(cursor("library").unwrap(), "2026-12-20T10:00:00+00:00");
    }

    /// A synced household's order belongs to the account: local ids differ between devices.
    #[test]
    fn tied_profiles_of_a_synced_household_are_left_alone() {
        for setup in [
            "UPDATE profiles SET in_cloud = 1;",
            "INSERT INTO settings (key, value) VALUES ('account.owner', 'ffff');",
        ] {
            let conn = Connection::open_in_memory().unwrap();
            at_version(&conn, 13);
            conn.execute_batch(
                "UPDATE profiles SET name = 'Ana', uid = 'ffff', dirty = 0, updated_at = 5;
                 INSERT INTO profiles (name, uid, position, created_at, updated_at, dirty)
                 VALUES ('Bia', '0000', 0, 1, 5, 0);",
            )
            .unwrap();
            conn.execute_batch(setup).unwrap();
            let s = Store::init(conn, None).unwrap();
            let rows: Vec<(i64, i64, i64)> = s
                .conn
                .prepare("SELECT position, updated_at, dirty FROM profiles ORDER BY id")
                .unwrap()
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                .unwrap()
                .collect::<rusqlite::Result<_>>()
                .unwrap();
            assert_eq!(rows, [(0, 5, 0), (0, 5, 0)], "{setup}");
        }
    }

    #[test]
    fn untied_profiles_are_left_alone() {
        let conn = Connection::open_in_memory().unwrap();
        at_version(&conn, 13);
        conn.execute_batch(
            "UPDATE profiles SET dirty = 0, position = 4;
             INSERT INTO profiles (name, position, created_at, updated_at, dirty)
             VALUES ('Bia', 2, 1, 7, 0);",
        )
        .unwrap();
        let s = Store::init(conn, None).unwrap();
        let rows: Vec<(i64, i64, i64)> = s
            .conn
            .prepare("SELECT position, updated_at, dirty FROM profiles ORDER BY id")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(rows[1], (2, 7, 0));
        assert_eq!((rows[0].0, rows[0].2), (4, 0));
    }

    /// Dates an older version pushed past the largest integer were stored as decimals.
    #[test]
    fn overflowed_dates_and_positions_are_repaired() {
        let conn = Connection::open_in_memory().unwrap();
        at_version(&conn, 13);
        conn.execute_batch(
            "UPDATE profiles SET position = 9.3e18, updated_at = 9.3e18;
             INSERT INTO library (profile_id, meta_id, meta_type, name, added_at, updated_at)
             VALUES (1, 'tt1', 'movie', 'One', 9.3e18, 9.3e18);",
        )
        .unwrap();
        let s = Store::init(conn, None).unwrap();
        let (pos, at): (i64, i64) = s
            .conn
            .query_row("SELECT position, updated_at FROM profiles", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        assert_eq!((pos, at), (0, LATEST));
        let (added, updated): (i64, i64) = s
            .conn
            .query_row("SELECT added_at, updated_at FROM library", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        assert_eq!((added, updated), (LATEST, LATEST));
        assert_eq!(s.library(P).unwrap().len(), 1);
    }

    /// Every table whose rows sync, with its dates.
    const DATES: [(&str, &str); 12] = [
        ("profiles", "created_at"),
        ("profiles", "updated_at"),
        ("library", "added_at"),
        ("library", "updated_at"),
        ("progress", "updated_at"),
        ("watched", "marked_at"),
        ("lists", "updated_at"),
        ("list_items", "added_at"),
        ("list_items", "updated_at"),
        ("tombstones", "deleted_at"),
        ("addons", "updated_at"),
        ("settings", "updated_at"),
    ];

    /// Up to v20 a date was saved as it came. The ones out of range are brought inside the
    /// range new ones arrive in, and the rows go on being read and changed; the others stay.
    #[test]
    fn dates_saved_out_of_range_are_brought_inside_it() {
        // (as saved, as it is after the update)
        for (saved, kept) in [
            ("9223372036854775807", i64::MAX / 2),
            ("9.3e18", i64::MAX / 2),
            ("-5", 0),
            ("1766000000", 1_766_000_000),
            // Milliseconds sent as seconds: the server holds that date too.
            ("1766000000000", 1_766_000_000_000),
        ] {
            let conn = Connection::open_in_memory().unwrap();
            at_version(&conn, 20);
            conn.execute_batch(
                "INSERT INTO library (profile_id, meta_id, meta_type, name, added_at, updated_at, dirty)
                 VALUES (1, 'tt1', 'movie', 'One', 1, 1, 0);
                 INSERT INTO progress (profile_id, video_id, meta_id, meta_type, name,
                                       position_secs, duration_secs, updated_at, dirty)
                 VALUES (1, 'tt1', 'tt1', 'movie', 'One', 60, 6000, 1, 0);
                 INSERT INTO watched (profile_id, item_id, meta_id, meta_type, name, marked_at, dirty)
                 VALUES (1, 'tt2', 'tt2', 'movie', 'Two', 1, 0);
                 INSERT INTO lists (profile_id, uid, name, updated_at, dirty)
                 VALUES (1, 'l', 'List', 1, 0);
                 INSERT INTO list_items (profile_id, list_uid, meta_id, meta_type, name,
                                         added_at, updated_at, dirty)
                 VALUES (1, 'l', 'tt1', 'movie', 'One', 1, 1, 0);
                 INSERT INTO tombstones (profile_id, kind, item_key, deleted_at, dirty)
                 VALUES (1, 'library', 'tt3', 1, 0);
                 INSERT INTO addons (transport_url, position, manifest, updated_at, dirty)
                 VALUES ('https://a/manifest.json', 0, '{\"id\":\"a\",\"name\":\"A\"}', 1, 0);
                 INSERT INTO settings (key, value, updated_at) VALUES ('account.owner', 'x', 1);
                 UPDATE profiles SET dirty = 0;",
            )
            .unwrap();
            for (table, column) in DATES {
                conn.execute(&format!("UPDATE {table} SET {column} = {saved}"), [])
                    .unwrap();
            }
            let s = Store::init(conn, None).unwrap();
            for (table, column) in DATES {
                let at: i64 = s
                    .conn
                    .query_row(&format!("SELECT {column} FROM {table}"), [], |r| r.get(0))
                    .unwrap_or_else(|e| panic!("{table}.{column} = {saved}: {e}"));
                assert_eq!(at, kept, "{table}.{column} = {saved}");
            }
            assert!(!s.has_unsent().unwrap(), "{saved}: nothing to send for it");

            // The next change to each still fits, and is newer than what it replaces.
            let mut p = s.progress(P, "tt1").unwrap().unwrap();
            p.updated_at = 0;
            s.save_progress(P, &p).unwrap();
            assert!(s.progress(P, "tt1").unwrap().unwrap().updated_at > kept);
            s.add_to_library(P, "tt3", "movie", "Three", None).unwrap();
            s.remove_from_library(P, "tt3").unwrap();
            s.remove_from_library(P, "tt1").unwrap();
            let out = s.outbox().unwrap();
            assert!(out.library.iter().all(|r| r.deleted && r.updated_at > kept));
            assert_eq!(out.library.len(), 2, "{saved}");
        }
    }

    const LATEST: i64 = 253_402_300_799;

    /// Up to v21 one `player` object served every profile of the device.
    #[test]
    fn each_profile_starts_with_what_the_device_used() {
        let open = |player: Option<&str>| {
            let conn = Connection::open_in_memory().unwrap();
            at_version(&conn, 21);
            conn.execute_batch(
                "INSERT INTO profiles (name, position, created_at, updated_at)
                 VALUES ('Ana', 1, 1, 1);
                 UPDATE profiles SET dirty = 0;",
            )
            .unwrap();
            if let Some(player) = player {
                conn.execute(
                    "INSERT INTO settings (key, value) VALUES ('player', ?1)",
                    [player],
                )
                .unwrap();
            }
            Store::init(conn, None).unwrap()
        };
        let mine = |s: &Store| {
            let all: Vec<String> = s
                .profiles()
                .unwrap()
                .iter()
                .map(|p| serde_json::to_string(&s.profile_prefs(p.id).unwrap()).unwrap())
                .collect();
            assert_eq!(all[0], all[1], "the same for everyone here");
            all[0].clone()
        };

        let s = open(Some(
            r##"{"audioLangs":"pt","autoNext":false,"hwdec":false,"subBold":true,
                "subColor":"#ffffff","subLangs":"","subPos":100,"subScale":1.5,
                "subStyle":"box","subsOff":false,"volume":60}"##,
        ));
        assert_eq!(
            mine(&s),
            r#"{"audioLangs":"pt","autoNext":false,"subBold":true,"subScale":1.5,"subStyle":"box"}"#
        );
        assert_eq!(
            s.setting(crate::keys::PLAYER).unwrap().as_deref(),
            Some(r#"{"hwdec":false,"volume":60}"#)
        );
        // They wait to go to the account, and lose to whatever it already has.
        let waiting = s.outbox().unwrap().settings;
        assert_eq!(waiting.len(), 2);
        assert!(waiting.iter().all(|r| r.updated_at == 1));

        // Nothing chosen, nothing saved: only defaults, no object, or one nobody can read.
        for player in [
            None,
            Some("{"),
            Some("[]"),
            Some("7"),
            Some("{}"),
            Some(r##"{"autoNext":true,"subColor":"#FFFFFF","subPos":100,"subScale":1}"##),
            Some(r#"{"subScale":"big","subsOff":1,"audioLangs":null}"#),
        ] {
            let s = open(player);
            assert_eq!(mine(&s), "{}", "{player:?}");
            assert!(s.outbox().unwrap().settings.is_empty(), "{player:?}");
        }
    }
}
