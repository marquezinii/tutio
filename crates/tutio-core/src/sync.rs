//! Optional cloud sync (Supabase: GoTrue auth + PostgREST), local-first.
//!
//! One sync cycle:
//! 1. **Pull** every table's rows whose server `synced_at` is past our cursor and apply
//!    them when they are at least as new as the local row (last-writer-wins on
//!    `updated_at`). Remote deletions arrive as rows with `deleted = true`.
//! 2. **Push** rows marked `dirty` locally (plus deletion tombstones) as batched upserts.
//! 3. Clear `dirty` only on rows that did not change while the push was in flight.
//!
//! Stream links (which can carry personal tokens) never leave the device.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;

use crate::error::{Error, Result};
use crate::store::{MAX_PROFILES, Store};

const PAGE: usize = 1000;

/// How long deletion markers are kept, here and on the server.
const TOMBSTONE_DAYS: i64 = 180;
/// Pulls re-read this many seconds before the saved cursor: a server transaction that began
/// earlier can commit after a later one was already pulled. Re-reads are recognised as repeats.
const OVERLAP_SECS: i64 = 120;

/// UTC timestamp `secs` in the RFC 3339 form PostgREST accepts.
fn iso_from_secs(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    // Civil from days (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}+00:00",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or_default()
}

/// Where the sync backend lives (the project URL and its public "anon"/publishable key).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Cloud {
    pub url: String,
    pub anon_key: String,
}

/// A signed-in account. Stored locally so the app stays signed in across launches.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub access_token: String,
    pub refresh_token: String,
    /// Unix seconds.
    pub expires_at: i64,
    pub user_id: String,
    pub email: String,
}

impl Session {
    pub fn needs_refresh(&self) -> bool {
        self.expires_at - now() < 120
    }
}

#[derive(Debug, Clone, Copy, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SyncReport {
    pub pulled: usize,
    pub pushed: usize,
}

/// What the desktop shell must do with add-ons after a pull (installing needs the network
/// and the add-on client, which live outside the store).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AddonChanges {
    pub install: Vec<String>,
}

// ---- wire rows -------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ProfileRow {
    pub uid: String,
    pub name: String,
    pub color: String,
    pub avatar: Option<String>,
    pub position: i64,
    pub updated_at: i64,
    pub deleted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LibraryRow {
    pub profile_uid: String,
    pub meta_id: String,
    pub meta_type: String,
    pub name: String,
    pub poster: Option<String>,
    pub added_at: i64,
    pub updated_at: i64,
    pub deleted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ProgressRow {
    pub profile_uid: String,
    pub video_id: String,
    pub meta_id: String,
    pub meta_type: String,
    pub name: String,
    pub poster: Option<String>,
    pub background: Option<String>,
    pub position_secs: f64,
    pub duration_secs: f64,
    pub updated_at: i64,
    pub deleted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WatchedRow {
    pub profile_uid: String,
    pub item_id: String,
    pub meta_id: String,
    pub meta_type: String,
    pub name: String,
    pub marked_at: i64,
    pub updated_at: i64,
    pub deleted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AddonRow {
    pub transport_url: String,
    pub position: i64,
    pub enabled: bool,
    pub updated_at: i64,
    pub deleted: bool,
}

/// Settings under this prefix belong to the account and sync; all others stay on the device.
pub const ACCOUNT_PREFIX: &str = "account.";

/// The profile (uid) that manages the family's add-ons, synced so every device agrees.
pub const OWNER_KEY: &str = "account.owner";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SettingRow {
    pub key: String,
    pub value: String,
    pub updated_at: i64,
}

/// Everything waiting to be pushed.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Outbox {
    pub profiles: Vec<ProfileRow>,
    pub library: Vec<LibraryRow>,
    pub progress: Vec<ProgressRow>,
    pub watched: Vec<WatchedRow>,
    pub addons: Vec<AddonRow>,
    pub settings: Vec<SettingRow>,
}

impl Outbox {
    pub fn len(&self) -> usize {
        self.profiles.len()
            + self.library.len()
            + self.progress.len()
            + self.watched.len()
            + self.addons.len()
            + self.settings.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

// ---- store side ------------------------------------------------------------------

/// Cut `s` to at most `max` characters (the server counts characters, not bytes).
fn clip(s: &mut String, max: usize) {
    if let Some((i, _)) = s.char_indices().nth(max) {
        s.truncate(i);
    }
}

fn fits(s: &str, max: usize) -> bool {
    s.chars().count() <= max
}

/// Keep every row within the server's column limits (supabase/migrations). One row the
/// server rejects fails its whole batch, so the table would never sync again. Texts are
/// shortened, links too long to be useful are dropped, and rows whose key itself is too long
/// stay on this device only.
fn fit_for_cloud(out: &mut Outbox) {
    let link = |l: &mut Option<String>| {
        if l.as_deref().is_some_and(|v| !fits(v, 1000)) {
            *l = None;
        }
    };
    let amount = |v: f64| if v.is_finite() && v > 0.0 { v } else { 0.0 };
    out.profiles
        .retain(|p| !p.uid.is_empty() && fits(&p.uid, 64));
    for p in &mut out.profiles {
        clip(&mut p.name, 48);
        if p.name.trim().is_empty() {
            p.name = "-".into();
        }
        if !fits(&p.color, 16) {
            p.color = "#8CA0C8".into();
        }
        if p.avatar.as_deref().is_some_and(|a| !fits(a, 32)) {
            p.avatar = None;
        }
    }
    out.library.retain(|r| fits(&r.meta_id, 200));
    for r in &mut out.library {
        clip(&mut r.meta_type, 32);
        clip(&mut r.name, 300);
        link(&mut r.poster);
    }
    out.progress
        .retain(|r| fits(&r.video_id, 200) && fits(&r.meta_id, 200));
    for r in &mut out.progress {
        clip(&mut r.meta_type, 32);
        clip(&mut r.name, 300);
        link(&mut r.poster);
        link(&mut r.background);
        r.position_secs = amount(r.position_secs);
        r.duration_secs = amount(r.duration_secs);
    }
    out.watched
        .retain(|r| fits(&r.item_id, 200) && fits(&r.meta_id, 200));
    for r in &mut out.watched {
        clip(&mut r.meta_type, 32);
        clip(&mut r.name, 300);
    }
    out.addons.retain(|a| fits(&a.transport_url, 2000));
    out.settings
        .retain(|s| fits(&s.key, 64) && fits(&s.value, 8000));
}

impl Store {
    #[cfg(test)]
    fn uid_of(&self, profile_id: i64) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row(
                "SELECT uid FROM profiles WHERE id = ?1",
                [profile_id],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// When this device deleted `key`, if it did (a pulled row older than that stays deleted).
    fn stone_at(&self, profile: i64, kind: &str, key: &str) -> Result<Option<i64>> {
        Ok(self.conn.prepare_cached("SELECT deleted_at FROM tombstones WHERE profile_id = ?1 AND kind = ?2 AND item_key = ?3")?.query_row(params![profile, kind, key],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// A pulled row is news only if it is newer than what we hold. Ties follow the server
    /// (supabase/migrations: deletions win, otherwise the copy the server kept): a tie with a
    /// local change still to send keeps ours, which the server then settles; otherwise the
    /// server's copy is taken. Repeats of our own rows (pulls overlap on purpose) write
    /// nothing: the apply statements only touch rows whose content differs.
    fn is_news(local: Option<(i64, bool)>, stone: Option<i64>, row_at: i64, deleted: bool) -> bool {
        if stone.is_some_and(|at| at > row_at || (at == row_at && !deleted)) {
            return false;
        }
        match local {
            Some((at, dirty)) => at < row_at || (at == row_at && (deleted || !dirty)),
            None => !deleted,
        }
    }

    /// Tombstones whose item exists again (re-added here, or a newer copy pulled) must never
    /// be pushed next to the live row: Postgres rejects an upsert touching one key twice.
    fn prune_shadowed_tombstones(&self) -> Result<()> {
        self.conn.execute_batch(
            "DELETE FROM tombstones WHERE kind = 'addon'
               AND item_key IN (SELECT transport_url FROM addons);
             DELETE FROM tombstones WHERE kind = 'profile'
               AND item_key IN (SELECT uid FROM profiles);
             DELETE FROM tombstones WHERE kind = 'library' AND EXISTS (SELECT 1 FROM library l
               WHERE l.profile_id = tombstones.profile_id AND l.meta_id = tombstones.item_key);
             DELETE FROM tombstones WHERE kind = 'progress' AND EXISTS (SELECT 1 FROM progress p
               WHERE p.profile_id = tombstones.profile_id AND p.video_id = tombstones.item_key);
             DELETE FROM tombstones WHERE kind = 'watched' AND EXISTS (SELECT 1 FROM watched w
               WHERE w.profile_id = tombstones.profile_id AND w.item_id = tombstones.item_key);",
        )?;
        Ok(())
    }

    fn id_of(&self, uid: &str) -> Result<Option<i64>> {
        Ok(self
            .conn
            .prepare_cached("SELECT id FROM profiles WHERE uid = ?1")?
            .query_row([uid], |r| r.get(0))
            .optional()?)
    }

    /// Collect every locally changed row and deletion tombstone.
    pub fn outbox(&self) -> Result<Outbox> {
        self.prune_shadowed_tombstones()?;
        let mut out = Outbox::default();
        let uids: HashMap<i64, String> = {
            let mut stmt = self.conn.prepare("SELECT id, uid FROM profiles")?;
            stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<rusqlite::Result<_>>()?
        };

        // The account takes at most MAX_PROFILES live profiles: profiles it doesn't have yet go
        // up only while there is room (first sign-in of a device with its own profiles). The
        // others, and their history, wait on this device instead of failing every push.
        let in_cloud: usize = self
            .conn
            .prepare_cached("SELECT COUNT(*) FROM profiles WHERE in_cloud = 1")?
            .query_row([], |r| r.get::<_, i64>(0))? as usize;
        let mut room = MAX_PROFILES.saturating_sub(in_cloud);
        let mut held_back: Vec<String> = Vec::new();
        let mut stmt = self.conn.prepare(
            "SELECT uid, name, color, avatar, position, updated_at, in_cloud FROM profiles
             WHERE dirty = 1 ORDER BY position, id",
        )?;
        let rows: Vec<(ProfileRow, bool)> = stmt
            .query_map([], |r| {
                Ok((
                    ProfileRow {
                        uid: r.get(0)?,
                        name: r.get(1)?,
                        color: r.get(2)?,
                        avatar: r.get(3)?,
                        position: r.get(4)?,
                        updated_at: r.get(5)?,
                        deleted: false,
                    },
                    r.get(6)?,
                ))
            })?
            .collect::<rusqlite::Result<_>>()?;
        for (row, known) in rows {
            if known || room > 0 {
                room -= usize::from(!known);
                out.profiles.push(row);
            } else {
                held_back.push(row.uid);
            }
        }

        let mut stmt = self.conn.prepare(
            "SELECT profile_id, meta_id, meta_type, name, poster, added_at, updated_at
             FROM library WHERE dirty = 1",
        )?;
        let rows: Vec<(i64, LibraryRow)> = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    LibraryRow {
                        profile_uid: String::new(),
                        meta_id: r.get(1)?,
                        meta_type: r.get(2)?,
                        name: r.get(3)?,
                        poster: r.get(4)?,
                        added_at: r.get(5)?,
                        updated_at: r.get(6)?,
                        deleted: false,
                    },
                ))
            })?
            .collect::<rusqlite::Result<_>>()?;
        out.library = rows
            .into_iter()
            .filter_map(|(pid, mut row)| {
                uids.get(&pid).map(|u| {
                    row.profile_uid = u.clone();
                    row
                })
            })
            .collect();

        let mut stmt = self.conn.prepare(
            "SELECT profile_id, video_id, meta_id, meta_type, name, poster, background,
                    position_secs, duration_secs, updated_at
             FROM progress WHERE dirty = 1",
        )?;
        let rows: Vec<(i64, ProgressRow)> = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    ProgressRow {
                        profile_uid: String::new(),
                        video_id: r.get(1)?,
                        meta_id: r.get(2)?,
                        meta_type: r.get(3)?,
                        name: r.get(4)?,
                        poster: r.get(5)?,
                        background: r.get(6)?,
                        position_secs: r.get(7)?,
                        duration_secs: r.get(8)?,
                        updated_at: r.get(9)?,
                        deleted: false,
                    },
                ))
            })?
            .collect::<rusqlite::Result<_>>()?;
        out.progress = rows
            .into_iter()
            .filter_map(|(pid, mut row)| {
                uids.get(&pid).map(|u| {
                    row.profile_uid = u.clone();
                    row
                })
            })
            .collect();

        let mut stmt = self.conn.prepare(
            "SELECT profile_id, item_id, meta_id, meta_type, name, marked_at FROM watched WHERE dirty = 1",
        )?;
        let rows: Vec<(i64, WatchedRow)> = stmt
            .query_map([], |r| {
                let marked: i64 = r.get(5)?;
                Ok((
                    r.get::<_, i64>(0)?,
                    WatchedRow {
                        profile_uid: String::new(),
                        item_id: r.get(1)?,
                        meta_id: r.get(2)?,
                        meta_type: r.get(3)?,
                        name: r.get(4)?,
                        marked_at: marked,
                        updated_at: marked,
                        deleted: false,
                    },
                ))
            })?
            .collect::<rusqlite::Result<_>>()?;
        out.watched = rows
            .into_iter()
            .filter_map(|(pid, mut row)| {
                uids.get(&pid).map(|u| {
                    row.profile_uid = u.clone();
                    row
                })
            })
            .collect();

        let mut stmt = self.conn.prepare(
            "SELECT transport_url, position, enabled, updated_at FROM addons WHERE dirty = 1",
        )?;
        out.addons = stmt
            .query_map([], |r| {
                Ok(AddonRow {
                    transport_url: r.get(0)?,
                    position: r.get(1)?,
                    enabled: r.get(2)?,
                    updated_at: r.get(3)?,
                    deleted: false,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;

        // Deletions become rows with `deleted = true` (other columns are placeholders).
        let mut stmt = self.conn.prepare(
            "SELECT profile_id, kind, item_key, deleted_at FROM tombstones WHERE dirty = 1",
        )?;
        let stones: Vec<(i64, String, String, i64)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for (pid, kind, key, at) in stones {
            let uid = uids.get(&pid).cloned();
            match (kind.as_str(), uid) {
                ("profile", _) => out.profiles.push(ProfileRow {
                    uid: key,
                    name: "-".into(),
                    color: "#000000".into(),
                    avatar: None,
                    position: 0,
                    updated_at: at,
                    deleted: true,
                }),
                ("addon", _) => out.addons.push(AddonRow {
                    transport_url: key,
                    position: 0,
                    enabled: false,
                    updated_at: at,
                    deleted: true,
                }),
                ("library", Some(u)) => out.library.push(LibraryRow {
                    profile_uid: u,
                    meta_id: key,
                    meta_type: String::new(),
                    name: String::new(),
                    poster: None,
                    added_at: 0,
                    updated_at: at,
                    deleted: true,
                }),
                ("progress", Some(u)) => out.progress.push(ProgressRow {
                    profile_uid: u,
                    meta_id: String::new(),
                    video_id: key,
                    meta_type: String::new(),
                    name: String::new(),
                    poster: None,
                    background: None,
                    position_secs: 0.0,
                    duration_secs: 0.0,
                    updated_at: at,
                    deleted: true,
                }),
                ("watched", Some(u)) => out.watched.push(WatchedRow {
                    profile_uid: u,
                    item_id: key,
                    meta_id: String::new(),
                    meta_type: String::new(),
                    name: String::new(),
                    marked_at: 0,
                    updated_at: at,
                    deleted: true,
                }),
                _ => {}
            }
        }
        let mut stmt = self.conn.prepare(
            "SELECT key, value, updated_at FROM settings WHERE dirty = 1 AND key LIKE 'account.%'",
        )?;
        out.settings = stmt
            .query_map([], |r| {
                Ok(SettingRow {
                    key: r.get(0)?,
                    value: r.get(1)?,
                    updated_at: r.get(2)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        out.library.retain(|r| !held_back.contains(&r.profile_uid));
        out.progress.retain(|r| !held_back.contains(&r.profile_uid));
        out.watched.retain(|r| !held_back.contains(&r.profile_uid));
        fit_for_cloud(&mut out);
        Ok(out)
    }

    /// Clear `dirty` on pushed rows that still hold the pushed version.
    pub fn mark_pushed(&self, out: &Outbox) -> Result<()> {
        let c = &self.conn;
        for st in &out.settings {
            c.execute(
                "UPDATE settings SET dirty = 0 WHERE key = ?1 AND updated_at = ?2",
                params![st.key, st.updated_at],
            )?;
        }
        for p in &out.profiles {
            if p.deleted {
                c.execute(
                    "UPDATE tombstones SET dirty = 0 WHERE profile_id = 0 AND kind = 'profile'
                     AND item_key = ?1 AND deleted_at = ?2",
                    params![p.uid, p.updated_at],
                )?;
            } else {
                c.execute("UPDATE profiles SET in_cloud = 1 WHERE uid = ?1", [&p.uid])?;
                c.execute(
                    "UPDATE profiles SET dirty = 0 WHERE uid = ?1 AND updated_at = ?2",
                    params![p.uid, p.updated_at],
                )?;
            }
        }
        for a in &out.addons {
            if a.deleted {
                c.execute(
                    "UPDATE tombstones SET dirty = 0 WHERE profile_id = 0 AND kind = 'addon'
                     AND item_key = ?1 AND deleted_at = ?2",
                    params![a.transport_url, a.updated_at],
                )?;
            } else {
                c.execute(
                    "UPDATE addons SET dirty = 0 WHERE transport_url = ?1 AND updated_at = ?2",
                    params![a.transport_url, a.updated_at],
                )?;
            }
        }
        let clear_stone = |pid: i64, kind: &str, key: &str, at: i64| -> Result<()> {
            c.execute(
                "UPDATE tombstones SET dirty = 0 WHERE profile_id = ?1 AND kind = ?2
                 AND item_key = ?3 AND deleted_at = ?4",
                params![pid, kind, key, at],
            )?;
            Ok(())
        };
        for r in &out.library {
            let Some(pid) = self.id_of(&r.profile_uid)? else {
                continue;
            };
            if r.deleted {
                clear_stone(pid, "library", &r.meta_id, r.updated_at)?;
            } else {
                c.execute(
                    "UPDATE library SET dirty = 0 WHERE profile_id = ?1 AND meta_id = ?2 AND updated_at = ?3",
                    params![pid, r.meta_id, r.updated_at],
                )?;
            }
        }
        for r in &out.progress {
            let Some(pid) = self.id_of(&r.profile_uid)? else {
                continue;
            };
            if r.deleted {
                clear_stone(pid, "progress", &r.video_id, r.updated_at)?;
            } else {
                c.execute(
                    "UPDATE progress SET dirty = 0 WHERE profile_id = ?1 AND video_id = ?2 AND updated_at = ?3",
                    params![pid, r.video_id, r.updated_at],
                )?;
            }
        }
        for r in &out.watched {
            let Some(pid) = self.id_of(&r.profile_uid)? else {
                continue;
            };
            if r.deleted {
                clear_stone(pid, "watched", &r.item_id, r.updated_at)?;
            } else {
                c.execute(
                    "UPDATE watched SET dirty = 0 WHERE profile_id = ?1 AND item_id = ?2 AND marked_at = ?3",
                    params![pid, r.item_id, r.marked_at],
                )?;
            }
        }
        Ok(())
    }

    /// Apply pulled profiles. Unknown profiles are created (up to the limit).
    pub fn apply_profiles(&self, rows: &[ProfileRow]) -> Result<usize> {
        let mut n = 0;
        // New and changed profiles first: a deletion of this device's only profile can then
        // see the profiles that replace it in the same pull.
        let ordered = rows
            .iter()
            .filter(|r| !r.deleted)
            .chain(rows.iter().filter(|r| r.deleted));
        for r in ordered {
            let local: Option<(i64, i64, bool)> = self
                .conn
                .prepare_cached("SELECT id, updated_at, dirty FROM profiles WHERE uid = ?1")?
                .query_row([&r.uid], |q| Ok((q.get(0)?, q.get(1)?, q.get(2)?)))
                .optional()?;
            let stone = self.stone_at(0, "profile", &r.uid)?;
            let local_at = local.map(|(_, at, dirty)| (at, dirty));
            if !Self::is_news(local_at, stone, r.updated_at, r.deleted) {
                continue;
            }
            match (local.map(|(id, ..)| (id, ())), r.deleted) {
                (Some((id, _)), true) => {
                    if self.profiles()?.len() <= 1 {
                        // A device can't be left without profiles: this one stays, and goes
                        // back to the account dated after the deletion, so both agree again.
                        self.conn
                            .prepare_cached(
                                "UPDATE profiles SET updated_at = ?2, dirty = 1 WHERE id = ?1",
                            )?
                            .execute(params![id, r.updated_at + 1])?;
                    } else {
                        for table in ["library", "progress", "watched", "tombstones"] {
                            self.conn.execute(
                                &format!("DELETE FROM {table} WHERE profile_id = ?1"),
                                [id],
                            )?;
                        }
                        self.conn
                            .execute("DELETE FROM profiles WHERE id = ?1", [id])?;
                        n += 1;
                    }
                }
                (Some((id, _)), false) => {
                    n += self
                        .conn
                        .prepare_cached(
                            "UPDATE profiles SET name = ?2, color = ?3, avatar = ?4, position = ?5,
                                updated_at = ?6, dirty = 0, in_cloud = 1
                         WHERE id = ?1 AND NOT (name IS ?2 AND color IS ?3 AND avatar IS ?4
                           AND position IS ?5 AND updated_at IS ?6 AND dirty = 0)",
                        )?
                        .execute(params![
                            id,
                            r.name,
                            r.color,
                            r.avatar,
                            r.position,
                            r.updated_at
                        ])?;
                }
                // The account's profiles always arrive, even past the cap on a device that had
                // its own: same-name ones merge right after, the rest wait (see `outbox`).
                (None, false) => {
                    self.conn.prepare_cached("INSERT INTO profiles (uid, name, color, avatar, position, created_at, updated_at, dirty, in_cloud)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6, 0, 1)")?.execute(params![r.uid, r.name, r.color, r.avatar, r.position, r.updated_at],
                    )?;
                    n += 1;
                }
                _ => {}
            }
        }
        Ok(n)
    }

    pub fn apply_library(&self, rows: &[LibraryRow]) -> Result<usize> {
        let mut n = 0;
        for r in rows {
            let Some(pid) = self.id_of(&r.profile_uid)? else {
                continue;
            };
            let local: Option<(i64, bool)> = self
                .conn
                .prepare_cached(
                    "SELECT updated_at, dirty FROM library WHERE profile_id = ?1 AND meta_id = ?2",
                )?
                .query_row(params![pid, r.meta_id], |q| Ok((q.get(0)?, q.get(1)?)))
                .optional()?;
            let stone = self.stone_at(pid, "library", &r.meta_id)?;
            if !Self::is_news(local, stone, r.updated_at, r.deleted) {
                continue;
            }
            if r.deleted {
                n += self
                    .conn
                    .prepare_cached("DELETE FROM library WHERE profile_id = ?1 AND meta_id = ?2")?
                    .execute(params![pid, r.meta_id])?;
            } else {
                n += self.conn.prepare_cached("INSERT INTO library (profile_id, meta_id, meta_type, name, poster, added_at, updated_at, dirty)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0)
                     ON CONFLICT(profile_id, meta_id) DO UPDATE SET meta_type = excluded.meta_type,
                       name = excluded.name, poster = excluded.poster, added_at = excluded.added_at,
                       updated_at = excluded.updated_at, dirty = 0
                     WHERE NOT (library.meta_type IS excluded.meta_type AND library.name IS excluded.name
                       AND library.poster IS excluded.poster AND library.added_at IS excluded.added_at
                       AND library.updated_at IS excluded.updated_at AND library.dirty = 0)")?.execute(params![pid, r.meta_id, r.meta_type, r.name, r.poster, r.added_at, r.updated_at],
                )?;
            }
        }
        Ok(n)
    }

    pub fn apply_progress(&self, rows: &[ProgressRow]) -> Result<usize> {
        let mut n = 0;
        for r in rows {
            let Some(pid) = self.id_of(&r.profile_uid)? else {
                continue;
            };
            let local: Option<(i64, bool)> = self.conn.prepare_cached("SELECT updated_at, dirty FROM progress WHERE profile_id = ?1 AND video_id = ?2")?.query_row(params![pid, r.video_id],
                    |q| Ok((q.get(0)?, q.get(1)?)),
                )
                .optional()?;
            let stone = self.stone_at(pid, "progress", &r.video_id)?;
            if !Self::is_news(local, stone, r.updated_at, r.deleted) {
                continue;
            }
            if r.deleted {
                n += self
                    .conn
                    .prepare_cached("DELETE FROM progress WHERE profile_id = ?1 AND video_id = ?2")?
                    .execute(params![pid, r.video_id])?;
            } else {
                // The local stream link (if any) is kept: it never travels.
                n += self.conn.prepare_cached("INSERT INTO progress (profile_id, video_id, meta_id, meta_type, name, poster, background,
                                           position_secs, duration_secs, updated_at, dirty)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 0)
                     ON CONFLICT(profile_id, video_id) DO UPDATE SET meta_id = excluded.meta_id,
                       meta_type = excluded.meta_type, name = excluded.name, poster = excluded.poster,
                       background = excluded.background, position_secs = excluded.position_secs,
                       duration_secs = excluded.duration_secs, updated_at = excluded.updated_at, dirty = 0
                     WHERE NOT (progress.meta_id IS excluded.meta_id AND progress.meta_type IS excluded.meta_type
                       AND progress.name IS excluded.name AND progress.poster IS excluded.poster
                       AND progress.background IS excluded.background
                       AND progress.position_secs IS excluded.position_secs
                       AND progress.duration_secs IS excluded.duration_secs
                       AND progress.updated_at IS excluded.updated_at AND progress.dirty = 0)")?.execute(params![
                        pid,
                        r.video_id,
                        r.meta_id,
                        r.meta_type,
                        r.name,
                        r.poster,
                        r.background,
                        r.position_secs,
                        r.duration_secs,
                        r.updated_at
                    ],
                )?;
            }
        }
        Ok(n)
    }

    pub fn apply_watched(&self, rows: &[WatchedRow]) -> Result<usize> {
        let mut n = 0;
        for r in rows {
            let Some(pid) = self.id_of(&r.profile_uid)? else {
                continue;
            };
            let local: Option<(i64, bool)> = self
                .conn
                .prepare_cached(
                    "SELECT marked_at, dirty FROM watched WHERE profile_id = ?1 AND item_id = ?2",
                )?
                .query_row(params![pid, r.item_id], |q| Ok((q.get(0)?, q.get(1)?)))
                .optional()?;
            let stone = self.stone_at(pid, "watched", &r.item_id)?;
            if !Self::is_news(local, stone, r.updated_at, r.deleted) {
                continue;
            }
            if r.deleted {
                n += self
                    .conn
                    .prepare_cached("DELETE FROM watched WHERE profile_id = ?1 AND item_id = ?2")?
                    .execute(params![pid, r.item_id])?;
            } else {
                n += self.conn.prepare_cached("INSERT INTO watched (profile_id, item_id, meta_id, meta_type, name, marked_at, dirty)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0)
                     ON CONFLICT(profile_id, item_id) DO UPDATE SET marked_at = excluded.marked_at, dirty = 0
                     WHERE NOT (watched.marked_at IS excluded.marked_at AND watched.dirty = 0)")?.execute(params![pid, r.item_id, r.meta_id, r.meta_type, r.name, r.marked_at],
                )?;
            }
        }
        Ok(n)
    }

    /// Apply add-on order/toggles and removals; returns URLs that must be installed.
    pub fn apply_addons(&self, rows: &[AddonRow]) -> Result<AddonChanges> {
        let mut changes = AddonChanges::default();
        for r in &normalised_addons(rows) {
            let local: Option<(i64, bool)> = self
                .conn
                .prepare_cached("SELECT updated_at, dirty FROM addons WHERE transport_url = ?1")?
                .query_row([&r.transport_url], |q| Ok((q.get(0)?, q.get(1)?)))
                .optional()?;
            let stone = self.stone_at(0, "addon", &r.transport_url)?;
            if !Self::is_news(local, stone, r.updated_at, r.deleted) {
                continue;
            }
            match local {
                Some(_) if r.deleted => {
                    self.conn
                        .prepare_cached("DELETE FROM addons WHERE transport_url = ?1")?
                        .execute([&r.transport_url])?;
                }
                Some(_) => {
                    self.conn.prepare_cached("UPDATE addons SET position = ?2, enabled = ?3, updated_at = ?4, dirty = 0
                         WHERE transport_url = ?1 AND NOT (position IS ?2 AND enabled IS ?3
                           AND updated_at IS ?4 AND dirty = 0)")?.execute(params![r.transport_url, r.position, r.enabled, r.updated_at],
                    )?;
                }
                None if !r.deleted && !changes.install.contains(&r.transport_url) => {
                    changes.install.push(r.transport_url.clone())
                }
                None => {}
            }
        }
        Ok(changes)
    }

    /// Apply account settings from the cloud (newest wins). Ties follow the server, as for
    /// the other tables (see `is_news`): two devices setting the family lock in the same
    /// second end up with the value the server kept, unless ours is still to be sent.
    pub fn apply_settings(&self, rows: &[SettingRow]) -> Result<usize> {
        let mut n = 0;
        for r in rows.iter().filter(|r| r.key.starts_with(ACCOUNT_PREFIX)) {
            n += self
                .conn
                .prepare_cached(
                    "INSERT INTO settings (key, value, updated_at, dirty) VALUES (?1, ?2, ?3, 0)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value,
                   updated_at = excluded.updated_at, dirty = 0
                 WHERE excluded.updated_at > settings.updated_at
                    OR (excluded.updated_at = settings.updated_at AND settings.dirty = 0
                        AND settings.value IS NOT excluded.value)",
                )?
                .execute(params![r.key, r.value, r.updated_at])?;
        }
        Ok(n)
    }

    /// After installing an add-on that came from the cloud, adopt its synced flags.
    pub fn adopt_synced_addon(&self, row: &AddonRow) -> Result<()> {
        self.conn.execute(
            "UPDATE addons SET position = ?2, enabled = ?3, updated_at = ?4, dirty = 0 WHERE transport_url = ?1",
            params![row.transport_url, row.position, row.enabled, row.updated_at],
        )?;
        Ok(())
    }

    /// Mark everything as changed so a freshly signed-in device uploads its whole state.
    pub fn mark_all_dirty(&self) -> Result<()> {
        for table in [
            "profiles",
            "library",
            "progress",
            "watched",
            "addons",
            "tombstones",
        ] {
            self.conn
                .execute(&format!("UPDATE {table} SET dirty = 1"), [])?;
        }
        self.conn.execute(
            "UPDATE settings SET dirty = 1, updated_at = MAX(updated_at, 1)
             WHERE key LIKE 'account.%'",
            [],
        )?;
        Ok(())
    }

    /// True when this device holds nothing but the untouched default profile, i.e. a fresh
    /// install that should adopt the account's profiles instead of adding its own.
    pub fn is_pristine(&self) -> Result<bool> {
        let profiles = self.profiles()?;
        if profiles.len() != 1 {
            return Ok(false);
        }
        let id = profiles[0].id;
        let mut used = 0i64;
        for table in ["library", "progress", "watched"] {
            used += self.conn.query_row(
                &format!("SELECT COUNT(*) FROM {table} WHERE profile_id = ?1"),
                [id],
                |r| r.get::<_, i64>(0),
            )?;
        }
        Ok(used == 0)
    }

    /// Signing out: everything that belongs to the account leaves this device, as on Netflix or
    /// Stremio. The account keeps its copy; signing in again brings it back. Without this, the
    /// next account signed in here would adopt (and upload) the previous one's profiles,
    /// history and add-ons (which can carry personal keys). Leaves one fresh default profile
    /// named `default_name` and the stock add-ons, so the device is "pristine" again.
    pub fn forget_account(&self, default_name: &str, keep_addons: &[&str]) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute_batch(
            "DELETE FROM library; DELETE FROM progress; DELETE FROM watched;
             DELETE FROM tombstones; DELETE FROM profiles;
             DELETE FROM settings WHERE key LIKE 'sync.cursor.%' OR key LIKE 'sync.pending_addons.%'
               OR key LIKE 'sync.joined.%' OR key LIKE 'account.%'
               OR key LIKE 'subs.choice.%' OR key = 'active_profile';",
        )?;
        tx.execute(
            "INSERT INTO profiles (id, name, color, position, created_at, updated_at)
             VALUES (?1, ?2, '#8CA0C8', 0, strftime('%s','now'), strftime('%s','now'))",
            rusqlite::params![crate::store::DEFAULT_PROFILE, default_name],
        )?;
        let keep = keep_addons
            .iter()
            .map(|u| format!("'{}'", u.replace('\'', "''")))
            .collect::<Vec<_>>()
            .join(",");
        tx.execute_batch(&format!(
            "DELETE FROM addons WHERE transport_url NOT IN ({keep});
             UPDATE addons SET enabled = 1, dirty = 1, updated_at = 0;"
        ))?;
        tx.commit()?;
        Ok(())
    }

    /// First sign-in on a device that already has history: a local profile named like one of
    /// the account's (both "Ana") becomes that profile, keeping the newest copy of each item.
    fn merge_same_name_profiles(&self, remote: &[ProfileRow]) -> Result<()> {
        let live: Vec<&ProfileRow> = remote.iter().filter(|r| !r.deleted).collect();
        for local in self.profiles()? {
            if live.iter().any(|r| r.uid == local.uid) {
                continue;
            }
            let Some(target) = live
                .iter()
                .find(|r| r.name.trim().eq_ignore_ascii_case(local.name.trim()))
            else {
                continue;
            };
            let Some(tid) = self.id_of(&target.uid)? else {
                continue;
            };
            if tid == local.id {
                continue;
            }
            let src = local.id;
            for (table, key, at) in [
                ("library", "meta_id", "updated_at"),
                ("progress", "video_id", "updated_at"),
                ("watched", "item_id", "marked_at"),
            ] {
                // Where both have the item, the newer copy survives.
                self.conn.execute(
                    &format!(
                        "DELETE FROM {table} WHERE profile_id = ?1 AND EXISTS (
                           SELECT 1 FROM {table} s WHERE s.profile_id = ?2
                             AND s.{key} = {table}.{key} AND s.{at} > {table}.{at})"
                    ),
                    params![tid, src],
                )?;
                self.conn.execute(
                    &format!(
                        "UPDATE OR IGNORE {table} SET profile_id = ?1, dirty = 1 WHERE profile_id = ?2"
                    ),
                    params![tid, src],
                )?;
                self.conn
                    .execute(&format!("DELETE FROM {table} WHERE profile_id = ?1"), [src])?;
            }
            self.conn.execute(
                "UPDATE OR IGNORE tombstones SET profile_id = ?1 WHERE profile_id = ?2",
                params![tid, src],
            )?;
            self.conn
                .execute("DELETE FROM tombstones WHERE profile_id = ?1", [src])?;
            self.conn
                .execute("DELETE FROM profiles WHERE id = ?1", [src])?;
        }
        Ok(())
    }

    /// Drop the empty default profile once the account's profiles have arrived.
    fn drop_pristine_default(&self, default_uid: &str) -> Result<()> {
        if self.profiles()?.len() < 2 {
            return Ok(());
        }
        // Once the account has it, it is one of the account's profiles: leave it.
        self.conn.execute(
            "DELETE FROM profiles WHERE uid = ?1 AND in_cloud = 0",
            [default_uid],
        )?;
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn uid_for_test(&self, id: i64) -> String {
        self.uid_of(id).unwrap().unwrap()
    }
}

// ---- network side ----------------------------------------------------------------

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    refresh_token: String,
    expires_in: i64,
    user: TokenUser,
}

#[derive(Deserialize)]
struct TokenUser {
    id: String,
    #[serde(default)]
    email: Option<String>,
}

fn auth_error(body: &str) -> Error {
    let v: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    let msg = v
        .get("error_code")
        .or_else(|| v.get("code"))
        .and_then(Value::as_str)
        .map(|c| match c {
            "invalid_credentials" => "sync_invalid_credentials".to_owned(),
            "user_already_exists" | "email_exists" => "sync_email_taken".to_owned(),
            "weak_password" => "sync_weak_password".to_owned(),
            "otp_expired" | "otp_disabled" | "invalid_otp" => "sync_code_invalid".to_owned(),
            "over_email_send_rate_limit" | "over_request_rate_limit" => {
                "sync_too_many_emails".to_owned()
            }
            other => other.to_owned(),
        })
        .or_else(|| {
            v.get("msg")
                .or_else(|| v.get("error"))
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .unwrap_or_else(|| "sync_failed".into());
    Error::Invalid(msg)
}

/// What a sign-up request led to.
#[derive(Debug)]
pub enum SignUp {
    /// A code was emailed (or, for an address that already has an account, nothing was, and
    /// the answer is the same): `confirm_sign_up` with it finishes the account.
    CodeSent,
    /// Older servers create the account at once: already signed in.
    SignedIn(Session),
}

fn session_from(url: &str, body: &str) -> Result<Session> {
    let t: TokenResponse =
        serde_json::from_str(body).map_err(|e| Error::Parse(url.to_owned(), e))?;
    Ok(Session {
        access_token: t.access_token,
        refresh_token: t.refresh_token,
        expires_at: now() + t.expires_in,
        user_id: t.user.id,
        email: t.user.email.unwrap_or_default(),
    })
}

impl Cloud {
    fn endpoint(&self, path: &str) -> String {
        format!(
            "{}/{}",
            self.url.trim_end_matches('/'),
            path.trim_start_matches('/')
        )
    }

    async fn token(&self, http: &reqwest::Client, grant: &str, body: Value) -> Result<Session> {
        let url = self.endpoint(&format!("auth/v1/token?grant_type={grant}"));
        let res = http
            .post(&url)
            .header("apikey", &self.anon_key)
            .json(&body)
            .send()
            .await
            .map_err(|e| Error::http(url.clone(), e))?;
        let status = res.status();
        let text = res.text().await.map_err(|e| Error::http(url.clone(), e))?;
        if !status.is_success() {
            return Err(auth_error(&text));
        }
        session_from(&url, &text)
    }

    /// Start an account through the `tutio-signup` Edge Function. It emails a code (see
    /// `confirm_sign_up`) and answers the same whether or not the address already has an
    /// account. Servers from before the code step create the account at once; then this signs
    /// in and returns the session.
    pub async fn sign_up(
        &self,
        http: &reqwest::Client,
        email: &str,
        password: &str,
        locale: &str,
    ) -> Result<SignUp> {
        let url = self.endpoint("functions/v1/tutio-signup");
        let res = http
            .post(&url)
            .header("apikey", &self.anon_key)
            .bearer_auth(&self.anon_key)
            .json(&serde_json::json!({ "email": email, "password": password, "locale": locale }))
            .send()
            .await
            .map_err(|e| Error::http(url.clone(), e))?;
        let status = res.status();
        let text = res.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(auth_error(&text));
        }
        let answer: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        if answer.get("confirm").and_then(Value::as_bool) == Some(true) {
            return Ok(SignUp::CodeSent);
        }
        Ok(SignUp::SignedIn(self.sign_in(http, email, password).await?))
    }

    /// Finish a sign-up with the emailed code: signs in and sets the chosen password.
    pub async fn confirm_sign_up(
        &self,
        http: &reqwest::Client,
        email: &str,
        code: &str,
        password: &str,
    ) -> Result<Session> {
        let session = self.verify_code(http, email, code.trim(), "invite").await?;
        // The sign-up function sets the first password (the user endpoint would email
        // "your password was changed" to a brand-new account).
        let url = self.endpoint("functions/v1/tutio-signup");
        let res = http
            .post(&url)
            .header("apikey", &self.anon_key)
            .bearer_auth(&self.anon_key)
            .json(&serde_json::json!({
                "action": "finish",
                "access_token": session.access_token,
                "password": password,
            }))
            .send()
            .await
            .map_err(|e| Error::http(url.clone(), e))?;
        if !res.status().is_success() {
            let text = res.text().await.unwrap_or_default();
            return Err(auth_error(&text));
        }
        Ok(session)
    }

    pub async fn sign_in(
        &self,
        http: &reqwest::Client,
        email: &str,
        password: &str,
    ) -> Result<Session> {
        self.token(
            http,
            "password",
            serde_json::json!({ "email": email, "password": password }),
        )
        .await
    }

    /// Email a one-time code for setting a new password. Succeeds whether or not the address
    /// has an account, so the answer can't be used to find out who uses Tutio.
    pub async fn request_password_reset(&self, http: &reqwest::Client, email: &str) -> Result<()> {
        let url = self.endpoint("auth/v1/recover");
        let res = http
            .post(&url)
            .header("apikey", &self.anon_key)
            .json(&serde_json::json!({ "email": email }))
            .send()
            .await
            .map_err(|e| Error::http(url.clone(), e))?;
        if !res.status().is_success() {
            let text = res.text().await.unwrap_or_default();
            return Err(auth_error(&text));
        }
        Ok(())
    }

    /// Trade the emailed code for a session, set the new password and return the session.
    pub async fn reset_password(
        &self,
        http: &reqwest::Client,
        email: &str,
        code: &str,
        new_password: &str,
    ) -> Result<Session> {
        let session = self
            .verify_code(http, email, code.trim(), "recovery")
            .await?;
        self.set_password(http, &session, new_password).await?;
        Ok(session)
    }

    async fn set_password(
        &self,
        http: &reqwest::Client,
        s: &Session,
        password: &str,
    ) -> Result<()> {
        let url = self.endpoint("auth/v1/user");
        let res = http
            .put(&url)
            .header("apikey", &self.anon_key)
            .bearer_auth(&s.access_token)
            .json(&serde_json::json!({ "password": password }))
            .send()
            .await
            .map_err(|e| Error::http(url.clone(), e))?;
        if !res.status().is_success() {
            let text = res.text().await.unwrap_or_default();
            // Typing the old password again is fine: the code already proved who this is.
            if !text.contains("same_password") {
                return Err(auth_error(&text));
            }
        }
        Ok(())
    }

    /// Remember the app language on the account, so emails arrive in it. Best effort.
    pub async fn set_locale(&self, http: &reqwest::Client, s: &Session, locale: &str) {
        let url = self.endpoint("auth/v1/user");
        let _ = http
            .put(&url)
            .header("apikey", &self.anon_key)
            .bearer_auth(&s.access_token)
            .json(&serde_json::json!({ "data": { "locale": locale } }))
            .send()
            .await;
    }

    async fn verify_code(
        &self,
        http: &reqwest::Client,
        email: &str,
        code: &str,
        kind: &str,
    ) -> Result<Session> {
        let url = self.endpoint("auth/v1/verify");
        let res = http
            .post(&url)
            .header("apikey", &self.anon_key)
            .json(&serde_json::json!({ "type": kind, "email": email, "token": code }))
            .send()
            .await
            .map_err(|e| Error::http(url.clone(), e))?;
        let status = res.status();
        let text = res.text().await.map_err(|e| Error::http(url.clone(), e))?;
        if !status.is_success() {
            return Err(auth_error(&text));
        }
        session_from(&url, &text)
    }

    pub async fn refresh(&self, http: &reqwest::Client, s: &Session) -> Result<Session> {
        self.token(
            http,
            "refresh_token",
            serde_json::json!({ "refresh_token": s.refresh_token }),
        )
        .await
    }

    /// Ends this device's session only. GoTrue's default (`global`) revokes every device's
    /// session, so signing out on the PC used to sign the phone out too.
    pub async fn sign_out(&self, http: &reqwest::Client, s: &Session) {
        let url = self.endpoint("auth/v1/logout?scope=local");
        let _ = http
            .post(&url)
            .header("apikey", &self.anon_key)
            .bearer_auth(&s.access_token)
            .send()
            .await;
    }

    /// Permanently delete the account and everything stored for it in the cloud.
    pub async fn delete_account(&self, http: &reqwest::Client, s: &Session) -> Result<()> {
        let url = self.endpoint("rest/v1/rpc/delete_my_account");
        let res = http
            .post(&url)
            .header("apikey", &self.anon_key)
            .bearer_auth(&s.access_token)
            .json(&serde_json::json!({}))
            .send()
            .await
            .map_err(|e| Error::http(url.clone(), e))?;
        if !res.status().is_success() {
            return Err(Error::Status(url, res.status().as_u16()));
        }
        Ok(())
    }

    async fn pull<T: DeserializeOwned>(
        &self,
        http: &reqwest::Client,
        s: &Session,
        table: &str,
        order_keys: &str,
        cursor: &str,
    ) -> Result<(Vec<T>, Option<String>)> {
        let mut all = Vec::new();
        let since = crate::import::iso8601_secs(cursor)
            .map(|t| iso_from_secs(t - OVERLAP_SECS))
            .unwrap_or_else(|| cursor.to_owned());
        let enc =
            |t: &str| -> String { url::form_urlencoded::byte_serialize(t.as_bytes()).collect() };
        // Keyset paging: each page starts at the newest `synced_at` read so far, skipping the
        // rows already read at exactly that instant. Offsets over the whole range would shift
        // (and skip a row) whenever another device writes while this one is paging.
        let mut lower = format!("gt.{}", enc(&since));
        let mut skip = 0usize;
        let mut last: Option<String> = None;
        loop {
            let url = self.endpoint(&format!(
                "rest/v1/{table}?select=*&synced_at={lower}&order=synced_at.asc,{order_keys}\
                 &offset={skip}&limit={PAGE}"
            ));
            let res = http
                .get(&url)
                .header("apikey", &self.anon_key)
                .bearer_auth(&s.access_token)
                .send()
                .await
                .map_err(|e| Error::http(url.clone(), e))?;
            if !res.status().is_success() {
                return Err(Error::Status(url, res.status().as_u16()));
            }
            let page: Vec<Value> = res.json().await.map_err(|e| Error::http(url.clone(), e))?;
            let count = page.len();
            for v in page {
                if let Some(at) = v.get("synced_at").and_then(Value::as_str) {
                    match last.as_deref() {
                        Some(l) if at == l => skip += 1,
                        Some(l) if at < l => {}
                        _ => {
                            last = Some(at.to_owned());
                            skip = 1;
                        }
                    }
                }
                match serde_json::from_value::<T>(v) {
                    Ok(row) => all.push(row),
                    Err(e) => tracing::warn!(table, error = %e, "skipping unreadable cloud row"),
                }
            }
            if count < PAGE {
                break;
            }
            // A full page all at one instant keeps the same lower bound and moves on by the
            // offset alone.
            match &last {
                Some(l) => lower = format!("gte.{}", enc(l)),
                None => break,
            }
        }
        // Never move the cursor backwards (an overlap-only pull has nothing newer).
        let last = last.filter(|l| l.as_str() > cursor);
        Ok((all, last))
    }

    async fn push<T: Serialize>(
        &self,
        http: &reqwest::Client,
        s: &Session,
        table: &str,
        rows: &[T],
    ) -> Result<()> {
        if rows.is_empty() {
            return Ok(());
        }
        let url = self.endpoint(&format!("rest/v1/{table}"));
        for chunk in rows.chunks(500) {
            let res = http
                .post(&url)
                .header("apikey", &self.anon_key)
                .header("Prefer", "resolution=merge-duplicates,return=minimal")
                .bearer_auth(&s.access_token)
                .json(chunk)
                .send()
                .await
                .map_err(|e| Error::http(url.clone(), e))?;
            if !res.status().is_success() {
                let code = res.status().as_u16();
                let body = res.text().await.unwrap_or_default();
                tracing::warn!(table, code, %body, "sync push failed");
                // The account's row cap (supabase/migrations): a code the app can explain.
                if body.contains("row limit reached") {
                    return Err(Error::Invalid("sync_full".into()));
                }
                return Err(Error::Status(url.clone(), code));
            }
        }
        Ok(())
    }
}

const TABLES: [&str; 6] = [
    "profiles", "addons", "library", "progress", "watched", "settings",
];

/// Add-on rows under the address this app stores them by (`…/manifest.json`, see
/// `addon::normalize_transport_url`): other apps may write `…/manifest.json/` or leave the
/// manifest name out. An address that can't be read stays as it is.
fn normalised_addons(rows: &[AddonRow]) -> Vec<AddonRow> {
    rows.iter()
        .map(|r| AddonRow {
            transport_url: crate::addon::normalize_transport_url(&r.transport_url)
                .unwrap_or_else(|_| r.transport_url.clone()),
            ..r.clone()
        })
        .collect()
}

fn cursor_key(user: &str, table: &str) -> String {
    format!("sync.cursor.{user}.{table}")
}

/// Add-ons installed on another device that this one still has to fetch. Kept on the device
/// (written with the cursor that moved past them), so a failed install or push retries on the
/// next sync instead of depending on the pull overlap.
fn pending_key(user: &str) -> String {
    format!("sync.pending_addons.{user}")
}

impl Store {
    /// The main profile: the account's choice when this device has that profile, else the
    /// first one (lowest position, then oldest), which is also what a new account records.
    pub fn owner_profile_id(&self) -> Result<Option<i64>> {
        if let Some(uid) = self.setting(OWNER_KEY)?
            && let Some(id) = self.id_of(&uid)?
        {
            return Ok(Some(id));
        }
        Ok(self
            .conn
            .query_row(
                "SELECT id FROM profiles ORDER BY position, id LIMIT 1",
                [],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// After a pull: give the account a main profile when it has none yet, or when its
    /// profile was deleted. Chosen from synced data only (position, then uid), so two devices
    /// doing this at once write the same answer.
    /// Land one pull: every table, the cursors and the "joined" mark, in one transaction (it
    /// lands whole or not at all, and SQLite writes it in one go instead of once per row).
    pub fn apply_pull(
        &self,
        user_id: &str,
        rows: &Outbox,
        cursors: &[Option<String>; 6],
        first_sync: bool,
    ) -> Result<usize> {
        let mut pulled = 0;
        let tx = self.conn.unchecked_transaction()?;
        // First sign-in on this device: a fresh install adopts the account's profiles instead
        // of adding an empty one, and a used one merges same-name profiles (no duplicates).
        let pristine_uid = if first_sync && !rows.profiles.is_empty() && self.is_pristine()? {
            self.profiles()?.first().map(|p| p.uid.clone())
        } else {
            None
        };
        pulled += self.apply_profiles(&rows.profiles)?;
        if let Some(uid) = pristine_uid {
            self.drop_pristine_default(&uid)?;
        } else if first_sync {
            self.merge_same_name_profiles(&rows.profiles)?;
        }
        let addons = normalised_addons(&rows.addons);
        let changes = self.apply_addons(&addons)?;
        self.track_pending_addons(user_id, &addons, &changes.install)?;
        pulled += self.apply_library(&rows.library)?;
        pulled += self.apply_progress(&rows.progress)?;
        pulled += self.apply_watched(&rows.watched)?;
        pulled += self.apply_settings(&rows.settings)?;
        self.settle_owner()?;
        for (table, c) in TABLES.iter().zip(cursors) {
            if let Some(c) = c {
                self.set_setting(&cursor_key(user_id, table), c)?;
            }
        }
        self.set_setting(&format!("sync.joined.{user_id}"), "1")?;
        tx.commit()?;
        Ok(pulled)
    }

    fn settle_owner(&self) -> Result<()> {
        if let Some(uid) = self.setting(OWNER_KEY)?
            && self.id_of(&uid)?.is_some()
        {
            return Ok(());
        }
        let first: Option<String> = self
            .conn
            .query_row(
                "SELECT uid FROM profiles ORDER BY position, uid LIMIT 1",
                [],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(uid) = first {
            self.set_setting(OWNER_KEY, &uid)?;
        }
        Ok(())
    }

    pub fn pending_addons(&self, user: &str) -> Result<Vec<AddonRow>> {
        Ok(self
            .setting(&pending_key(user))?
            .and_then(|v| serde_json::from_str(&v).ok())
            .unwrap_or_default())
    }

    fn set_pending_addons(&self, user: &str, rows: &[AddonRow]) -> Result<()> {
        if rows.is_empty() {
            self.conn
                .execute("DELETE FROM settings WHERE key = ?1", [pending_key(user)])?;
            Ok(())
        } else {
            self.set_setting(&pending_key(user), &serde_json::to_string(rows)?)
        }
    }

    /// An add-on from the cloud was installed here (or can't be: it was removed meanwhile).
    pub fn drop_pending_addon(&self, user: &str, url: &str) -> Result<()> {
        let mut rows = self.pending_addons(user)?;
        rows.retain(|r| r.transport_url != url);
        self.set_pending_addons(user, &rows)
    }

    /// Fold a pull's add-on rows into the pending list: new installs join it, rows deleted
    /// or already installed here leave it. Rows come oldest first, so the last one wins.
    fn track_pending_addons(
        &self,
        user: &str,
        pulled: &[AddonRow],
        install: &[String],
    ) -> Result<()> {
        let mut rows = self.pending_addons(user)?;
        for r in pulled {
            rows.retain(|p| p.transport_url != r.transport_url);
            if !r.deleted && install.contains(&r.transport_url) {
                rows.push(r.clone());
            }
        }
        let installed: Vec<String> = {
            let mut stmt = self.conn.prepare("SELECT transport_url FROM addons")?;
            stmt.query_map([], |q| q.get(0))?
                .collect::<rusqlite::Result<_>>()?
        };
        rows.retain(|r| !installed.contains(&r.transport_url));
        self.set_pending_addons(user, &rows)
    }
}

/// What one sync did, and what the shell still has to do.
#[derive(Debug)]
pub struct SyncOutcome {
    pub report: SyncReport,
    /// Add-ons to fetch and install here (adopt their synced flags after installing).
    pub install: Vec<AddonRow>,
    /// A push that failed after the pull was applied: the pulled data and `install` still
    /// count, the unsent changes go out next time.
    pub push_error: Option<Error>,
}

/// Run one pull-then-push cycle. The store lock is only held between network calls.
pub async fn sync_once(
    http: &reqwest::Client,
    cloud: &Cloud,
    session: &Session,
    store: &Mutex<Store>,
) -> Result<SyncOutcome> {
    let mut report = SyncReport::default();
    let epoch = "1970-01-01T00:00:00+00:00".to_owned();
    let cursor = |table: &str| -> String {
        store
            .lock()
            .unwrap()
            .setting(&cursor_key(&session.user_id, table))
            .ok()
            .flatten()
            .unwrap_or_else(|| epoch.clone())
    };

    // 1. pull (profiles first so the other tables can map profile uids)
    // The first sync of this device with this account: recorded once it succeeds, not read
    // off the cursor, which stays at the start while the account is still empty (and would
    // run the joining steps again on every sync).
    let joined_key = format!("sync.joined.{}", session.user_id);
    // Devices that synced before this marker existed have a cursor past the start.
    let first_sync =
        store.lock().unwrap().setting(&joined_key)?.is_none() && cursor("profiles") == epoch;
    let (profiles, c1) = cloud
        .pull::<ProfileRow>(http, session, "profiles", "uid", &cursor("profiles"))
        .await?;
    let (addons, c2) = cloud
        .pull::<AddonRow>(http, session, "addons", "transport_url", &cursor("addons"))
        .await?;
    let (library, c3) = cloud
        .pull::<LibraryRow>(
            http,
            session,
            "library",
            "profile_uid,meta_id",
            &cursor("library"),
        )
        .await?;
    let (progress, c4) = cloud
        .pull::<ProgressRow>(
            http,
            session,
            "progress",
            "profile_uid,video_id",
            &cursor("progress"),
        )
        .await?;
    let (watched, c5) = cloud
        .pull::<WatchedRow>(
            http,
            session,
            "watched",
            "profile_uid,item_id",
            &cursor("watched"),
        )
        .await?;
    let (settings, c6) = cloud
        .pull::<SettingRow>(http, session, "settings", "key", &cursor("settings"))
        .await?;
    {
        let pulled = Outbox {
            profiles,
            addons,
            library,
            progress,
            watched,
            settings,
        };
        let cursors = [c1, c2, c3, c4, c5, c6];
        report.pulled +=
            store
                .lock()
                .unwrap()
                .apply_pull(&session.user_id, &pulled, &cursors, first_sync)?;
    }

    // 2. push
    // Each table on its own: one rejected batch must not stop the others from syncing.
    let out = {
        let st = store.lock().unwrap();
        st.prune_finished_progress()?;
        st.outbox()?
    };
    let mut done = Outbox::default();
    let mut failure = None;
    macro_rules! push {
        ($field:ident, $table:literal) => {
            match cloud.push(http, session, $table, &out.$field).await {
                Ok(()) => done.$field = out.$field.clone(),
                Err(e) => {
                    failure.get_or_insert(e);
                }
            }
        };
    }
    push!(profiles, "profiles");
    push!(addons, "addons");
    push!(library, "library");
    push!(progress, "progress");
    push!(watched, "watched");
    push!(settings, "settings");
    report.pushed = done.len();
    let st = store.lock().unwrap();
    st.mark_pushed(&done)?;
    // Sent deletions older than the server keeps them (see the 20261216 migration).
    st.conn.execute(
        "DELETE FROM tombstones WHERE dirty = 0 AND deleted_at < ?1",
        [now() - TOMBSTONE_DAYS * 86_400],
    )?;
    Ok(SyncOutcome {
        report,
        install: st.pending_addons(&session.user_id)?,
        push_error: failure,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{DEFAULT_PROFILE, Progress, WatchedItem};

    fn progress(video: &str, pos: f64, at: i64) -> Progress {
        Progress {
            video_id: video.into(),
            meta_id: "tt1".into(),
            meta_type: "series".into(),
            name: "One".into(),
            poster: None,
            background: None,
            position_secs: pos,
            duration_secs: 100.0,
            updated_at: at,
            stream: Some("{\"url\":\"secret\"}".into()),
        }
    }

    /// A sync that brings nothing must not hold the store for long: the app's commands wait
    /// on the same lock. Measured at ~0.4 s for 19,000 rows before (release build).
    #[test]
    fn an_empty_pull_applies_quickly_on_a_big_store() {
        let s = Store::open_in_memory().unwrap();
        for i in 0..19_000 {
            s.add_to_library(DEFAULT_PROFILE, &format!("tt{i:07}"), "movie", "Film", None)
                .unwrap();
        }
        let out = s.outbox().unwrap();
        s.mark_pushed(&out).unwrap();
        s.apply_pull("user1", &Outbox::default(), &Default::default(), false)
            .unwrap();
        let t = std::time::Instant::now();
        let pulled = s
            .apply_pull("user1", &Outbox::default(), &Default::default(), false)
            .unwrap();
        let took = t.elapsed();
        assert_eq!(pulled, 0);
        assert!(took < std::time::Duration::from_millis(50), "{took:?}");
    }

    /// Every pull re-reads the last two minutes (OVERLAP_SECS), so right after a big push the
    /// next sync gets its own rows back. Telling them apart must not hold the store for long.
    #[test]
    fn echoed_rows_apply_quickly_on_a_big_store() {
        let s = Store::open_in_memory().unwrap();
        for i in 0..19_000 {
            s.add_to_library(DEFAULT_PROFILE, &format!("tt{i:07}"), "movie", "Film", None)
                .unwrap();
        }
        let out = s.outbox().unwrap();
        s.mark_pushed(&out).unwrap();
        let echo = Outbox {
            profiles: out.profiles.clone(),
            library: out.library.clone(),
            ..Outbox::default()
        };
        let t = std::time::Instant::now();
        let pulled = s
            .apply_pull("user1", &echo, &Default::default(), false)
            .unwrap();
        let took = t.elapsed();
        assert_eq!(pulled, 0);
        // 554 ms in a release build before statements were cached.
        let limit = if cfg!(debug_assertions) { 500 } else { 150 };
        assert!(took < std::time::Duration::from_millis(limit), "{took:?}");
    }

    /// Other apps write the same add-on as `…/manifest.json/` or without the manifest name:
    /// one add-on, stored under the address the app itself uses.
    #[test]
    fn synced_addon_urls_are_normalised() {
        let s = Store::open_in_memory().unwrap();
        let row = |url: &str| AddonRow {
            transport_url: url.into(),
            position: 0,
            enabled: true,
            updated_at: 5,
            deleted: false,
        };
        let changes = s
            .apply_addons(&[
                row("https://x.example/manifest.json/"),
                row("https://x.example"),
            ])
            .unwrap();
        assert_eq!(
            changes.install,
            vec!["https://x.example/manifest.json".to_string()]
        );
    }

    #[test]
    fn outbox_holds_changes_until_pushed_and_never_streams() {
        let s = Store::open_in_memory().unwrap();
        s.save_progress(DEFAULT_PROFILE, &progress("tt1:1:1", 30.0, 100))
            .unwrap();
        let out = s.outbox().unwrap();
        assert_eq!(out.progress.len(), 1);
        assert_eq!(out.profiles.len(), 1, "the default profile is new too");
        assert!(!format!("{out:?}").contains("secret"));
        s.mark_pushed(&out).unwrap();
        assert!(s.outbox().unwrap().is_empty());
        // A later change dirties the row again.
        s.save_progress(DEFAULT_PROFILE, &progress("tt1:1:1", 40.0, 200))
            .unwrap();
        assert_eq!(s.outbox().unwrap().progress.len(), 1);
    }

    #[test]
    fn signing_out_forgets_the_account_but_keeps_stock_addons() {
        let s = Store::open_in_memory().unwrap();
        let kids = s.create_profile("Kids", "#fff", None).unwrap();
        s.save_progress(kids.id, &progress("tt1:1:1", 30.0, 100))
            .unwrap();
        s.add_to_library(DEFAULT_PROFILE, "tt9", "movie", "Nine", None)
            .unwrap();
        s.set_setting("sync.cursor.user1.profiles", "2026-01-01T00:00:00Z")
            .unwrap();
        s.set_setting("theme", "dark").unwrap();
        for url in [
            "https://a/manifest.json",
            "https://mine/key=123/manifest.json",
        ] {
            s.upsert_addon(&crate::Addon {
                transport_url: url.into(),
                manifest: serde_json::from_value(serde_json::json!({"id": url, "name": url}))
                    .unwrap(),
                enabled: false,
            })
            .unwrap();
        }

        s.forget_account("Me", &["https://a/manifest.json"])
            .unwrap();

        let profiles = s.profiles().unwrap();
        assert_eq!(profiles.len(), 1);
        assert_eq!(
            (profiles[0].id, profiles[0].name.as_str()),
            (DEFAULT_PROFILE, "Me")
        );
        assert!(
            s.is_pristine().unwrap(),
            "the next account adopts its own profiles"
        );
        assert!(s.library(DEFAULT_PROFILE).unwrap().is_empty());
        assert!(s.progress(kids.id, "tt1:1:1").unwrap().is_none());
        let urls: Vec<String> = s
            .addons()
            .unwrap()
            .into_iter()
            .map(|a| a.transport_url)
            .collect();
        assert_eq!(urls, ["https://a/manifest.json"]);
        assert!(
            s.setting("sync.cursor.user1.profiles").unwrap().is_none(),
            "next sign-in pulls everything"
        );
        assert_eq!(
            s.setting("theme").unwrap().as_deref(),
            Some("dark"),
            "device settings stay"
        );
        let out = s.outbox().unwrap();
        assert!(out.library.is_empty() && out.progress.is_empty() && out.watched.is_empty());
    }

    #[test]
    fn two_devices_converge_with_last_writer_wins() {
        let a = Store::open_in_memory().unwrap();
        let b = Store::open_in_memory().unwrap();
        // Device A owns the profile; B learns it from the cloud.
        let out = a.outbox().unwrap();
        b.apply_profiles(&out.profiles).unwrap();
        let uid = a.uid_for_test(DEFAULT_PROFILE);
        let b_pid = b.id_of(&uid).unwrap().unwrap();

        a.save_progress(DEFAULT_PROFILE, &progress("tt1:1:1", 30.0, 100))
            .unwrap();
        b.apply_progress(&a.outbox().unwrap().progress).unwrap();
        assert_eq!(
            b.progress(b_pid, "tt1:1:1").unwrap().unwrap().position_secs,
            30.0
        );
        assert!(
            b.progress(b_pid, "tt1:1:1")
                .unwrap()
                .unwrap()
                .stream
                .is_none()
        );

        // An older write from A (offline device) does not overwrite B's newer position.
        b.save_progress(b_pid, &progress("tt1:1:1", 80.0, 300))
            .unwrap();
        a.save_progress(DEFAULT_PROFILE, &progress("tt1:1:1", 50.0, 200))
            .unwrap();
        b.apply_progress(&a.outbox().unwrap().progress).unwrap();
        assert_eq!(
            b.progress(b_pid, "tt1:1:1").unwrap().unwrap().position_secs,
            80.0
        );

        // Seen marks and their removal travel too.
        a.set_watched(
            DEFAULT_PROFILE,
            &WatchedItem {
                item_id: "tt9".into(),
                meta_id: "tt9".into(),
                meta_type: "movie".into(),
                name: "Nine".into(),
                marked_at: 400,
            },
        )
        .unwrap();
        b.apply_watched(&a.outbox().unwrap().watched).unwrap();
        assert_eq!(b.watched_for(b_pid, "tt9").unwrap(), ["tt9"]);
        a.unset_watched(DEFAULT_PROFILE, "tt9").unwrap();
        let stones = a.outbox().unwrap().watched;
        assert!(stones.iter().any(|w| w.deleted));
        b.apply_watched(&stones).unwrap();
        assert!(b.watched_for(b_pid, "tt9").unwrap().is_empty());
    }

    #[test]
    fn deleted_profiles_and_addons_propagate() {
        let a = Store::open_in_memory().unwrap();
        let b = Store::open_in_memory().unwrap();
        let kid = a.create_profile("Kid", "#fff", None).unwrap();
        // B is a fresh install: it adopts A's profiles and drops its own empty default.
        assert!(b.is_pristine().unwrap());
        let b_default = b.uid_for_test(DEFAULT_PROFILE);
        b.apply_profiles(&a.outbox().unwrap().profiles).unwrap();
        b.drop_pristine_default(&b_default).unwrap();
        assert_eq!(b.profiles().unwrap().len(), 2);
        a.mark_pushed(&a.outbox().unwrap()).unwrap();
        a.delete_profile(kid.id).unwrap();
        b.apply_profiles(&a.outbox().unwrap().profiles).unwrap();
        assert_eq!(b.profiles().unwrap().len(), 1);

        let changes = b
            .apply_addons(&[AddonRow {
                transport_url: "https://x/manifest.json".into(),
                position: 0,
                enabled: true,
                updated_at: 1,
                deleted: false,
            }])
            .unwrap();
        assert_eq!(changes.install, ["https://x/manifest.json"]);
    }

    #[test]
    fn account_settings_sync_but_device_settings_stay() {
        let a = Store::open_in_memory().unwrap();
        a.set_setting("language", "pt-BR").unwrap();
        a.set_setting("account.addons_locked", "1").unwrap();
        let out = a.outbox().unwrap();
        assert_eq!(out.settings.len(), 1);
        assert_eq!(out.settings[0].key, "account.addons_locked");
        a.mark_pushed(&out).unwrap();
        assert!(a.outbox().unwrap().settings.is_empty());

        let b = Store::open_in_memory().unwrap();
        assert_eq!(b.apply_settings(&out.settings).unwrap(), 1);
        assert_eq!(
            b.setting("account.addons_locked").unwrap().as_deref(),
            Some("1")
        );
        let stale = SettingRow {
            key: "account.addons_locked".into(),
            value: "0".into(),
            updated_at: 1,
        };
        assert_eq!(b.apply_settings(&[stale]).unwrap(), 0);
        assert!(
            b.outbox().unwrap().settings.is_empty(),
            "applied rows are clean"
        );
    }

    #[test]
    fn addons_from_other_devices_stay_pending_until_installed() {
        let st = Store::open_in_memory().unwrap();
        let row = |url: &str, at, deleted| AddonRow {
            transport_url: url.into(),
            position: 0,
            enabled: true,
            updated_at: at,
            deleted,
        };
        let pulled = [
            row("https://a.example/manifest.json", 10, false),
            row("https://b.example/manifest.json", 10, false),
        ];
        let changes = st.apply_addons(&pulled).unwrap();
        st.track_pending_addons("u", &pulled, &changes.install)
            .unwrap();
        assert_eq!(st.pending_addons("u").unwrap().len(), 2);
        // A failed install leaves it pending; a later pull without it changes nothing.
        st.track_pending_addons("u", &[], &[]).unwrap();
        assert_eq!(st.pending_addons("u").unwrap().len(), 2);
        // Removed on the other device before this one got to it.
        let gone = [row("https://b.example/manifest.json", 20, true)];
        st.track_pending_addons("u", &gone, &[]).unwrap();
        let left = st.pending_addons("u").unwrap();
        assert_eq!(left.len(), 1);
        st.drop_pending_addon("u", &left[0].transport_url).unwrap();
        assert!(st.pending_addons("u").unwrap().is_empty());
        assert!(st.setting("sync.pending_addons.u").unwrap().is_none());
    }

    #[test]
    fn every_device_agrees_on_the_main_profile() {
        let a = Store::open_in_memory().unwrap();
        a.create_profile("Ana", "#8CA0C8", None).unwrap();
        a.create_profile("Leo", "#8CA0C8", None).unwrap();
        a.settle_owner().unwrap();
        let owner = a.setting(OWNER_KEY).unwrap().unwrap();
        assert_eq!(owner, a.uid_for_test(DEFAULT_PROFILE));

        // Device B gets the same profiles in another order, so its local ids differ.
        let b = Store::open_in_memory().unwrap();
        let mut rows = a.outbox().unwrap().profiles;
        rows.reverse();
        b.apply_profiles(&rows).unwrap();
        b.apply_settings(&a.outbox().unwrap().settings).unwrap();
        b.settle_owner().unwrap();
        let on_b = b.owner_profile_id().unwrap().unwrap();
        assert_eq!(b.uid_for_test(on_b), owner);
        assert_ne!(
            on_b,
            b.profiles().unwrap().iter().map(|p| p.id).min().unwrap()
        );
    }

    #[test]
    fn a_device_with_a_slow_clock_still_wins_with_newer_changes() {
        let st = Store::open_in_memory().unwrap();
        let ahead = now() + 3_600; // written by a device whose clock runs an hour ahead
        let uid = st.uid_for_test(DEFAULT_PROFILE);
        st.apply_library(&[LibraryRow {
            profile_uid: uid.clone(),
            meta_id: "tt1".into(),
            meta_type: "movie".into(),
            name: "One".into(),
            poster: None,
            added_at: ahead,
            updated_at: ahead,
            deleted: false,
        }])
        .unwrap();
        st.apply_addons(&[]).unwrap();
        // Removing it here is dated after the row, not at this device's (earlier) "now".
        st.remove_from_library(DEFAULT_PROFILE, "tt1").unwrap();
        let out = st.outbox().unwrap();
        assert!(out.library[0].deleted && out.library[0].updated_at > ahead);
        // Added back: dated after the removal.
        st.add_to_library(DEFAULT_PROFILE, "tt1", "movie", "One", None)
            .unwrap();
        let back = st.outbox().unwrap().library;
        assert!(back.iter().all(|r| !r.deleted && r.updated_at > ahead + 1));

        // Two edits within one second: the second gets a newer date, so marking the first as
        // pushed can't swallow it.
        st.update_profile(DEFAULT_PROFILE, "A", "#000000", None)
            .unwrap();
        let first = st.outbox().unwrap();
        st.update_profile(DEFAULT_PROFILE, "B", "#000000", None)
            .unwrap();
        st.mark_pushed(&first).unwrap();
        let left = st.outbox().unwrap().profiles;
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].name, "B");
    }

    #[test]
    fn rows_the_server_would_reject_are_fitted_or_kept_home() {
        let st = Store::open_in_memory().unwrap();
        let long_name = "Á".repeat(60);
        st.update_profile(DEFAULT_PROFILE, &long_name, "#000000", None)
            .unwrap();
        st.add_to_library(DEFAULT_PROFILE, &"t".repeat(201), "movie", "Long id", None)
            .unwrap();
        st.add_to_library(
            DEFAULT_PROFILE,
            "tt1",
            "movie",
            &"N".repeat(400),
            Some(&format!("https://img.example/{}", "p".repeat(1200))),
        )
        .unwrap();
        st.save_progress(DEFAULT_PROFILE, &progress("tt1", -5.0, 0))
            .unwrap();
        let out = st.outbox().unwrap();
        assert_eq!(out.profiles[0].name.chars().count(), 48);
        assert_eq!(out.library.len(), 1);
        assert_eq!(out.library[0].name.chars().count(), 300);
        assert_eq!(out.library[0].poster, None);
        assert_eq!(out.progress[0].position_secs, 0.0);
    }

    #[test]
    fn a_device_with_its_own_profiles_joins_without_passing_the_cap() {
        // The account has 5 profiles; this device has 6 of its own, one named like the
        // account's "Ana".
        let account = Store::open_in_memory().unwrap();
        account
            .update_profile(DEFAULT_PROFILE, "Ana", "#8CA0C8", None)
            .unwrap();
        for n in ["B1", "B2", "B3", "B4"] {
            account.create_profile(n, "#8CA0C8", None).unwrap();
        }
        let remote = account.outbox().unwrap().profiles;

        let device = Store::open_in_memory().unwrap();
        device
            .update_profile(DEFAULT_PROFILE, "ana", "#8CA0C8", None)
            .unwrap();
        device
            .add_to_library(DEFAULT_PROFILE, "tt1", "movie", "Kept", None)
            .unwrap();
        for n in ["L1", "L2", "L3", "L4", "L5"] {
            device.create_profile(n, "#8CA0C8", None).unwrap();
        }
        device.mark_all_dirty().unwrap();
        device.apply_profiles(&remote).unwrap();
        device.merge_same_name_profiles(&remote).unwrap();
        // Nothing of the account was dropped; "ana" merged into "Ana" with her library.
        let names: Vec<String> = device
            .profiles()
            .unwrap()
            .into_iter()
            .map(|p| p.name)
            .collect();
        assert_eq!(names.len(), 10);
        for n in ["Ana", "B1", "B2", "B3", "B4"] {
            assert!(names.iter().any(|x| x == n), "{n} missing");
        }
        let ana_uid = remote.iter().find(|r| r.name == "Ana").unwrap().uid.clone();
        let out = device.outbox().unwrap();
        assert!(out.library.iter().any(|r| r.profile_uid == ana_uid));
        // Only 3 of the 5 new profiles fit on the account: the others wait here.
        let new: Vec<_> = out
            .profiles
            .iter()
            .filter(|p| !remote.iter().any(|r| r.uid == p.uid))
            .collect();
        assert_eq!(new.len(), 3);
        device.mark_pushed(&out).unwrap();
        assert!(device.outbox().unwrap().profiles.is_empty());
        assert_eq!(device.profiles().unwrap().len(), 10);
    }

    #[test]
    fn a_settings_tie_follows_the_server() {
        let s = Store::open_in_memory().unwrap();
        let row = |value: &str| SettingRow {
            key: "account.addons_locked".into(),
            value: value.into(),
            updated_at: 100,
        };
        assert_eq!(s.apply_settings(&[row("1")]).unwrap(), 1);
        // Another device wrote "0" in the same second and the server kept it.
        assert_eq!(s.apply_settings(&[row("0")]).unwrap(), 1);
        assert_eq!(
            s.setting("account.addons_locked").unwrap().as_deref(),
            Some("0")
        );
        // A repeat changes nothing.
        assert_eq!(s.apply_settings(&[row("0")]).unwrap(), 0);
    }

    #[test]
    fn ties_follow_the_server_and_repeats_change_nothing() {
        let st = Store::open_in_memory().unwrap();
        let uid = st.uid_for_test(DEFAULT_PROFILE);
        let row = |name: &str| LibraryRow {
            profile_uid: uid.clone(),
            meta_id: "tt1".into(),
            meta_type: "movie".into(),
            name: name.into(),
            poster: None,
            added_at: 100,
            updated_at: 100,
            deleted: false,
        };
        assert_eq!(st.apply_library(&[row("Ours")]).unwrap(), 1);
        // Our own row coming back in the overlap: nothing to do, nothing to announce.
        assert_eq!(st.apply_library(&[row("Ours")]).unwrap(), 0);
        // Another device wrote the same instant and the server kept its copy: take it.
        assert_eq!(st.apply_library(&[row("Theirs")]).unwrap(), 1);
        assert_eq!(st.library(DEFAULT_PROFILE).unwrap()[0].name, "Theirs");
        // A local change still to send keeps ours until the server settles it.
        st.conn
            .execute("UPDATE library SET name = 'Mine', dirty = 1", [])
            .unwrap();
        assert_eq!(st.apply_library(&[row("Theirs")]).unwrap(), 0);
        assert_eq!(st.library(DEFAULT_PROFILE).unwrap()[0].name, "Mine");
    }

    #[test]
    fn the_account_deleting_this_devices_only_profile_keeps_it_in_step() {
        let st = Store::open_in_memory().unwrap();
        let uid = st.uid_for_test(DEFAULT_PROFILE);
        let t = now() + 100;
        let gone = ProfileRow {
            uid: uid.clone(),
            name: "-".into(),
            color: "#000000".into(),
            avatar: None,
            position: 0,
            updated_at: t,
            deleted: true,
        };
        // Deleted, with nothing to replace it: it stays and goes back newer than the deletion.
        st.apply_profiles(std::slice::from_ref(&gone)).unwrap();
        let out = st.outbox().unwrap();
        assert_eq!(out.profiles.len(), 1);
        assert!(out.profiles[0].updated_at > t && !out.profiles[0].deleted);
        // Deleted while the account added another one in the same pull (listed after the
        // deletion): the new one arrives first, then the old one goes.
        let other = ProfileRow {
            uid: "other".into(),
            name: "Ana".into(),
            color: "#8CA0C8".into(),
            avatar: None,
            position: 1,
            updated_at: t + 1,
            deleted: false,
        };
        let gone = ProfileRow {
            updated_at: t + 2,
            ..gone
        };
        st.apply_profiles(&[gone, other]).unwrap();
        let names: Vec<String> = st.profiles().unwrap().into_iter().map(|p| p.name).collect();
        assert_eq!(names, vec!["Ana".to_string()]);
    }

    #[test]
    fn timestamps_round_trip() {
        let t = crate::import::iso8601_secs("2026-12-06T18:15:27.123+00:00").unwrap();
        assert_eq!(iso_from_secs(t), "2026-12-06T18:15:27+00:00");
        assert_eq!(iso_from_secs(0), "1970-01-01T00:00:00+00:00");
        assert_eq!(
            crate::import::iso8601_secs(&iso_from_secs(951_782_400)),
            Some(951_782_400) // 2000-02-29
        );
    }

    #[test]
    fn deleted_here_stays_deleted_when_an_older_copy_arrives() {
        let s = Store::open_in_memory().unwrap();
        let uid = s.uid_for_test(DEFAULT_PROFILE);
        s.add_to_library(DEFAULT_PROFILE, "tt9", "movie", "Nine", None)
            .unwrap();
        s.remove_from_library(DEFAULT_PROFILE, "tt9").unwrap();
        let old = LibraryRow {
            profile_uid: uid,
            meta_id: "tt9".into(),
            meta_type: "movie".into(),
            name: "Nine".into(),
            poster: None,
            added_at: 1,
            updated_at: 1,
            deleted: false,
        };
        assert_eq!(s.apply_library(std::slice::from_ref(&old)).unwrap(), 0);
        assert!(s.library(DEFAULT_PROFILE).unwrap().is_empty());
        // An identical repeat (pulls overlap) is not news either.
        let s2 = Store::open_in_memory().unwrap();
        let mut row = old.clone();
        row.profile_uid = s2.uid_for_test(DEFAULT_PROFILE);
        assert_eq!(s2.apply_library(std::slice::from_ref(&row)).unwrap(), 1);
        assert_eq!(s2.apply_library(std::slice::from_ref(&row)).unwrap(), 0);
    }

    #[test]
    fn an_addon_switched_twice_in_one_second_still_sends_the_second_change() {
        let s = Store::open_in_memory().unwrap();
        let addon: crate::Addon = serde_json::from_value(serde_json::json!({
            "transportUrl": "https://a.example/manifest.json",
            "manifest": { "id": "a", "version": "1.0.0", "name": "A", "resources": [], "types": [] }
        }))
        .unwrap();
        s.upsert_addon(&addon).unwrap();
        s.set_addon_enabled(&addon.transport_url, false).unwrap();
        let first = s.outbox().unwrap();
        s.set_addon_enabled(&addon.transport_url, true).unwrap();
        s.mark_pushed(&first).unwrap();
        let left = s.outbox().unwrap().addons;
        assert!(
            left.iter()
                .any(|a| a.transport_url == addon.transport_url && a.enabled),
            "switching it back on was lost: {left:?}"
        );
        // Dated after a row from a device whose clock runs ahead.
        let ahead = now() + 3_600;
        s.apply_addons(&[AddonRow {
            transport_url: addon.transport_url.clone(),
            position: 0,
            enabled: true,
            updated_at: ahead,
            deleted: false,
        }])
        .unwrap();
        s.set_addon_enabled(&addon.transport_url, false).unwrap();
        let out = s.outbox().unwrap().addons;
        assert!(out.iter().any(|a| !a.enabled && a.updated_at > ahead));
    }

    #[test]
    fn reinstalled_addon_is_not_pushed_as_deleted_too() {
        let s = Store::open_in_memory().unwrap();
        let addon: crate::Addon = serde_json::from_value(serde_json::json!({
            "transportUrl": "https://a.example/manifest.json",
            "manifest": { "id": "a", "version": "1.0.0", "name": "A", "resources": [], "types": [] }
        }))
        .unwrap();
        s.upsert_addon(&addon).unwrap();
        s.remove_addon(&addon.transport_url).unwrap();
        s.upsert_addon(&addon).unwrap();
        let out = s.outbox().unwrap();
        let keys: Vec<_> = out
            .addons
            .iter()
            .filter(|a| a.transport_url == addon.transport_url)
            .collect();
        assert_eq!(keys.len(), 1);
        assert!(!keys[0].deleted);
        // Same for library items re-added after a removal.
        s.add_to_library(DEFAULT_PROFILE, "tt1", "movie", "One", None)
            .unwrap();
        s.remove_from_library(DEFAULT_PROFILE, "tt1").unwrap();
        s.add_to_library(DEFAULT_PROFILE, "tt1", "movie", "One", None)
            .unwrap();
        assert_eq!(
            s.outbox()
                .unwrap()
                .library
                .iter()
                .filter(|l| l.meta_id == "tt1")
                .count(),
            1
        );
    }

    #[test]
    fn first_sign_in_merges_profiles_with_the_same_name() {
        let s = Store::open_in_memory().unwrap();
        let ana = s.create_profile("Ana", "#fff", None).unwrap();
        s.add_to_library(ana.id, "tt1", "movie", "One", None)
            .unwrap();
        let remote = vec![ProfileRow {
            uid: "remote-ana".into(),
            name: "ana".into(),
            color: "#000".into(),
            avatar: None,
            position: 1,
            updated_at: 10,
            deleted: false,
        }];
        s.apply_profiles(&remote).unwrap();
        s.merge_same_name_profiles(&remote).unwrap();
        let names: Vec<_> = s.profiles().unwrap().into_iter().map(|p| p.name).collect();
        assert_eq!(
            names
                .iter()
                .filter(|n| n.eq_ignore_ascii_case("ana"))
                .count(),
            1
        );
        let merged = s.id_of("remote-ana").unwrap().unwrap();
        assert_eq!(s.library(merged).unwrap().len(), 1);
    }
}
