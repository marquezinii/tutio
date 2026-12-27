//! Import and export: merging someone's data into a profile and the portable backup file.

use std::collections::BTreeMap;

use rusqlite::params;

use super::{
    AddonEntry, BACKUP_FORMAT, Backup, LibraryItem, ListData, MergeCounts, ProfileData, Progress,
    SeenMark, Store, TasteMark, now, sane_date,
};
use crate::error::Result;

impl Store {
    /// Merge someone's data, from a backup, into `profile`. Existing positions only move forward
    /// in time: a progress row wins only when it is newer than the local one, and than the seen
    /// mark of a video that has no position any more (a finished one's is forgotten). What was
    /// removed here comes back: a backup is how.
    pub fn merge_profile_data(&self, profile: i64, data: &ProfileData) -> Result<MergeCounts> {
        self.atomically(|| self.merge_inner(profile, data, true))
    }

    /// The same for data from another app, which knows nothing of what was done here: a position
    /// or a seen mark from before it was removed here stays removed (R-IMP-2). Library titles do
    /// come back: the other app dates one by when it was first added there, however many times it
    /// was added again.
    pub fn import_profile_data(&self, profile: i64, data: &ProfileData) -> Result<MergeCounts> {
        self.atomically(|| self.merge_inner(profile, data, false))
    }

    fn merge_inner(
        &self,
        profile: i64,
        data: &ProfileData,
        removed_comes_back: bool,
    ) -> Result<MergeCounts> {
        let removed_since = |kind: &str, key: &str, at: i64| -> Result<bool> {
            let removed = self.stone_at(profile, kind, key)?;
            Ok(!removed_comes_back && removed.is_some_and(|date| date >= at))
        };
        let mut counts = MergeCounts::default();
        // Dates come from a file: kept within what later changes can count on.
        for item in &data.library {
            let item = LibraryItem {
                added_at: sane_date(item.added_at),
                ..item.clone()
            };
            self.put_library(profile, &item)?;
            counts.library += 1;
        }
        for p in &data.progress {
            let p = Progress {
                position_secs: p.position_secs.max(0.0),
                duration_secs: p.duration_secs.max(0.0),
                updated_at: sane_date(p.updated_at),
                // Backups carry none (`Progress::stream`): one written into a file would be
                // what "Continue watching" plays, instead of a source from the person's add-ons.
                stream: None,
                ..p.clone()
            };
            let newer = match self.progress(profile, &p.video_id)? {
                Some(local) => p.updated_at > local.updated_at,
                None => {
                    let seen = self.date_of(
                        "SELECT marked_at FROM watched WHERE profile_id = ?1 AND item_id = ?2",
                        params![profile, p.video_id],
                    )?;
                    seen.is_none_or(|date| date < p.updated_at)
                        && !removed_since("progress", &p.video_id, p.updated_at)?
                }
            };
            if newer {
                self.save_progress(profile, &p)?;
                counts.progress += 1;
            }
        }
        for w in &data.watched {
            let w = SeenMark {
                marked_at: sane_date(w.marked_at),
                ..w.clone()
            };
            if removed_since("watched", &w.item_id, w.marked_at)? {
                continue;
            }
            self.mark_seen(profile, &w)?;
            counts.watched += 1;
        }
        // What was said on the Discover page: the newer opinion of a title stays.
        for mark in &data.taste {
            let mark = TasteMark {
                marked_at: sane_date(mark.marked_at),
                ..mark.clone()
            };
            self.merge_taste_mark(profile, &mark)?;
        }
        self.restore_viewing(profile, &data.viewing)?;
        // Lists join one of the same name, else a new one (while the profile has room).
        for list in &data.lists {
            let Ok(name) = crate::store::list_name(&list.name) else {
                continue;
            };
            let found = self
                .lists(profile)?
                .into_iter()
                .find(|l| crate::store::same_profile_name(&l.name, &name));
            let uid = match found {
                Some(l) => l.uid,
                None => match self.create_list(profile, &name) {
                    Ok(l) => l.uid,
                    Err(crate::error::Error::Invalid(_)) => {
                        counts.lists_left_out += 1;
                        continue;
                    }
                    Err(e) => return Err(e),
                },
            };
            for item in &list.items {
                let item = LibraryItem {
                    added_at: sane_date(item.added_at),
                    ..item.clone()
                };
                match self.add_to_list(profile, &uid, &item) {
                    Ok(()) => counts.lists += 1,
                    // Full: the rest of the file's titles wait for room.
                    Err(crate::error::Error::Invalid(_)) => {
                        counts.lists_left_out += 1;
                        break;
                    }
                    Err(e) => return Err(e),
                }
            }
        }
        Ok(counts)
    }

    /// Everything on this device a backup carries: the profiles with their data, the add-ons
    /// and the settings that mean something on another device. Sources never go in
    /// (`all_progress` leaves them out), nor the sign-in.
    pub fn export(&self) -> Result<Backup> {
        let mut profiles = Vec::new();
        for p in self.profiles()? {
            profiles.push(ProfileData {
                name: p.name,
                color: Some(p.color),
                avatar: p.avatar,
                position: Some(p.position),
                library: self.library(p.id)?,
                progress: self.all_progress(p.id)?,
                watched: self.all_seen_marks(p.id)?,
                lists: self
                    .lists(p.id)?
                    .into_iter()
                    .map(|l| {
                        Ok(ListData {
                            items: self.list_items(p.id, &l.uid)?,
                            name: l.name,
                        })
                    })
                    .collect::<Result<_>>()?,
                taste: self.taste_marks(p.id)?,
                prefs: self.profile_prefs(p.id)?,
                viewing: self.export_viewing(p.id)?,
            });
        }
        let mut settings = BTreeMap::new();
        let mut stmt = self.conn.prepare("SELECT key, value FROM settings")?;
        for row in stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
            let (k, v) = row?;
            // Never sign-in tokens or sync bookkeeping in a file people pass around, nor what
            // only means something on this device (`keys::travels_in_backup`).
            if crate::keys::travels_in_backup(&k) {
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
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::store::tests::{P, progress};

    /// Dates in a backup (or a Nuvio import) far in the future once overflowed the "one
    /// second later" arithmetic of the next local change into values SQLite stores as REAL:
    /// exports, backups and "continue watching" failed for that profile from then on.
    #[test]
    fn dates_from_a_backup_cannot_overflow_later_changes() {
        let s = Store::open_in_memory().unwrap();
        let mut p = progress("tt1", "tt1:1:1", 10.0);
        p.updated_at = i64::MAX;
        let data = ProfileData {
            name: "x".into(),
            library: vec![LibraryItem {
                meta_id: "tt2".into(),
                meta_type: "movie".into(),
                name: "Two".into(),
                poster: None,
                added_at: i64::MAX,
            }],
            progress: vec![p],
            watched: vec![SeenMark {
                item_id: "tt3".into(),
                meta_id: "tt3".into(),
                meta_type: "movie".into(),
                name: "Three".into(),
                marked_at: i64::MAX,
            }],
            ..Default::default()
        };
        s.merge_profile_data(P, &data).unwrap();
        // The next local changes on those titles.
        s.save_progress(P, &progress("tt1", "tt1:1:1", 20.0))
            .unwrap();
        s.unmark_seen(P, "tt3").unwrap();
        s.mark_seen(
            P,
            &SeenMark {
                item_id: "tt3".into(),
                meta_id: "tt3".into(),
                meta_type: "movie".into(),
                name: "Three".into(),
                marked_at: 0,
            },
        )
        .unwrap();
        s.remove_from_library(P, "tt2").unwrap();
        s.add_to_library(P, "tt2", "movie", "Two", None).unwrap();
        assert!(s.export().is_ok());
        assert!(s.continue_watching(P, 5).is_ok());
        assert!(s.progress(P, "tt1:1:1").is_ok());
    }

    /// A file can't choose what plays: a source written into it is left out, and the one this
    /// device remembers stays.
    #[test]
    fn a_backup_never_brings_a_source_to_play() {
        let s = Store::open_in_memory().unwrap();
        let mut kept = progress("tt1", "tt1", 10.0);
        kept.stream = Some(r#"{"url":"https://cdn/mine"}"#.into());
        kept.updated_at = 100;
        s.save_progress(P, &kept).unwrap();
        let from_file = |id: &str| {
            let mut p = progress(id, id, -30.0);
            p.stream = Some(r#"{"url":"https://elsewhere/x.mp4"}"#.into());
            p.updated_at = i64::MAX;
            p
        };
        let data = ProfileData {
            progress: vec![from_file("tt1"), from_file("tt2")],
            ..Default::default()
        };
        s.merge_profile_data(P, &data).unwrap();
        let one = s.progress(P, "tt1").unwrap().unwrap();
        assert_eq!(one.stream, kept.stream);
        assert_eq!(
            one.position_secs, 0.0,
            "a place before the start is the start"
        );
        assert_eq!(s.progress(P, "tt2").unwrap().unwrap().stream, None);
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
    fn a_backup_keeps_avatars_positions_and_switched_off_addons() {
        let s = Store::open_in_memory().unwrap();
        let kid = s.create_profile("Kid", "#ff0000", Some("a07")).unwrap();
        s.upsert_addon(&crate::Addon {
            transport_url: "https://off/manifest.json".into(),
            manifest: serde_json::from_value(serde_json::json!({"id": "off", "name": "off"}))
                .unwrap(),
            enabled: true,
        })
        .unwrap();
        s.set_addon_enabled("https://off/manifest.json", false)
            .unwrap();
        let json = serde_json::to_string(&s.export().unwrap()).unwrap();
        let back: Backup = serde_json::from_str(&json).unwrap();
        assert_eq!(back.version, 1);
        let kid_data = back.profiles.iter().find(|p| p.name == "Kid").unwrap();
        assert_eq!(kid_data.avatar.as_deref(), Some("a07"));
        assert_eq!(kid_data.position, Some(kid.position));
        assert_eq!(
            back.addons,
            [AddonEntry {
                transport_url: "https://off/manifest.json".into(),
                enabled: false
            }]
        );

        // Restored on another device, where the profile already exists with no avatar.
        let other = Store::open_in_memory().unwrap();
        let there = other.create_profile("Kid", "#ff0000", None).unwrap();
        other.restore_profile_look(there.id, kid_data).unwrap();
        let got = other
            .profiles()
            .unwrap()
            .into_iter()
            .find(|p| p.id == there.id)
            .unwrap();
        assert_eq!(
            (got.avatar.as_deref(), got.position),
            (Some("a07"), kid.position)
        );
    }

    #[test]
    fn backups_from_before_avatars_still_load() {
        let old = r##"{"format":"tutio-backup","version":1,"exportedAt":5,
            "addons":[{"transportUrl":"https://a/manifest.json"}],
            "profiles":[{"name":"Ana","color":"#fff","library":[],"progress":[],"watched":[]}]}"##;
        let b: Backup = serde_json::from_str(old).unwrap();
        assert_eq!(b.profiles[0].avatar, None);
        assert_eq!(b.profiles[0].position, None);
        assert!(
            b.addons[0].enabled,
            "older backups only listed add-ons that were on"
        );

        // Nothing in the backup to restore: the profile keeps what it has.
        let s = Store::open_in_memory().unwrap();
        let ana = s.create_profile("Ana", "#fff", Some("a03")).unwrap();
        s.restore_profile_look(ana.id, &b.profiles[0]).unwrap();
        let got = s.profiles().unwrap().into_iter().find(|p| p.id == ana.id);
        assert_eq!(got.unwrap().avatar.as_deref(), Some("a03"));
    }

    /// A series left between episodes, as a sync leaves it: episode 4 finished (its position
    /// forgotten, its seen mark kept), episode 5 queued.
    fn between_episodes(old: Progress) -> (Store, ProfileData) {
        let s = Store::open_in_memory().unwrap();
        for (id, pos, at) in [("tt1:1:4", 96.0, 2_000), ("tt1:1:5", 0.0, 2_001)] {
            s.save_progress(
                P,
                &Progress {
                    updated_at: at,
                    ..progress(id, "tt1", pos)
                },
            )
            .unwrap();
        }
        assert_eq!(s.prune_finished_progress().unwrap(), 1);
        assert!(s.progress(P, "tt1:1:4").unwrap().is_none());
        let data = ProfileData {
            progress: vec![old],
            ..Default::default()
        };
        (s, data)
    }

    fn on_the_row(s: &Store) -> Vec<String> {
        let row = s.continue_watching(P, 5).unwrap();
        row.into_iter().map(|p| p.video_id).collect()
    }

    /// An older file knows episode 4 halfway, or just finished: neither sends the series back to
    /// it, nor takes it off the row (R-IMP-2). Another app's data does no better.
    #[test]
    fn an_older_position_of_a_finished_episode_changes_nothing() {
        for (pos, at) in [(40.0, 1_000), (96.0, 2_000)] {
            let old = Progress {
                updated_at: at,
                ..progress("tt1:1:4", "tt1", pos)
            };
            let (s, data) = between_episodes(old.clone());
            assert_eq!(s.merge_profile_data(P, &data).unwrap().progress, 0);
            assert_eq!(on_the_row(&s), ["tt1:1:5"], "restored, at {pos}");
            let (s, data) = between_episodes(old);
            assert_eq!(s.import_profile_data(P, &data).unwrap().progress, 0);
            assert_eq!(on_the_row(&s), ["tt1:1:5"], "imported, at {pos}");
        }
        // Started again after that: it is newer than the mark.
        let (s, data) = between_episodes(Progress {
            updated_at: 3_000,
            ..progress("tt1:1:4", "tt1", 40.0)
        });
        assert_eq!(s.merge_profile_data(P, &data).unwrap().progress, 1);
        assert_eq!(on_the_row(&s), ["tt1:1:4"]);
    }

    /// Taken off Continue watching, or no longer marked as seen: another app, which never heard
    /// of it, doesn't bring it back; a backup does. What was watched there since comes in.
    #[test]
    fn what_was_removed_here_comes_back_from_a_backup_only() {
        let film = |id: &str| SeenMark {
            item_id: id.into(),
            meta_id: id.into(),
            meta_type: "movie".into(),
            name: id.into(),
            marked_at: 1_000,
        };
        let old = Progress {
            updated_at: 1_000,
            ..progress("tt1", "tt1", 40.0)
        };
        let removed = || {
            let s = Store::open_in_memory().unwrap();
            s.save_progress(P, &old).unwrap();
            s.remove_from_continue_watching(P, "tt1").unwrap();
            s.mark_seen(P, &film("tt2")).unwrap();
            s.unmark_seen(P, "tt2").unwrap();
            s
        };
        let data = ProfileData {
            progress: vec![old.clone()],
            watched: vec![film("tt2")],
            ..Default::default()
        };
        let s = removed();
        let counts = s.import_profile_data(P, &data).unwrap();
        assert_eq!((counts.progress, counts.watched), (0, 0));
        assert!(on_the_row(&s).is_empty() && !s.is_seen(P, "tt2").unwrap());

        let s = removed();
        let counts = s.merge_profile_data(P, &data).unwrap();
        assert_eq!((counts.progress, counts.watched), (1, 1));
        assert_eq!(on_the_row(&s), ["tt1"]);
        assert!(s.is_seen(P, "tt2").unwrap());

        let s = removed();
        let later = now() + 60;
        let since = ProfileData {
            progress: vec![Progress {
                updated_at: later,
                ..old.clone()
            }],
            watched: vec![SeenMark {
                marked_at: later,
                ..film("tt2")
            }],
            ..Default::default()
        };
        s.import_profile_data(P, &since).unwrap();
        assert_eq!(on_the_row(&s), ["tt1"]);
        assert!(s.is_seen(P, "tt2").unwrap());
    }

    /// Lists there is no room for (R-LIB-8) are told, not dropped in silence.
    #[test]
    fn lists_that_do_not_fit_are_counted() {
        use crate::store::MAX_LISTS;
        let s = Store::open_in_memory().unwrap();
        for i in 0..MAX_LISTS {
            s.create_list(P, &format!("L{i}")).unwrap();
        }
        let list = |name: &str| ListData {
            name: name.into(),
            items: vec![],
        };
        let data = ProfileData {
            lists: vec![list("L3"), list("One more"), list("And another")],
            ..Default::default()
        };
        let counts = s.merge_profile_data(P, &data).unwrap();
        assert_eq!((counts.lists, counts.lists_left_out), (0, 2));
    }

    #[test]
    fn lists_travel_in_a_backup_and_merge_by_name() {
        let s = Store::open_in_memory().unwrap();
        let list = s.create_list(P, "Weekend").unwrap();
        let item = LibraryItem {
            meta_id: "tt1".into(),
            meta_type: "movie".into(),
            name: "One".into(),
            poster: None,
            added_at: 5,
        };
        s.add_to_list(P, &list.uid, &item).unwrap();
        let backup = s.export().unwrap();
        assert_eq!(backup.profiles[0].lists[0].name, "Weekend");
        assert_eq!(
            backup.profiles[0].lists[0].items,
            std::slice::from_ref(&item)
        );
        // Restored on another device, twice: one list, one title.
        let other = Store::open_in_memory().unwrap();
        for _ in 0..2 {
            other.merge_profile_data(P, &backup.profiles[0]).unwrap();
        }
        let lists = other.lists(P).unwrap();
        assert_eq!((lists.len(), lists[0].items), (1, 1));
        // A file from before lists reads as none.
        let old: ProfileData = serde_json::from_str(r#"{"name":"Ana"}"#).unwrap();
        assert!(old.lists.is_empty());
    }

    /// Each person's language and subtitles go inside them, never under a uid that means nothing
    /// on another device.
    #[test]
    fn a_persons_preferences_travel_inside_them() {
        let s = Store::open_in_memory().unwrap();
        s.set_setting(crate::keys::LANGUAGE, "en").unwrap();
        s.choose_language(P, "pt-BR").unwrap();
        let changes = serde_json::json!({"subScale": 1.5, "volume": 70});
        s.save_player_prefs(P, changes.as_object().unwrap().clone())
            .unwrap();
        s.create_profile("Ana", "#fff", None).unwrap();
        let json = serde_json::to_string(&s.export().unwrap()).unwrap();
        assert!(!json.contains("account.prefs"), "{json}");
        let back: Backup = serde_json::from_str(&json).unwrap();
        assert_eq!(
            serde_json::to_string(&back.profiles[0].prefs).unwrap(),
            r#"{"lang":"pt-BR","subScale":1.5}"#
        );
        assert!(back.profiles[1].prefs.is_empty());

        let other = Store::open_in_memory().unwrap();
        let changes = serde_json::json!({"subBold": true, "subScale": 3});
        other
            .save_player_prefs(P, changes.as_object().unwrap().clone())
            .unwrap();
        let prefs = back.profiles[0].prefs.clone();
        other.save_profile_prefs(P, prefs).unwrap();
        assert_eq!(
            serde_json::to_string(&other.profile_prefs(P).unwrap()).unwrap(),
            r#"{"lang":"pt-BR","subBold":true,"subScale":1.5}"#,
            "what the file says comes back; the rest stays"
        );
    }

    /// A backup carries no PIN (R-SET-3): PINs belong to the account and its web page, and a
    /// file people pass around would hand anyone the hash, which gives the PIN away in seconds.
    #[test]
    fn a_backup_carries_no_pin_nor_kids_mark() {
        let s = Store::open_in_memory().unwrap();
        let hash = crate::store::hash_pin("1234", &[5; 16], 1_000);
        let kid = s.create_profile("Kid", "#fff", None).unwrap().id;
        s.set_account_pin(P, Some(&hash)).unwrap();
        s.set_account_kids(kid, true).unwrap();
        let json = serde_json::to_string(&s.export().unwrap()).unwrap();
        assert!(
            !json.contains("pbkdf2") && !json.contains("\"pin\"") && !json.contains("kids"),
            "{json}"
        );
    }
}
