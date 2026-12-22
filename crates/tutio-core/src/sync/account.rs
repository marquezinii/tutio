//! Joining and leaving an account: uploading a device's whole state, adopting or merging
//! profiles on first sign-in, and forgetting the account on sign-out.

use rusqlite::params;

use super::ProfileRow;
use crate::error::Result;
use crate::keys;
use crate::store::Store;

impl Store {
    /// Mark everything as changed so a freshly signed-in device uploads its whole state.
    pub fn mark_all_dirty(&self) -> Result<()> {
        for table in [
            "profiles",
            "library",
            "progress",
            "watched",
            "lists",
            "list_items",
            "addons",
            "tombstones",
        ] {
            self.conn
                .execute(&format!("UPDATE {table} SET dirty = 1"), [])?;
        }
        self.conn.execute(
            "UPDATE settings SET dirty = 1, updated_at = MAX(updated_at, 1)
             WHERE key LIKE ?1 || '%'",
            [keys::ACCOUNT_PREFIX],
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
        for table in crate::store::PER_PROFILE_TABLES {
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
             DELETE FROM list_items; DELETE FROM lists;
             DELETE FROM tombstones; DELETE FROM tracker_queue; DELETE FROM tracker_accounts;
             DELETE FROM taste_marks; DELETE FROM taste_pool; DELETE FROM title_facts;
             DELETE FROM profiles;",
        )?;
        tx.execute(
            "DELETE FROM settings WHERE key LIKE ?1 || '%' OR key LIKE ?2 || '%'
               OR key LIKE ?3 || '%' OR key LIKE ?4 || '%'
               OR key LIKE ?5 || '%' OR key = ?6",
            [
                keys::CURSOR_PREFIX,
                keys::PENDING_ADDONS_PREFIX,
                keys::JOINED_PREFIX,
                keys::ACCOUNT_PREFIX,
                keys::SUBS_CHOICE_PREFIX,
                keys::ACTIVE_PROFILE,
            ],
        )?;
        tx.execute(
            "INSERT INTO profiles (id, name, color, position, created_at, updated_at)
             VALUES (?1, ?2, ?3, 0, strftime('%s','now'), strftime('%s','now'))",
            params![
                crate::store::SEEDED_PROFILE,
                default_name,
                crate::store::PROFILE_COLOR
            ],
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
    pub(super) fn merge_same_name_profiles(&self, remote: &[ProfileRow]) -> Result<()> {
        let live: Vec<&ProfileRow> = remote.iter().filter(|r| !r.deleted).collect();
        for local in self.profiles()? {
            if live.iter().any(|r| r.uid == local.uid) {
                continue;
            }
            let Some(target) = live
                .iter()
                .find(|r| crate::store::same_profile_name(&r.name, &local.name))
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
            }
            // Lists have random uids: the local profile's lists simply join the target's.
            for table in ["lists", "list_items"] {
                self.conn.execute(
                    &format!(
                        "UPDATE OR IGNORE {table} SET profile_id = ?1, dirty = 1 WHERE profile_id = ?2"
                    ),
                    params![tid, src],
                )?;
            }
            // What it said on the Discover page is only here: it goes along too.
            self.conn.execute(
                "UPDATE OR IGNORE taste_marks SET profile_id = ?1 WHERE profile_id = ?2",
                params![tid, src],
            )?;
            self.conn.execute(
                "UPDATE OR IGNORE tombstones SET profile_id = ?1 WHERE profile_id = ?2",
                params![tid, src],
            )?;
            // What didn't move, because the target already had it, goes with the local profile.
            self.erase_profile(src)?;
        }
        Ok(())
    }

    /// Drop the empty default profile once the account's profiles have arrived.
    pub(super) fn drop_pristine_default(&self, default_uid: &str) -> Result<()> {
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::SEEDED_PROFILE;
    use crate::sync::tests::progress;

    #[test]
    fn signing_out_forgets_the_account_but_keeps_stock_addons() {
        let s = Store::open_in_memory().unwrap();
        let kids = s.create_profile("Kids", "#fff", None).unwrap();
        s.save_progress(kids.id, &progress("tt1:1:1", 30.0, 100))
            .unwrap();
        s.add_to_library(SEEDED_PROFILE, "tt9", "movie", "Nine", None)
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
            (SEEDED_PROFILE, "Me")
        );
        assert!(
            s.is_pristine().unwrap(),
            "the next account adopts its own profiles"
        );
        assert!(s.library(SEEDED_PROFILE).unwrap().is_empty());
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
    fn a_device_with_its_own_profiles_joins_without_passing_the_cap() {
        // The account has 5 profiles; this device has 6 of its own, one named like the
        // account's "Ana".
        let account = Store::open_in_memory().unwrap();
        account
            .update_profile(SEEDED_PROFILE, "Ana", "#8CA0C8", None)
            .unwrap();
        for n in ["B1", "B2", "B3", "B4"] {
            account.create_profile(n, "#8CA0C8", None).unwrap();
        }
        let remote = account.outbox().unwrap().profiles;

        let device = Store::open_in_memory().unwrap();
        device
            .update_profile(SEEDED_PROFILE, "ana", "#8CA0C8", None)
            .unwrap();
        device
            .add_to_library(SEEDED_PROFILE, "tt1", "movie", "Kept", None)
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
            pin: None,
            kids: false,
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
