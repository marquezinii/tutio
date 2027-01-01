//! Joining and leaving an account: uploading a device's whole state, adopting or merging
//! profiles on first sign-in, and forgetting the account on sign-out.

use rusqlite::{OptionalExtension, params};

use super::ProfileRow;
use crate::error::Result;
use crate::keys;
use crate::store::Store;

impl Store {
    /// Mark everything as changed so a freshly signed-in device uploads its whole state.
    pub fn mark_all_dirty(&self) -> Result<()> {
        self.atomically(|| {
            for table in [
                "profiles",
                "library",
                "progress",
                "watched",
                "lists",
                "list_items",
                "addons",
                "tombstones",
                "viewing",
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
        })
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

    /// Whether something the account should have is on this device only (opinions about titles
    /// never sync, so they don't count). A sync that went through leaves rows behind too:
    /// profiles past the account's cap with their history, rows whose key (an add-on's address)
    /// the server has no room for, lists on a server that doesn't have them yet. Signing out
    /// would take them for good.
    pub fn has_unsent(&self) -> Result<bool> {
        for table in [
            "profiles",
            "library",
            "progress",
            "watched",
            "lists",
            "list_items",
            "addons",
        ] {
            let left: bool = self.conn.query_row(
                &format!("SELECT EXISTS (SELECT 1 FROM {table} WHERE dirty = 1)"),
                [],
                |r| r.get(0),
            )?;
            if left {
                return Ok(true);
            }
        }
        // The account's settings, a profile's preferences among them. Not the ones only the
        // account's page sets: the outbox never sends those, so they would wait forever.
        let mut stmt = self
            .conn
            .prepare("SELECT key FROM settings WHERE dirty = 1 AND key LIKE ?1 || '%'")?;
        let settings: Vec<String> = stmt
            .query_map([keys::ACCOUNT_PREFIX], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        if settings.iter().any(|key| !keys::set_on_account_page(key)) {
            return Ok(true);
        }
        // Only deletions can be left. Signing out would undo one: the account still has the item.
        Ok(!self.outbox()?.is_empty())
    }

    /// Signing out: everything that belongs to the account leaves this device, as on Netflix or
    /// Stremio. The account keeps its copy; signing in again brings it back. Without this, the
    /// next account signed in here would adopt (and upload) the previous one's profiles,
    /// history and add-ons (which can carry personal keys). Leaves one fresh default profile
    /// named `default_name` and the stock add-ons, so the device is "pristine" again. It stays in
    /// the language of whoever signed out, which is on the screen.
    ///
    /// What the device kept for itself about those add-ons and titles goes too (cached pages,
    /// what played from where, the rows hidden from Home): it holds the add-ons' addresses, and
    /// the next person's backup would carry them. So does the copy of the database an update
    /// took. The saved session goes in the same transaction: with it gone and the rest still
    /// here, whoever signed in next would send all of it to their own account.
    pub fn forget_account(&self, default_name: &str, keep_addons: &[&str]) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        if let Some(language) = self.language(self.starting_profile()?)? {
            self.set_setting(keys::LANGUAGE, &language)?;
        }
        tx.execute_batch(
            "DELETE FROM library; DELETE FROM progress; DELETE FROM watched;
             DELETE FROM list_items; DELETE FROM lists;
             DELETE FROM tombstones; DELETE FROM tracker_queue; DELETE FROM tracker_accounts;
             DELETE FROM taste_marks; DELETE FROM taste_pool; DELETE FROM title_facts;
             DELETE FROM viewing; DELETE FROM viewing_titles;
             DELETE FROM profiles;",
        )?;
        self.cache_clear()?;
        self.clear_source_history()?;
        tx.execute(
            "DELETE FROM settings WHERE key LIKE ?1 || '%' OR key LIKE ?2 || '%'
               OR key LIKE ?3 || '%' OR key LIKE ?4 || '%'
               OR key LIKE ?5 || '%' OR key LIKE ?6 || '%' OR key = ?7 OR key LIKE ?8 || '%'
               OR key IN (?9, ?10, ?11, ?12, ?13, ?14)",
            [
                keys::CURSOR_PREFIX,
                keys::PENDING_ADDONS_PREFIX,
                keys::JOINED_PREFIX,
                keys::ACCOUNT_PREFIX,
                keys::SUBS_CHOICE_PREFIX,
                keys::PIN_TRIES_PREFIX,
                keys::ACTIVE_PROFILE,
                keys::LANGUAGE_RATING_PREFIX,
                // A removed stock add-on is offered again, to whoever uses the device next.
                keys::DEFAULTS_CINEMETA,
                keys::DEFAULTS_OPENSUBTITLES,
                keys::SYNC_DEVICE,
                keys::SYNC_SESSION,
                keys::HOME,
                keys::TRACKER_CODES,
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
        self.remove_migration_copies();
        Ok(())
    }

    /// A profile of this device goes on as one of the account's: what is only here goes along
    /// (its connections to Trakt and SIMKL, its taste), what it chose for itself, and so does
    /// whoever is using it. Where `to` has its own already, that one stays; what each watched
    /// adds up.
    fn continue_profile_as(&self, from: i64, to: i64) -> Result<()> {
        self.hand_over_prefs(from, to)?;
        self.hand_over_viewing(from, to)?;
        for sql in [
            "UPDATE OR IGNORE tracker_accounts SET profile_id = ?1 WHERE profile_id = ?2",
            // Not the marks of a connection that didn't move: `to` has another person's.
            "UPDATE OR IGNORE tracker_queue SET profile_id = ?1 WHERE profile_id = ?2
               AND NOT EXISTS (SELECT 1 FROM tracker_accounts a
                               WHERE a.profile_id = ?2 AND a.service = tracker_queue.service)",
            "UPDATE OR IGNORE taste_marks SET profile_id = ?1 WHERE profile_id = ?2",
            "UPDATE OR IGNORE source_habits SET profile_id = ?1 WHERE profile_id = ?2",
        ] {
            self.conn.execute(sql, params![to, from])?;
        }
        if self.starting_profile()? == from {
            self.set_setting(keys::ACTIVE_PROFILE, &to.to_string())?;
        }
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
            self.conn.execute(
                "UPDATE OR IGNORE tombstones SET profile_id = ?1 WHERE profile_id = ?2",
                params![tid, src],
            )?;
            self.continue_profile_as(src, tid)?;
            // What didn't move, because the target already had it, goes with the local profile.
            self.erase_profile(src)?;
        }
        Ok(())
    }

    /// Drop the empty default profile once the account's profiles and settings have arrived: it
    /// goes on as the account's main profile.
    pub(super) fn drop_pristine_default(&self, default_uid: &str) -> Result<()> {
        // Once the account has it, it is one of the account's profiles: leave it.
        let default = self
            .conn
            .query_row(
                "SELECT id FROM profiles WHERE uid = ?1 AND in_cloud = 0",
                [default_uid],
                |r| r.get::<_, i64>(0),
            )
            .optional()?;
        let Some(default) = default else {
            return Ok(());
        };
        let named = self.setting(keys::MAIN_PROFILE)?;
        let all = self.profiles()?;
        let theirs = || all.iter().filter(|p| p.id != default);
        let Some(main) = theirs()
            .find(|p| Some(&p.uid) == named.as_ref())
            .or_else(|| theirs().next())
        else {
            return Ok(());
        };
        self.continue_profile_as(default, main.id)?;
        self.erase_profile(default)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::autopick::habits::Leaning;
    use crate::autopick::learn::Heard;
    use crate::health::{Event, Trouble, What};
    use crate::store::SEEDED_PROFILE;
    use crate::sync::tests::progress;

    /// What Settings calls "waiting to go to the account", and what makes signing out ask first.
    #[test]
    fn deletions_and_the_accounts_settings_are_unsent_until_they_go() {
        let s = Store::open_in_memory().unwrap();
        let sent = || s.mark_pushed(&s.outbox().unwrap()).unwrap();
        sent();
        assert!(!s.has_unsent().unwrap());
        // This device's own settings and secrets never go to the account.
        for (key, value) in [("player", "{}"), ("sync.session", "secret")] {
            s.set_setting(key, value).unwrap();
        }
        assert!(!s.has_unsent().unwrap());
        s.add_to_library(SEEDED_PROFILE, "tt1", "movie", "One", None)
            .unwrap();
        s.remove_from_library(SEEDED_PROFILE, "tt1").unwrap();
        assert!(s.has_unsent().unwrap(), "a deletion must travel too");
        sent();
        assert!(!s.has_unsent().unwrap());
        s.set_setting(keys::MAIN_PROFILE, "another-profile")
            .unwrap();
        assert!(s.has_unsent().unwrap(), "the main profile syncs");
        sent();
        s.choose_language(SEEDED_PROFILE, "fr").unwrap();
        assert!(s.has_unsent().unwrap(), "so do a profile's preferences");
        sent();
        assert!(!s.has_unsent().unwrap());
    }

    /// The family lock is only ever read from the account. Marked with everything else on a
    /// first sign-in, it must not leave the device saying something is still to go up.
    #[test]
    fn the_family_lock_never_waits_to_be_sent() {
        let s = Store::open_in_memory().unwrap();
        s.set_setting(keys::FAMILY_LOCK, "1").unwrap();
        s.mark_all_dirty().unwrap();
        s.mark_pushed(&s.outbox().unwrap()).unwrap();
        assert!(!s.has_unsent().unwrap());
    }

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
        // The next account's first profile gets the same local id: these aren't its tries.
        s.set_setting(&keys::pin_tries(SEEDED_PROFILE), "{}")
            .unwrap();
        let mine = "https://mine/key=123/manifest.json";
        s.cache_put(&format!("meta|movie|tt9|{mine}"), "{}")
            .unwrap();
        let played = Heard::of(true, 1);
        s.record_heard(&[(mine.to_owned(), played)]).unwrap();
        let liked = Leaning {
            mean: 1.0,
            var: 0.5,
        };
        s.save_source_habits(SEEDED_PROFILE, &[(format!("addon:{mine}"), liked)])
            .unwrap();
        s.record_source_attempt("link", true).unwrap();
        s.set_setting(
            keys::HOME,
            &serde_json::json!({"hidden": [format!("{mine}|movie|top")]}).to_string(),
        )
        .unwrap();
        s.set_setting(keys::SYNC_SESSION, r#"{"access_token":"a"}"#)
            .unwrap();
        for url in ["https://a/manifest.json", mine] {
            s.upsert_addon(&crate::Addon {
                transport_url: url.into(),
                manifest: serde_json::from_value(serde_json::json!({"id": url, "name": url}))
                    .unwrap(),
                enabled: false,
            })
            .unwrap();
        }

        let failed = What::Failed(Trouble::Timeout);
        s.record_health(&[Event::new(mine, failed, 20_000)])
            .unwrap();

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
        assert_eq!(s.setting(&keys::pin_tries(SEEDED_PROFILE)).unwrap(), None);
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
        // Nothing names the add-on that was here, its key included, nor what played from it.
        let backup = serde_json::to_string(&s.export().unwrap()).unwrap();
        assert!(!backup.contains("key=123"), "{backup}");
        for table in [
            "cache",
            "source_stats",
            "link_stats",
            "source_health",
            "source_failing",
        ] {
            let left: i64 = s
                .conn
                .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
                .unwrap();
            assert_eq!(left, 0, "{table}");
        }
        // With it here, the next start would still be signed in, over an empty device.
        assert_eq!(s.setting(keys::SYNC_SESSION).unwrap(), None);
    }

    /// Stopped halfway (a full disk, the app killed), nothing changed: still signed in, with
    /// everything here. Signed out over the old data, the next account would get it.
    #[test]
    fn a_sign_out_that_fails_leaves_the_session_too() {
        let s = Store::open_in_memory().unwrap();
        s.add_to_library(SEEDED_PROFILE, "tt1", "movie", "One", None)
            .unwrap();
        s.set_setting(keys::SYNC_SESSION, "session").unwrap();
        s.conn
            .execute_batch(
                "CREATE TEMP TRIGGER full BEFORE INSERT ON profiles
                 BEGIN SELECT RAISE(ABORT, 'database or disk is full'); END;",
            )
            .unwrap();
        assert!(s.forget_account("Me", &[]).is_err());
        assert_eq!(
            s.setting(keys::SYNC_SESSION).unwrap().as_deref(),
            Some("session")
        );
        assert_eq!(s.library(SEEDED_PROFILE).unwrap().len(), 1);
        s.conn.execute_batch("DROP TRIGGER full").unwrap();
        s.forget_account("Me", &[]).unwrap();
        assert_eq!(s.setting(keys::SYNC_SESSION).unwrap(), None);
    }

    /// R-SYNC-5: the device is left with both default add-ons, also one that was removed.
    #[test]
    fn signing_out_offers_a_removed_stock_addon_again() {
        use crate::{CINEMETA_URL, OPENSUBTITLES_URL};
        let s = Store::open_in_memory().unwrap();
        for url in [CINEMETA_URL, OPENSUBTITLES_URL] {
            s.upsert_addon(&crate::Addon {
                transport_url: url.into(),
                manifest: serde_json::from_value(serde_json::json!({"id": url, "name": url}))
                    .unwrap(),
                enabled: true,
            })
            .unwrap();
            s.settle_default_addon(url).unwrap();
        }
        s.remove_addon(CINEMETA_URL).unwrap();

        s.forget_account("Me", &[CINEMETA_URL, OPENSUBTITLES_URL])
            .unwrap();

        assert_eq!(
            s.pending_default_addons(&[OPENSUBTITLES_URL]),
            [CINEMETA_URL]
        );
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
        account.mark_pushed(&account.outbox().unwrap()).unwrap();
        assert!(!account.has_unsent().unwrap());
        // An address the server has no room for (`fit_for_cloud`) stays here too.
        account
            .upsert_addon(&crate::Addon {
                transport_url: format!("https://a/{}/manifest.json", "k".repeat(2000)),
                manifest: serde_json::from_value(serde_json::json!({"id": "a", "name": "A"}))
                    .unwrap(),
                enabled: true,
            })
            .unwrap();
        account.mark_pushed(&account.outbox().unwrap()).unwrap();
        assert!(account.has_unsent().unwrap());
        device.mark_pushed(&out).unwrap();
        assert!(device.outbox().unwrap().profiles.is_empty());
        // They are why signing out asks first, even after everything else went up.
        assert!(device.has_unsent().unwrap());
        assert_eq!(device.profiles().unwrap().len(), 10);
    }

    /// The account's profiles, "Ana" and "Leo", with Leo the main one.
    fn ana_and_leo() -> crate::sync::Outbox {
        let account = Store::open_in_memory().unwrap();
        account
            .update_profile(SEEDED_PROFILE, "Ana", "#8CA0C8", None)
            .unwrap();
        let leo = account.create_profile("Leo", "#8CA0C8", None).unwrap();
        account.set_setting(keys::MAIN_PROFILE, &leo.uid).unwrap();
        let mut rows = account.outbox().unwrap();
        // First of the list on every device, also ahead of the profile it started with.
        let ana = rows.profiles.iter_mut().find(|p| p.name == "Ana").unwrap();
        ana.uid = "0".into();
        rows
    }

    /// What a device can hold and never syncs: a connection with a mark still to send, and what
    /// was said on the Discover page.
    fn connect_and_like(s: &Store, profile: i64, user: &str) {
        s.connect_tracker(profile, "trakt", user, None, None, Some(user))
            .unwrap();
        s.queue_tracker_mark(profile, "trakt", &format!("tt-{user}"), "movie", 5)
            .unwrap();
        let mark = crate::store::TasteMark {
            meta_id: "tt7".into(),
            meta_type: "movie".into(),
            name: "Seven".into(),
            poster: None,
            opinion: crate::taste::Opinion::Like,
            marked_at: 5,
        };
        s.set_taste_mark(profile, &mark).unwrap();
    }

    fn profile_named(s: &Store, name: &str) -> i64 {
        let all = s.profiles().unwrap();
        all.iter().find(|p| p.name == name).unwrap().id
    }

    #[test]
    fn a_fresh_device_hands_its_taste_and_connections_to_the_main_profile() {
        let s = Store::open_in_memory().unwrap();
        connect_and_like(&s, SEEDED_PROFILE, "me");
        s.apply_pull("u", &ana_and_leo(), &Default::default(), true)
            .unwrap();
        assert_eq!(s.profiles().unwrap().len(), 2, "the default one is gone");
        let leo = profile_named(&s, "Leo");
        let accounts = s.tracker_accounts().unwrap();
        assert_eq!(accounts.len(), 1);
        assert_eq!(accounts[0].0, leo);
        assert_eq!(s.queued_tracker_marks(leo, "trakt").unwrap(), 1);
        assert_eq!(s.taste_marks(leo).unwrap().len(), 1);
        // Whoever used the default profile goes on as the main one.
        assert_eq!(
            s.replace_missing_profile(SEEDED_PROFILE).unwrap(),
            Some(leo)
        );
    }

    #[test]
    fn a_merged_profile_keeps_its_connection_and_stays_the_one_in_use() {
        let s = Store::open_in_memory().unwrap();
        let mine = s.create_profile("ana", "#fff", None).unwrap().id;
        s.set_setting(keys::ACTIVE_PROFILE, &mine.to_string())
            .unwrap();
        connect_and_like(&s, mine, "me");
        // A second one of the same name, with another Trakt account: one of them stays, and
        // nothing of the other's is sent to it.
        let twin = s.create_profile("ANA", "#fff", None).unwrap().id;
        connect_and_like(&s, twin, "twin");
        s.apply_pull("u", &ana_and_leo(), &Default::default(), true)
            .unwrap();
        let ana = profile_named(&s, "Ana");
        assert!(ana != mine && ana != twin);
        let accounts = s.tracker_accounts().unwrap();
        assert_eq!(accounts.len(), 1);
        assert_eq!(accounts[0].0, ana);
        assert_eq!(accounts[0].1.username.as_deref(), Some("me"));
        let queued = s.due_tracker_marks(ana, "trakt", 10).unwrap();
        let ids: Vec<&str> = queued.iter().map(|m| m.item_id.as_str()).collect();
        assert_eq!(ids, ["tt-me"]);
        assert_eq!(s.taste_marks(ana).unwrap().len(), 1);
        assert_eq!(s.replace_missing_profile(mine).unwrap(), Some(ana));
    }

    /// What each profile holds of its own, as it is saved.
    fn prefs_of(s: &Store, name: &str) -> String {
        let id = profile_named(s, name);
        serde_json::to_string(&s.profile_prefs(id).unwrap()).unwrap()
    }

    #[test]
    fn a_fresh_device_hands_its_preferences_to_a_main_profile_that_has_none() {
        let s = Store::open_in_memory().unwrap();
        s.choose_language(SEEDED_PROFILE, "fr").unwrap();
        s.apply_pull("u", &ana_and_leo(), &Default::default(), true)
            .unwrap();
        assert_eq!(prefs_of(&s, "Leo"), r#"{"lang":"fr"}"#);
        assert!(s.has_unsent().unwrap(), "still to go to the account");

        // One that has its own keeps them, whatever this device just chose.
        let mut rows = ana_and_leo();
        let leo = rows.profiles.iter().find(|p| p.name == "Leo").unwrap();
        rows.settings.push(crate::sync::SettingRow {
            key: keys::profile_prefs(&leo.uid),
            value: r#"{"lang":"de"}"#.into(),
            updated_at: 5,
        });
        let s = Store::open_in_memory().unwrap();
        s.choose_language(SEEDED_PROFILE, "fr").unwrap();
        s.apply_pull("u", &rows, &Default::default(), true).unwrap();
        assert_eq!(prefs_of(&s, "Leo"), r#"{"lang":"de"}"#);
        let kept: i64 = s
            .conn
            .query_row(
                "SELECT COUNT(*) FROM settings WHERE key LIKE 'account.prefs.%'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(kept, 1, "the default profile's went with it");
    }

    #[test]
    fn a_merged_profile_keeps_the_newer_preferences() {
        let mut rows = ana_and_leo();
        rows.settings.push(crate::sync::SettingRow {
            key: keys::profile_prefs("0"),
            value: r#"{"lang":"de"}"#.into(),
            updated_at: 5,
        });
        let s = Store::open_in_memory().unwrap();
        let mine = s.create_profile("ana", "#fff", None).unwrap().id;
        s.choose_language(mine, "fr").unwrap();
        s.apply_pull("u", &rows, &Default::default(), true).unwrap();
        assert_eq!(prefs_of(&s, "Ana"), r#"{"lang":"fr"}"#);
        // The other way round: what a device only carried over from before (dated 1) gives way.
        let s = Store::open_in_memory().unwrap();
        let mine = s.create_profile("ana", "#fff", None).unwrap();
        s.choose_language(mine.id, "fr").unwrap();
        s.conn
            .execute(
                "UPDATE settings SET updated_at = 1 WHERE key = ?1",
                [keys::profile_prefs(&mine.uid)],
            )
            .unwrap();
        s.apply_pull("u", &rows, &Default::default(), true).unwrap();
        assert_eq!(prefs_of(&s, "Ana"), r#"{"lang":"de"}"#);
    }

    /// A new profile's language is a guess, its maker's choice (R-PROF-1): it never replaces
    /// what the same person already chose in the account.
    #[test]
    fn a_new_profiles_language_gives_way_to_what_its_person_chose_before() {
        let mut rows = ana_and_leo();
        rows.settings.push(crate::sync::SettingRow {
            key: keys::profile_prefs("0"),
            value: r#"{"lang":"de","subScale":2}"#.into(),
            updated_at: 5,
        });
        let s = Store::open_in_memory().unwrap();
        s.choose_language(SEEDED_PROFILE, "fr").unwrap();
        s.add_profile(SEEDED_PROFILE, "Ana", "#fff", None).unwrap();
        assert_eq!(prefs_of(&s, "Ana"), r#"{"lang":"fr"}"#);
        s.apply_pull("u", &rows, &Default::default(), true).unwrap();
        assert_eq!(prefs_of(&s, "Ana"), r#"{"lang":"de","subScale":2}"#);
        // With nothing there, the guess goes to the account with the profile.
        rows.settings.clear();
        let s = Store::open_in_memory().unwrap();
        s.choose_language(SEEDED_PROFILE, "fr").unwrap();
        s.add_profile(SEEDED_PROFILE, "Ana", "#fff", None).unwrap();
        s.apply_pull("u", &rows, &Default::default(), true).unwrap();
        let sent = s.outbox().unwrap().settings;
        assert!(sent.iter().any(|r| r.key == keys::profile_prefs("0")));
    }

    /// Two devices updated apart each carry over what they used; the account keeps the first's.
    #[test]
    fn what_a_device_carried_over_never_replaces_what_another_did() {
        let s = Store::open_in_memory().unwrap();
        let ana = s.add_profile(SEEDED_PROFILE, "Ana", "#fff", None).unwrap();
        let key = keys::profile_prefs(&ana.uid);
        let carried = |value: &str| {
            s.set_setting(&key, value).unwrap();
            s.conn
                .execute("UPDATE settings SET updated_at = 1 WHERE key = ?1", [&key])
                .unwrap();
        };
        let theirs = crate::sync::SettingRow {
            key: key.clone(),
            value: r#"{"subScale":2}"#.into(),
            updated_at: 1,
        };
        carried(r#"{"subBold":true}"#);
        assert_eq!(s.apply_settings(std::slice::from_ref(&theirs)).unwrap(), 1);
        assert_eq!(prefs_of(&s, "Ana"), r#"{"subScale":2}"#);
        assert!(!s.outbox().unwrap().settings.iter().any(|r| r.key == key));
        // A choice made here, still to be sent, stays in a tie as before.
        s.set_setting(&key, r#"{"subBold":true}"#).unwrap();
        let at = s.outbox().unwrap().settings;
        let at = at.iter().find(|r| r.key == key).unwrap().updated_at;
        let tie = crate::sync::SettingRow {
            updated_at: at,
            ..theirs
        };
        assert_eq!(s.apply_settings(&[tie]).unwrap(), 0);
    }

    /// The server erases a deleted profile's preferences: one this device brings back takes
    /// them along.
    #[test]
    fn a_profile_that_goes_back_to_the_account_takes_its_preferences() {
        let s = Store::open_in_memory().unwrap();
        let ana = s.add_profile(SEEDED_PROFILE, "Ana", "#fff", None).unwrap();
        s.choose_language(ana.id, "de").unwrap();
        s.mark_pushed(&s.outbox().unwrap()).unwrap();
        let key = keys::profile_prefs(&ana.uid);
        let waiting = || s.outbox().unwrap().settings.iter().any(|r| r.key == key);
        assert!(!waiting());
        s.update_profile(ana.id, "Anna", "#fff", None).unwrap();
        let gone = crate::sync::ProfileRow {
            updated_at: 5,
            deleted: true,
            ..ana_and_leo().profiles.remove(0)
        };
        let gone = crate::sync::ProfileRow {
            uid: ana.uid.clone(),
            ..gone
        };
        s.apply_profiles(&[gone]).unwrap();
        assert!(waiting());
    }

    /// A profile the account has no room for keeps its preferences here with it.
    #[test]
    fn preferences_wait_with_their_profile() {
        let s = Store::open_in_memory().unwrap();
        for n in ["B", "C", "D", "E", "F", "G", "H"] {
            let id = s.create_profile(n, "#fff", None).unwrap().id;
            s.choose_language(id, "fr").unwrap();
        }
        s.conn
            .execute(
                "UPDATE profiles SET in_cloud = 1, dirty = 0 WHERE name <> 'H'",
                [],
            )
            .unwrap();
        s.conn
            .execute(
                "INSERT INTO profiles (name, position, created_at, updated_at, in_cloud, dirty)
                 VALUES ('I', 9, 1, 1, 1, 0)",
                [],
            )
            .unwrap();
        let h = s.uid_for_test(profile_named(&s, "H"));
        let out = s.outbox().unwrap();
        assert!(out.profiles.is_empty(), "no room for H");
        assert_eq!(out.settings.len(), 6);
        assert!(!out.settings.iter().any(|r| r.key.ends_with(&h)));
        s.mark_pushed(&out).unwrap();
        assert!(s.has_unsent().unwrap());
    }

    /// Signing out leaves the screen in the language it was in, not the one the device opened in
    /// the first time.
    #[test]
    fn signing_out_keeps_the_language_on_the_screen() {
        let s = Store::open_in_memory().unwrap();
        s.set_setting(keys::LANGUAGE, "en").unwrap();
        let ana = s.create_profile("Ana", "#fff", None).unwrap();
        s.choose_language(ana.id, "de").unwrap();
        s.set_setting(keys::ACTIVE_PROFILE, &ana.id.to_string())
            .unwrap();
        s.forget_account("Ich", &[]).unwrap();
        assert_eq!(s.language(SEEDED_PROFILE).unwrap().as_deref(), Some("de"));
        assert_eq!(s.setting(&keys::profile_prefs(&ana.uid)).unwrap(), None);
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

    #[test]
    fn forget_account_clears_pin_tries() {
        let s = Store::open_in_memory().unwrap();
        let pin_key = keys::pin_tries(crate::store::SEEDED_PROFILE);
        s.set_setting(&pin_key, r#"{"wrong":5,"until":9999999999}"#)
            .unwrap();
        s.forget_account("Profile", &[]).unwrap();
        assert_eq!(s.setting(&pin_key).unwrap(), None);
    }
}
