//! Local-first persistence (SQLite). Everything the app needs works offline.
//!
//! Every per-person table is scoped by profile. Rows carry `updated_at` and deletions
//! leave a tombstone, so an optional cloud sync can later exchange only what changed.

mod addons;
mod backup;
mod cache;
mod library;
mod migrations;
mod model;
mod profiles;
mod progress;
mod settings;
mod watched;

pub use model::{
    AddonEntry, BACKUP_FORMAT, Backup, LibraryItem, MergeCounts, Profile, ProfileData, Progress,
    WatchedItem,
};

use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OptionalExtension, params};

use crate::error::Result;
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

pub struct Store {
    pub(crate) conn: Connection,
}

impl Store {
    /// Record a deletion. Call it before deleting the row: the deletion is dated after the
    /// row's own date even when this device's clock runs behind the one that wrote the row,
    /// or the cloud (last writer wins) would keep the row.
    pub(crate) fn tombstone(&self, profile: i64, kind: &str, key: &str) -> Result<()> {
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
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) const P: i64 = DEFAULT_PROFILE;

    pub(super) fn progress(video: &str, meta: &str, pos: f64) -> Progress {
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
}
