//! The records the store hands out and takes in, and the portable backup format.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::taste::Opinion;
use crate::viewing::ViewingData;

/// One person's space in a household: their own library, progress and seen marks.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    /// This device's id for the profile. It differs between devices, so it may key only what
    /// never leaves this one.
    pub id: i64,
    /// The id the profile travels by (sync, the main profile setting).
    pub uid: String,
    pub name: String,
    pub color: String,
    /// Built-in avatar id (e.g. `a07`), or `initial` for the letter on the colour;
    /// `None` lets the app draw one at random until somebody picks.
    #[serde(default)]
    pub avatar: Option<String>,
    pub position: i64,
    /// Choosing this profile asks its PIN (set on the account's web page). The hash itself
    /// never leaves the core.
    #[serde(default)]
    pub locked: bool,
    /// A kids profile (set on the account's web page): sees only titles rated for children,
    /// and can't manage add-ons, other profiles or the account. Never true for the main profile.
    #[serde(default)]
    pub kids: bool,
}

/// A title a profile keeps for later.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LibraryItem {
    pub meta_id: String,
    pub meta_type: String,
    pub name: String,
    pub poster: Option<String>,
    pub added_at: i64,
}

/// One of a profile's own lists (`store/lists.rs`), with how many titles it holds.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CustomList {
    pub uid: String,
    pub name: String,
    pub position: i64,
    pub items: i64,
}

/// A list as a backup carries it: by name, with its titles.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ListData {
    pub name: String,
    #[serde(default)]
    pub items: Vec<LibraryItem>,
}

/// The position a profile reached in one video.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    /// The video itself: an episode's id for a series, the title's id for a movie.
    pub video_id: String,
    /// The title the video belongs to ("continue watching" shows one card per title).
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

/// Share of a video after which it counts as finished: credits usually start there. The SQL in
/// `progress.rs` binds this value; the interface keeps the same number (`FINISHED` in
/// `packages/ui/src/lib/episodes.ts`).
pub const FINISHED_AT: f64 = 0.92;

impl Progress {
    /// Considered finished once [`FINISHED_AT`] has been watched.
    pub fn is_finished(&self) -> bool {
        self.duration_secs > 0.0 && self.position_secs / self.duration_secs >= FINISHED_AT
    }
}

/// "Seen" mark for a movie, a whole series or a single episode (`item_id` is the video id).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SeenMark {
    pub item_id: String,
    pub meta_id: String,
    pub meta_type: String,
    pub name: String,
    /// Unix seconds. `0` means "now" when saving.
    #[serde(default)]
    pub marked_at: i64,
}

/// What a profile said about a title on the Discover page: one it likes, or "not interested".
/// Kept on this device (no sync) and in backups.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TasteMark {
    pub meta_id: String,
    pub meta_type: String,
    pub name: String,
    #[serde(default)]
    pub poster: Option<String>,
    pub opinion: Opinion,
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
    pub watched: Vec<SeenMark>,
    /// The profile's own lists. Absent in backups from before they existed.
    #[serde(default)]
    pub lists: Vec<ListData>,
    /// What the profile said about titles on the Discover page. Absent in backups from before
    /// it existed, and when it said nothing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub taste: Vec<TasteMark>,
    /// What the profile chose for itself: its language, audio, subtitles and the next episode
    /// (`store::prefs`). Absent in backups from before it was the profile's, and when it chose
    /// nothing.
    #[serde(default, skip_serializing_if = "serde_json::Map::is_empty")]
    pub prefs: serde_json::Map<String, serde_json::Value>,
    /// How long the profile watched each title, by day (`store::viewing`). Absent in backups
    /// from before it was kept, and when there is none.
    #[serde(default, skip_serializing_if = "ViewingData::is_empty")]
    pub viewing: ViewingData,
}

/// An add-on as a backup lists it: its address and whether it was switched on.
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

/// What [`Backup::format`] says in every backup file Tutio writes.
pub const BACKUP_FORMAT: &str = "tutio-backup";

/// What an import changed, for the confirmation shown to the person.
#[derive(Debug, Clone, Copy, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MergeCounts {
    pub library: usize,
    pub progress: usize,
    pub watched: usize,
    /// Titles put in lists.
    pub lists: usize,
    /// Lists there was no room for, or not for all their titles (R-LIB-8).
    pub lists_left_out: usize,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::tests::progress;

    fn at(position_secs: f64, duration_secs: f64) -> Progress {
        Progress {
            duration_secs,
            ..progress("tt1", "tt1", position_secs)
        }
    }

    /// Finished from 92% on (where the credits usually start); an unknown length never is.
    #[test]
    fn a_title_counts_as_finished_from_92_percent() {
        assert!(at(92.0, 100.0).is_finished());
        assert!(at(100.0, 100.0).is_finished());
        assert!(at(150.0, 100.0).is_finished(), "past the end too");
        assert!(!at(91.9, 100.0).is_finished());
        assert!(!at(0.0, 100.0).is_finished());
        assert!(!at(50.0, 0.0).is_finished(), "no duration known");
        assert!(!at(50.0, -1.0).is_finished());
    }

    /// The backup file's shape is a public contract: files written by any version must load.
    #[test]
    fn the_backup_file_uses_camel_case_and_tolerates_missing_parts() {
        let minimal = r#"{"format":"tutio-backup","version":1,"exportedAt":7,"addons":[],
            "profiles":[{"name":"Ana"}]}"#;
        let b: Backup = serde_json::from_str(minimal).unwrap();
        assert!(b.settings.is_empty());
        let ana = &b.profiles[0];
        assert_eq!(ana.color, None);
        assert!(ana.library.is_empty() && ana.progress.is_empty() && ana.watched.is_empty());

        // Older progress rows have no artwork, date or stream.
        let p: Progress = serde_json::from_str(
            r#"{"videoId":"v","metaId":"m","metaType":"movie","name":"N","poster":null,
                "positionSecs":1.0,"durationSecs":2.0}"#,
        )
        .unwrap();
        assert_eq!((p.background, p.updated_at, p.stream), (None, 0, None));
        let w: SeenMark =
            serde_json::from_str(r#"{"itemId":"i","metaId":"m","metaType":"movie","name":"N"}"#)
                .unwrap();
        assert_eq!(w.marked_at, 0);

        let json = serde_json::to_value(Backup {
            format: BACKUP_FORMAT.into(),
            version: 1,
            exported_at: 7,
            ..Default::default()
        })
        .unwrap();
        assert_eq!(
            json,
            serde_json::json!({"format":"tutio-backup","version":1,"exportedAt":7,
                "addons":[],"profiles":[],"settings":{}})
        );
    }

    /// Add-ons and profiles are the backup itself: a file without them is not a backup.
    #[test]
    fn a_backup_without_addons_or_profiles_is_refused() {
        assert!(
            serde_json::from_str::<Backup>(
                r#"{"format":"tutio-backup","version":1,"exportedAt":7,"profiles":[]}"#
            )
            .is_err()
        );
        assert!(
            serde_json::from_str::<Backup>(
                r#"{"format":"tutio-backup","version":1,"exportedAt":7,"addons":[]}"#
            )
            .is_err()
        );
    }
}
