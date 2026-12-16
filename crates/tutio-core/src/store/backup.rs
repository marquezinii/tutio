//! Import and export: merging someone's data into a profile and the portable backup file.

use std::collections::BTreeMap;

use super::{
    AddonEntry, BACKUP_FORMAT, Backup, MergeCounts, ProfileData, Store, is_device_secret, now,
};
use crate::error::Result;
impl Store {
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::LibraryItem;
    use crate::store::tests::{P, progress};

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
}
