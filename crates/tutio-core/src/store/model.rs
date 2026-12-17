//! The records the store hands out and takes in, and the portable backup format.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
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
    /// The picked avatar (see [`Profile::avatar`]). Absent in backups from before it was kept.
    #[serde(default)]
    pub avatar: Option<String>,
    /// Place in the profile list. Absent in backups from before it was kept.
    #[serde(default)]
    pub position: Option<i64>,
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
