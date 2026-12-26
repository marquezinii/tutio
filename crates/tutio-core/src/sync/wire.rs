//! The types that travel between this device and the sync backend: the backend's address,
//! the signed-in session, and one row type per synced table.

use serde::ser::SerializeStruct;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::now;
pub use crate::keys::ACCOUNT_PREFIX;

/// Where the sync backend lives (the project URL and its public "anon"/publishable key).
#[derive(Debug, Clone, PartialEq)]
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
    /// True from two minutes before the access token expires.
    pub fn needs_refresh(&self) -> bool {
        self.expires_at - now() < 120
    }
}

/// What one sync moved: pulled rows that changed something here (an add-on to install counts
/// once it is, in `Cycle::installed`) and rows sent to the account.
#[derive(Debug, Clone, Copy, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SyncReport {
    pub pulled: usize,
    pub pushed: usize,
}

/// What the shell must do with add-ons after a pull (installing needs the network and the
/// add-on client, which live outside the store).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AddonChanges {
    pub install: Vec<String>,
    /// Add-ons removed, switched or moved here by the pull.
    pub changed: usize,
}

// ---- wire rows -------------------------------------------------------------------

/// A date from the account, with room for the next changes: older versions did send dates far
/// in the future, and the server keeps whatever fits a `bigint`. Taken at the very end, the next
/// change ("one second later") overflowed into a number SQLite stores as REAL, and that
/// profile's history couldn't be read again.
///
/// The end is that far on purpose: the server settles changes by the dates it holds, so one
/// shortened here (as a backup's is, `sane_date`) would lose every later change without a word.
fn date<'de, D: Deserializer<'de>>(deserializer: D) -> Result<i64, D::Error> {
    i64::deserialize(deserializer).map(|at| at.clamp(0, i64::MAX / 2))
}

/// A place in an order, with room for the next ones: the server's column is an `integer`, and
/// refuses whatever is created after a row at its very end.
fn position<'de, D: Deserializer<'de>>(deserializer: D) -> Result<i64, D::Error> {
    const FAR: i64 = 1_000_000;
    i64::deserialize(deserializer).map(|at| at.clamp(-FAR, FAR))
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ProfileRow {
    pub uid: String,
    pub name: String,
    pub color: String,
    pub avatar: Option<String>,
    #[serde(deserialize_with = "position")]
    pub position: i64,
    #[serde(deserialize_with = "date")]
    pub updated_at: i64,
    pub deleted: bool,
    /// The PIN hash (`store/pin.rs`). Written only by the account's web page: read on every
    /// pull, never sent. A push leaves the column out, and the server's upsert only changes
    /// the columns it is sent, so no device (this version or an older one) can wipe it.
    #[serde(default, skip_serializing)]
    pub pin: Option<String>,
    /// A kids profile, marked on the account's web page: read, never sent, like `pin`.
    #[serde(default, skip_serializing)]
    pub kids: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LibraryRow {
    pub profile_uid: String,
    pub meta_id: String,
    pub meta_type: String,
    pub name: String,
    pub poster: Option<String>,
    #[serde(deserialize_with = "date")]
    pub added_at: i64,
    #[serde(deserialize_with = "date")]
    pub updated_at: i64,
    pub deleted: bool,
}

/// One of a profile's own lists (`store/lists.rs`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ListRow {
    pub profile_uid: String,
    pub uid: String,
    pub name: String,
    #[serde(deserialize_with = "position")]
    pub position: i64,
    #[serde(deserialize_with = "date")]
    pub updated_at: i64,
    pub deleted: bool,
}

/// A title in one of a profile's lists.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ListItemRow {
    pub profile_uid: String,
    pub list_uid: String,
    pub meta_id: String,
    pub meta_type: String,
    pub name: String,
    pub poster: Option<String>,
    #[serde(deserialize_with = "date")]
    pub added_at: i64,
    #[serde(deserialize_with = "date")]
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
    #[serde(deserialize_with = "date")]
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
    #[serde(deserialize_with = "date")]
    pub marked_at: i64,
    #[serde(deserialize_with = "date")]
    pub updated_at: i64,
    pub deleted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AddonRow {
    pub transport_url: String,
    #[serde(deserialize_with = "position")]
    pub position: i64,
    pub enabled: bool,
    #[serde(deserialize_with = "date")]
    pub updated_at: i64,
    pub deleted: bool,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct SettingRow {
    pub key: String,
    pub value: String,
    #[serde(deserialize_with = "date")]
    pub updated_at: i64,
}

/// A setting is never deleted, only a part of the viewing log nobody needs any more: its empty
/// row would take one of the account's few places for good. Every row says so either way (the
/// server takes a batch only when its rows have the same fields).
impl Serialize for SettingRow {
    fn serialize<S: Serializer>(&self, to: S) -> std::result::Result<S::Ok, S::Error> {
        let mut row = to.serialize_struct("SettingRow", 4)?;
        row.serialize_field("key", &self.key)?;
        row.serialize_field("value", &self.value)?;
        row.serialize_field("updated_at", &self.updated_at)?;
        let deleted = self.value.is_empty() && crate::keys::is_viewing(&self.key);
        row.serialize_field("deleted", &deleted)?;
        row.end()
    }
}

/// One list of rows per synced table: everything waiting to be pushed, or what one pull
/// brought.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Outbox {
    pub profiles: Vec<ProfileRow>,
    pub library: Vec<LibraryRow>,
    pub progress: Vec<ProgressRow>,
    pub watched: Vec<WatchedRow>,
    pub addons: Vec<AddonRow>,
    pub settings: Vec<SettingRow>,
    pub lists: Vec<ListRow>,
    pub list_items: Vec<ListItemRow>,
}

impl Outbox {
    pub fn len(&self) -> usize {
        self.profiles.len()
            + self.library.len()
            + self.progress.len()
            + self.watched.len()
            + self.addons.len()
            + self.settings.len()
            + self.lists.len()
            + self.list_items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn session(expires_at: i64) -> Session {
        Session {
            access_token: "a".into(),
            refresh_token: "r".into(),
            expires_at,
            user_id: "u".into(),
            email: "e@x".into(),
        }
    }

    /// The token is refreshed when it has two minutes or less left (or has already expired).
    #[test]
    fn a_session_is_refreshed_within_two_minutes_of_expiring() {
        assert!(!session(now() + 3_600).needs_refresh());
        assert!(!session(now() + 200).needs_refresh());
        assert!(session(now() + 100).needs_refresh());
        assert!(session(now() - 10).needs_refresh());
    }

    /// The rows go to the server as they are: their field names are the columns of the
    /// cloud tables (supabase/migrations), so renaming one breaks sync with every device.
    #[test]
    fn rows_travel_with_the_server_column_names() {
        let keys = |v: Value| -> Vec<String> {
            let mut k: Vec<_> = v.as_object().unwrap().keys().cloned().collect();
            k.sort();
            k
        };
        let profile = ProfileRow {
            uid: "u".into(),
            name: "Ana".into(),
            color: "#fff".into(),
            avatar: None,
            position: 0,
            updated_at: 1,
            deleted: false,
            pin: None,
            kids: false,
        };
        assert_eq!(
            serde_json::to_value(&profile).unwrap(),
            json!({"uid":"u","name":"Ana","color":"#fff","avatar":null,"position":0,
                   "updated_at":1,"deleted":false})
        );
        let library = LibraryRow {
            profile_uid: "u".into(),
            meta_id: "tt1".into(),
            meta_type: "movie".into(),
            name: "One".into(),
            poster: Some("p".into()),
            added_at: 1,
            updated_at: 2,
            deleted: true,
        };
        assert_eq!(
            keys(serde_json::to_value(&library).unwrap()),
            [
                "added_at",
                "deleted",
                "meta_id",
                "meta_type",
                "name",
                "poster",
                "profile_uid",
                "updated_at"
            ]
        );
        let progress = ProgressRow {
            profile_uid: "u".into(),
            video_id: "tt1:1:1".into(),
            meta_id: "tt1".into(),
            meta_type: "series".into(),
            name: "One".into(),
            poster: None,
            background: None,
            position_secs: 1.5,
            duration_secs: 3.0,
            updated_at: 2,
            deleted: false,
        };
        assert_eq!(
            keys(serde_json::to_value(&progress).unwrap()),
            [
                "background",
                "deleted",
                "duration_secs",
                "meta_id",
                "meta_type",
                "name",
                "position_secs",
                "poster",
                "profile_uid",
                "updated_at",
                "video_id"
            ]
        );
        let watched = WatchedRow {
            profile_uid: "u".into(),
            item_id: "tt1".into(),
            meta_id: "tt1".into(),
            meta_type: "movie".into(),
            name: "One".into(),
            marked_at: 1,
            updated_at: 2,
            deleted: false,
        };
        assert_eq!(
            keys(serde_json::to_value(&watched).unwrap()),
            [
                "deleted",
                "item_id",
                "marked_at",
                "meta_id",
                "meta_type",
                "name",
                "profile_uid",
                "updated_at"
            ]
        );
        let addon = AddonRow {
            transport_url: "https://a/manifest.json".into(),
            position: 0,
            enabled: true,
            updated_at: 1,
            deleted: false,
        };
        assert_eq!(
            keys(serde_json::to_value(&addon).unwrap()),
            [
                "deleted",
                "enabled",
                "position",
                "transport_url",
                "updated_at"
            ]
        );
        let setting = SettingRow {
            key: crate::keys::MAIN_PROFILE.into(),
            value: "u".into(),
            updated_at: 1,
        };
        assert_eq!(
            serde_json::to_value(&setting).unwrap(),
            json!({"key":"account.owner","value":"u","updated_at":1,"deleted":false})
        );
        // An empty part of the viewing log gives its place back (R-LIB-14).
        let unused = SettingRow {
            key: crate::keys::viewing_row("0a1b2c3d", 2027, 1),
            value: String::new(),
            updated_at: 1,
        };
        assert_eq!(serde_json::to_value(&unused).unwrap()["deleted"], true);
        assert!(
            crate::keys::MAIN_PROFILE.starts_with(ACCOUNT_PREFIX),
            "the owner is an account setting"
        );
    }

    /// The PIN hash is read from the account's rows (old servers have no such column) and
    /// never written to them.
    #[test]
    fn the_pin_is_read_never_sent() {
        let row = |extra: &str| -> ProfileRow {
            serde_json::from_str(&format!(
                r##"{{"uid":"u","name":"Ana","color":"#fff","avatar":null,"position":0,
                    "updated_at":1,"deleted":false{extra}}}"##
            ))
            .unwrap()
        };
        assert_eq!(row("").pin, None);
        assert_eq!(row(r#","pin":null"#).pin, None);
        let locked = row(r#","pin":"pbkdf2-sha256$1$a$b""#);
        assert_eq!(locked.pin.as_deref(), Some("pbkdf2-sha256$1$a$b"));
        assert!(serde_json::to_value(&locked).unwrap().get("pin").is_none());
        assert!(!locked.kids);
        let kid = row(r#","kids":true"#);
        assert!(kid.kids);
        assert!(serde_json::to_value(&kid).unwrap().get("kids").is_none());
    }

    /// The saved sign-in is kept in camelCase on the device: a rename would sign everybody out
    /// on update.
    #[test]
    fn the_saved_sign_in_reads_back() {
        let saved =
            r#"{"accessToken":"a","refreshToken":"r","expiresAt":5,"userId":"u","email":"e@x"}"#;
        assert_eq!(serde_json::from_str::<Session>(saved).unwrap(), session(5));
        assert_eq!(
            serde_json::to_value(SyncReport {
                pulled: 1,
                pushed: 2
            })
            .unwrap(),
            json!({"pulled":1,"pushed":2})
        );
    }

    #[test]
    fn the_outbox_counts_every_table() {
        let mut out = Outbox::default();
        assert!(out.is_empty());
        out.settings.push(SettingRow {
            key: "account.x".into(),
            value: "1".into(),
            updated_at: 1,
        });
        out.addons.push(AddonRow {
            transport_url: "https://a/manifest.json".into(),
            position: 0,
            enabled: true,
            updated_at: 1,
            deleted: false,
        });
        assert_eq!(out.len(), 2);
        assert!(!out.is_empty());
    }
}
