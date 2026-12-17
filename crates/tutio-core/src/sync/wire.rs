//! The types that travel between this device and the sync backend: the backend's address,
//! the signed-in session, and one row type per synced table.

use serde::{Deserialize, Serialize};

use super::now;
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
