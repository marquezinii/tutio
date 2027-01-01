//! Optional cloud sync (Supabase: GoTrue auth + PostgREST), local-first.
//!
//! One sync cycle:
//! 1. **Pull** every table's rows whose server `synced_at` is past our cursor and apply
//!    them when they are at least as new as the local row (last-writer-wins on
//!    `updated_at`). Remote deletions arrive as rows with `deleted = true`.
//! 2. **Push** rows marked `dirty` locally (plus deletion tombstones) as batched upserts.
//! 3. Clear `dirty` only on rows that did not change while the push was in flight.
//!
//! Sources (whose addresses can carry personal tokens) never leave the device.

mod account;
mod apply;
mod auth;
mod device;
mod outbox;
mod rest;
mod wire;

pub use auth::SignUp;
pub(crate) use device::is_local_host;
pub use device::{
    Cycle, Joining, SigningOut, SyncStatus, cloud_config, custom_server, joining, run_cycle,
    save_session, saved_session,
};
pub use wire::{
    ACCOUNT_PREFIX, AddonChanges, AddonRow, Cloud, LibraryRow, ListItemRow, ListRow, Outbox,
    ProfileRow, ProgressRow, Session, SettingRow, SyncReport, WatchedRow,
};

use std::collections::HashSet;
use std::sync::Mutex;

use crate::addon::STOCK_ADDONS;
pub(crate) use crate::clock::now;
use crate::error::{Error, Result};
use crate::keys;
use crate::store::{CARRIED_OVER, Store};

/// How long deletion markers are kept, here and on the server.
const TOMBSTONE_DAYS: i64 = 180;

#[cfg(test)]
impl Store {
    /// The uid of a profile this device has.
    pub(crate) fn uid_for_test(&self, id: i64) -> String {
        self.conn
            .query_row("SELECT uid FROM profiles WHERE id = ?1", [id], |r| r.get(0))
            .unwrap()
    }
}

/// The synced tables, in the order a pull reads them and [`Store::apply_pull`] takes their
/// cursors.
const TABLES: [&str; 8] = [
    "profiles",
    "addons",
    "library",
    "progress",
    "watched",
    "settings",
    "lists",
    "list_items",
];

/// Tables a server from before them doesn't have (20261220020000): answered 404 there, read
/// as empty and left unsent (their rows wait on this device) instead of failing the sync.
const NEWER_TABLES: [&str; 2] = ["lists", "list_items"];

/// Whether `e` is a server answering that `table` doesn't exist (PostgREST says 404).
fn missing_table(table: &str, e: &Error) -> bool {
    NEWER_TABLES.contains(&table) && matches!(e, Error::Status(_, 404))
}

/// Add-on rows under the address this app stores them by (`…/manifest.json`, see
/// `addon::normalize_transport_url`): other apps may write `…/manifest.json/` or leave the
/// manifest name out. An address that can't be read stays as it is. Rows that end up under
/// one address collapse to the newest (a removal wins a tie), in their first order.
fn normalised_addons(rows: &[AddonRow]) -> Vec<AddonRow> {
    let mut out: Vec<AddonRow> = Vec::new();
    for r in rows {
        let row = AddonRow {
            transport_url: normal_spelling(&r.transport_url),
            ..r.clone()
        };
        match out
            .iter_mut()
            .find(|o| o.transport_url == row.transport_url)
        {
            Some(o) if (row.updated_at, row.deleted) > (o.updated_at, o.deleted) => *o = row,
            Some(_) => {}
            None => out.push(row),
        }
    }
    out
}

fn normal_spelling(url: &str) -> String {
    crate::addon::normalize_transport_url(url).unwrap_or_else(|_| url.to_owned())
}

/// The pulled row that `row` (one of `normalised_addons(pulled)`) was, under the spelling
/// the account holds it by.
fn as_synced(pulled: &[AddonRow], row: &AddonRow) -> AddonRow {
    pulled
        .iter()
        .find(|p| {
            (p.updated_at, p.deleted) == (row.updated_at, row.deleted)
                && normal_spelling(&p.transport_url) == row.transport_url
        })
        .unwrap_or(row)
        .clone()
}

/// Live rows synced under another spelling than this app's: retired on the server once the
/// add-on is installed here (`Store::retire_spelling`), or removing the add-on here would
/// leave them live there for new devices to install again.
fn misspelled_live(rows: &[AddonRow]) -> impl Iterator<Item = &str> {
    rows.iter()
        .filter(|r| !r.deleted && normal_spelling(&r.transport_url) != r.transport_url)
        .map(|r| r.transport_url.as_str())
}

fn cursor_key(user: &str, table: &str) -> String {
    keys::cursor(user, table)
}

/// Add-ons installed on another device that this one still has to fetch. Kept on the device
/// (written with the cursor that moved past them), so a failed install or push retries on the
/// next sync instead of depending on the pull overlap.
fn pending_key(user: &str) -> String {
    keys::pending_addons(user)
}

impl Store {
    /// Forget sent deletions older than the server keeps them (see the 20261216 migration).
    /// Not the seen marks of a profile connected to Trakt or SIMKL: they keep the history for
    /// good, and the next import would bring back what the person took off here. Nor a stock
    /// add-on's: every new device brings its own to the account, which would install it again.
    fn drop_old_tombstones(&self) -> Result<()> {
        let [catalog, subtitles] = STOCK_ADDONS;
        self.conn.execute(
            "DELETE FROM tombstones WHERE dirty = 0 AND deleted_at < ?1
               AND NOT (kind = 'watched' AND EXISTS (SELECT 1 FROM tracker_accounts a
                        WHERE a.profile_id = tombstones.profile_id))
               AND NOT (kind = 'addon' AND item_key IN (?2, ?3))",
            rusqlite::params![now() - TOMBSTONE_DAYS * 86_400, catalog, subtitles],
        )?;
        Ok(())
    }

    /// Land one pull: every table, the cursors and the "joined" mark, in one transaction (it
    /// lands whole or not at all, and SQLite writes it in one go instead of once per row).
    pub fn apply_pull(
        &self,
        user_id: &str,
        rows: &Outbox,
        cursors: &[Option<String>; 8],
        first_sync: bool,
    ) -> Result<usize> {
        let mut pulled = 0;
        let tx = self.conn.unchecked_transaction()?;
        // Who is using this device, while its own profiles are the only ones here: with the
        // account's in the list, its first one may be another person's.
        if first_sync && self.setting(keys::ACTIVE_PROFILE)?.is_none() {
            let using = self.starting_profile()?;
            self.set_setting(keys::ACTIVE_PROFILE, &using.to_string())?;
        }
        // First sign-in on this device: a fresh install adopts the account's profiles instead
        // of adding an empty one, and a used one merges same-name profiles (no duplicates).
        let pristine_uid = if first_sync && !rows.profiles.is_empty() && self.is_pristine()? {
            self.profiles()?.first().map(|p| p.uid.clone())
        } else {
            None
        };
        pulled += self.apply_profiles(&rows.profiles)?;
        if first_sync && pristine_uid.is_none() {
            self.merge_same_name_profiles(&rows.profiles)?;
        }
        // As the account holds them: a row under another spelling is retired once its add-on
        // is installed here, which only its own address can tell.
        let changes = self.apply_addons(&rows.addons)?;
        pulled += changes.changed;
        self.track_pending_addons(user_id, &rows.addons, &changes.install)?;
        pulled += self.apply_library(&rows.library)?;
        pulled += self.apply_progress(&rows.progress)?;
        pulled += self.apply_watched(&rows.watched)?;
        pulled += self.apply_settings(&rows.settings)?;
        pulled += self.apply_lists(&rows.lists)?;
        pulled += self.apply_list_items(&rows.list_items)?;
        // Which profile is the main one is in the settings.
        if let Some(uid) = pristine_uid {
            self.drop_pristine_default(&uid)?;
        }
        self.settle_main_profile()?;
        self.settle_pulled_viewing(rows)?;
        if first_sync {
            self.count_restored_once()?;
        }
        let again = self.came_back(rows)?;
        for (table, c) in TABLES.iter().zip(cursors) {
            // Not the profiles' (a sync from there is the first one) nor the add-ons', which are
            // nobody's in particular.
            if again && !matches!(*table, "profiles" | "addons") {
                self.set_setting(&cursor_key(user_id, table), EPOCH)?;
            } else if let Some(c) = c {
                self.set_setting(&cursor_key(user_id, table), c)?;
            }
        }
        self.set_setting(&keys::joined(user_id), "1")?;
        tx.commit()?;
        Ok(pulled)
    }

    /// Whether this pull brought back a profile or a list deleted here: changed after that on
    /// another device, whose change wins. What it holds in the account is behind the cursors.
    /// Once each: the next [`Self::outbox`] forgets the deletion.
    fn came_back(&self, pulled: &Outbox) -> Result<bool> {
        for r in pulled.profiles.iter().filter(|r| !r.deleted) {
            let stone = self.stone_at(0, "profile", &r.uid)?;
            if stone.is_some_and(|at| at < r.updated_at) {
                return Ok(true);
            }
        }
        for r in pulled.lists.iter().filter(|r| !r.deleted) {
            let Some(profile) = self.id_of(&r.profile_uid)? else {
                continue;
            };
            let stone = self.stone_at(profile, "list", &r.uid)?;
            if stone.is_some_and(|at| at < r.updated_at) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// After a pull: what another device erased from the viewing log goes here too, and a row
    /// of this device's that another one changed is written again.
    fn settle_pulled_viewing(&self, pulled: &Outbox) -> Result<()> {
        let rows: Vec<&str> = pulled
            .settings
            .iter()
            .map(|r| r.key.as_str())
            .filter(|key| keys::is_viewing(key))
            .collect();
        let erased = |r: &WatchedRow| r.deleted && Store::is_viewing_erasure(&r.item_id);
        if rows.is_empty() && !pulled.watched.iter().any(erased) {
            return Ok(());
        }
        if let Some(device) = self.viewing_device()? {
            let own = keys::viewing_rows(&device);
            if rows.iter().any(|key| key.starts_with(&own)) {
                self.viewing_changed()?;
            }
        }
        self.settle_viewing()
    }

    /// After a pull: give the account a main profile when it has none yet, or when its
    /// profile was deleted. Chosen from synced data only (position, then uid), so two devices
    /// doing this at once write the same answer.
    fn settle_main_profile(&self) -> Result<()> {
        if let Some(uid) = self.setting(keys::MAIN_PROFILE)?
            && self.id_of(&uid)?.is_some()
        {
            return Ok(());
        }
        if let Some(uid) = self.first_profile_uid()? {
            self.set_setting(keys::MAIN_PROFILE, &uid)?;
        }
        Ok(())
    }

    /// Add-ons the account has that this device still has to install.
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

    /// The account was deleted on the server. Local data stays and is this device's own again,
    /// as before it ever synced; what the device knew about that account goes. Without this,
    /// profiles still marked as being in the cloud skipped the profile cap when this device
    /// joined another account, and that account then refused every profile push for good.
    pub fn forget_deleted_account(&self, user_id: &str) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute("UPDATE profiles SET in_cloud = 0", [])?;
        // PINs come from the account's web page only: without the account nobody could
        // change or remove them, so they go with it.
        tx.execute("UPDATE profiles SET pin = NULL, kids = 0", [])?;
        // Deletions made for that account: joining another one would send them there. A removed
        // stock add-on's stays, which keeps it from being installed again at launch.
        tx.execute(
            "DELETE FROM tombstones WHERE kind <> 'addon' OR item_key NOT IN (?1, ?2)",
            STOCK_ADDONS,
        )?;
        // The family lock is that account's too (`family_locked`), and PIN lockouts go with the PINs.
        tx.execute(
            "DELETE FROM settings WHERE key = ?1 OR key LIKE ?2 || '%'",
            [keys::FAMILY_LOCK, keys::PIN_TRIES_PREFIX],
        )?;
        // Whose this device is stays, but another account that already has its main profile
        // keeps its own, however long ago it was chosen.
        tx.execute(
            "UPDATE settings SET updated_at = ?1 WHERE key = ?2",
            rusqlite::params![CARRIED_OVER, keys::MAIN_PROFILE],
        )?;
        let keys = TABLES
            .iter()
            .map(|t| cursor_key(user_id, t))
            .chain([keys::joined(user_id), pending_key(user_id)]);
        for key in keys {
            tx.execute("DELETE FROM settings WHERE key = ?1", [key])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Profiles the account is known to hold.
    fn cloud_profile_uids(&self) -> Result<HashSet<String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT uid FROM profiles WHERE in_cloud = 1")?;
        let uids = stmt
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(uids)
    }

    /// An add-on from the cloud was installed here (or can't be: it was removed meanwhile).
    pub fn drop_pending_addon(&self, user: &str, url: &str) -> Result<()> {
        let url = normal_spelling(url);
        let mut rows = self.pending_addons(user)?;
        rows.retain(|r| normal_spelling(&r.transport_url) != url);
        self.set_pending_addons(user, &rows)
    }

    /// Fold a pull's add-on rows into the pending list: new installs join it, rows deleted
    /// or already installed here leave it. The newest row of an address decides (see
    /// `normalised_addons`), and it waits under the spelling the account holds it by, so that
    /// spelling can be retired once the add-on is here (`adopt_synced_addon`).
    fn track_pending_addons(
        &self,
        user: &str,
        pulled: &[AddonRow],
        install: &[String],
    ) -> Result<()> {
        let mut rows = self.pending_addons(user)?;
        for r in &normalised_addons(pulled) {
            rows.retain(|p| normal_spelling(&p.transport_url) != r.transport_url);
            if !r.deleted && install.contains(&r.transport_url) {
                rows.push(as_synced(pulled, r));
            }
        }
        let installed: Vec<String> = {
            let mut stmt = self.conn.prepare("SELECT transport_url FROM addons")?;
            stmt.query_map([], |q| q.get(0))?
                .collect::<rusqlite::Result<_>>()?
        };
        rows.retain(|r| !installed.contains(&normal_spelling(&r.transport_url)));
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

/// The cursor of a table never pulled: with it (and no "joined" mark) a sync is the first one.
pub(crate) const EPOCH: &str = "1970-01-01T00:00:00+00:00";

/// Run one pull-then-push cycle. The store lock is only held between network calls.
pub async fn sync_once(
    http: &reqwest::Client,
    cloud: &Cloud,
    session: &Session,
    store: &Mutex<Store>,
) -> Result<SyncOutcome> {
    let mut report = SyncReport::default();

    // 1. pull
    let (first_sync, since) = {
        let st = store.lock().unwrap();
        let mut since = TABLES.map(|_| EPOCH.to_owned());
        for (table, since) in TABLES.iter().zip(&mut since) {
            if let Some(cursor) = st.setting(&cursor_key(&session.user_id, table))? {
                *since = cursor;
            }
        }
        // The first sync of this device with this account: recorded once it succeeds, not read
        // off the cursor, which stays at the start while the account is still empty (and would
        // run the joining steps again on every sync). Devices that synced before this marker
        // existed have a cursor past the start.
        let joined = st.setting(&keys::joined(&session.user_id))?.is_some();
        (!joined && since[0] == EPOCH, since)
    };
    let [s1, s2, s3, s4, s5, s6, s7, s8] = &since;
    // The profiles alone: they open the connection the other tables then share, and a session
    // refused costs one request. The others together, as the push waits for them all. The order
    // rows depend on (profiles first, lists before their titles) is `apply_pull`'s.
    let (profiles, c1) = cloud
        .pull::<ProfileRow>(http, session, "profiles", "uid", s1)
        .await?;
    let (addons, library, progress, watched, settings, lists, list_items) = futures::join!(
        cloud.pull::<AddonRow>(http, session, "addons", "transport_url", s2),
        cloud.pull::<LibraryRow>(http, session, "library", "profile_uid,meta_id", s3),
        cloud.pull::<ProgressRow>(http, session, "progress", "profile_uid,video_id", s4),
        cloud.pull::<WatchedRow>(http, session, "watched", "profile_uid,item_id", s5),
        cloud.pull::<SettingRow>(http, session, "settings", "key", s6),
        cloud.pull::<ListRow>(http, session, "lists", "profile_uid,uid", s7),
        cloud.pull::<ListItemRow>(
            http,
            session,
            "list_items",
            "profile_uid,list_uid,meta_id",
            s8
        ),
    );
    let (addons, c2) = addons?;
    let (library, c3) = library?;
    let (progress, c4) = progress?;
    let (watched, c5) = watched?;
    let (settings, c6) = settings?;
    let mut newer_missing = false;
    let (lists, c7) = match lists {
        Err(e) if missing_table("lists", &e) => {
            newer_missing = true;
            (Vec::new(), None)
        }
        other => other?,
    };
    let (list_items, c8) = match list_items {
        Err(e) if missing_table("list_items", &e) => {
            newer_missing = true;
            (Vec::new(), None)
        }
        other => other?,
    };
    {
        let pulled = Outbox {
            profiles,
            addons,
            library,
            progress,
            watched,
            settings,
            lists,
            list_items,
        };
        let cursors = [c1, c2, c3, c4, c5, c6, c7, c8];
        report.pulled +=
            store
                .lock()
                .unwrap()
                .apply_pull(&session.user_id, &pulled, &cursors, first_sync)?;
    }

    // 2. push
    // Each table on its own: one that is refused must not stop the others from syncing.
    let mut out = {
        let st = store.lock().unwrap();
        st.prune_finished_progress()?;
        st.outbox()?
    };
    let mut done = Outbox::default();
    let mut failure = None;
    // Deletions go up first, in batches of their own: they free room, so a table over its
    // cap (its new rows refused) can still shrink. Behind the refused new rows they never
    // left, and the table stayed full for good.
    macro_rules! push {
        ($field:ident, $table:literal) => {
            let (gone, live): (Vec<_>, Vec<_>) = std::mem::take(&mut out.$field)
                .into_iter()
                .partition(|r| r.deleted);
            for rows in [gone, live] {
                let pushed = cloud.push(http, session, $table, &rows).await;
                let taken = rows
                    .into_iter()
                    .zip(pushed.taken)
                    .filter(|(_, taken)| *taken);
                done.$field.extend(taken.map(|(row, _)| row));
                if let Some(e) = pushed.error {
                    failure.get_or_insert(e);
                }
                if pushed.stopped {
                    break;
                }
            }
        };
    }
    push!(profiles, "profiles");
    if failure.is_some() {
        // The account may lack this push's new profiles. Their rows would land under a
        // profile other devices don't have: skipped there while their cursors move past, so
        // never seen once the profile arrives. They stay marked here until it goes up.
        let mut known = store.lock().unwrap().cloud_profile_uids()?;
        known.extend(done.profiles.iter().map(|p| p.uid.clone()));
        out.library.retain(|r| known.contains(&r.profile_uid));
        out.progress.retain(|r| known.contains(&r.profile_uid));
        out.watched.retain(|r| known.contains(&r.profile_uid));
        out.lists.retain(|r| known.contains(&r.profile_uid));
        out.list_items.retain(|r| known.contains(&r.profile_uid));
    }
    if newer_missing {
        // A server without the lists tables: the lists wait here (still marked changed).
        out.lists.clear();
        out.list_items.clear();
    }
    push!(addons, "addons");
    push!(library, "library");
    push!(progress, "progress");
    push!(watched, "watched");
    push!(lists, "lists");
    push!(list_items, "list_items");
    // Settings aren't deleted, only changed: a part of the viewing log nobody needs is both.
    let pushed = cloud.push(http, session, "settings", &out.settings).await;
    let taken = out.settings.into_iter().zip(pushed.taken);
    done.settings
        .extend(taken.filter(|(_, taken)| *taken).map(|(row, _)| row));
    if let Some(e) = pushed.error {
        failure.get_or_insert(e);
    }
    report.pushed = done.len();
    let st = store.lock().unwrap();
    st.mark_pushed(&done)?;
    st.drop_old_tombstones()?;
    Ok(SyncOutcome {
        report,
        install: st.pending_addons(&session.user_id)?,
        push_error: failure,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{Progress, SEEDED_PROFILE};

    /// Deleted here, and changed after that on a device that hadn't heard: the change wins
    /// (R-SYNC-3). What the profile or the list holds is in the account, behind the cursors: it
    /// is read again, or both would be back empty on this device alone.
    #[test]
    fn what_was_deleted_here_and_comes_back_brings_what_it_holds() {
        let s = Store::open_in_memory().unwrap();
        let read = "2026-12-20T10:00:00+00:00";
        let pull = |rows: &Outbox| {
            let cursors = std::array::from_fn(|_| Some(read.to_owned()));
            s.apply_pull("u", rows, &cursors, false).unwrap();
            let sent = s.outbox().unwrap();
            s.mark_pushed(&sent).unwrap();
            TABLES.map(|t| s.setting(&cursor_key("u", t)).unwrap().unwrap() == read)
        };
        let bia = s.create_profile("Bia", "#000", None).unwrap();
        let list = s.create_list(SEEDED_PROFILE, "Later").unwrap();
        let there = s.outbox().unwrap();
        let mut profile = Outbox {
            profiles: vec![
                there
                    .profiles
                    .into_iter()
                    .find(|p| p.uid == bia.uid)
                    .unwrap(),
            ],
            ..Default::default()
        };
        let mut lists = Outbox {
            lists: there.lists,
            ..Default::default()
        };
        assert_eq!(pull(&profile), [true; 8]);
        s.delete_profile(bia.id).unwrap();
        s.delete_list(SEEDED_PROFILE, &list.uid).unwrap();
        // Copies from before the deletions change nothing.
        assert_eq!(pull(&profile), [true; 8]);
        assert_eq!(pull(&lists), [true; 8]);

        // The add-ons are the account's, and the profiles were just read.
        let again = [true, true, false, false, false, false, false, false];
        lists.lists[0].updated_at = now() + 60;
        assert_eq!(pull(&lists), again);
        assert_eq!(s.lists(SEEDED_PROFILE).unwrap().len(), 1);
        assert_eq!(pull(&lists), [true; 8], "once");
        profile.profiles[0].updated_at = now() + 60;
        assert_eq!(pull(&profile), again);
        assert_eq!(s.profiles().unwrap().len(), 2);
        assert_eq!(pull(&profile), [true; 8], "once");
    }

    /// Trakt and SIMKL never forget: the mark a person took off here comes back with an import
    /// unless its deletion is still known, however old (R-TRK-4). So does a stock add-on, with
    /// the next device that signs in: each one brings its own.
    #[test]
    fn old_deletions_go_except_seen_marks_of_a_connected_profile_and_stock_addons() {
        let s = Store::open_in_memory().unwrap();
        let other = s.create_profile("Bia", "#000", None).unwrap().id;
        s.connect_tracker(SEEDED_PROFILE, "trakt", "t", None, None, None)
            .unwrap();
        let old = now() - (TOMBSTONE_DAYS + 1) * 86_400;
        for (profile, kind, key) in [
            (SEEDED_PROFILE, "watched", "tt1"),
            (SEEDED_PROFILE, "library", "tt1"),
            (other, "watched", "tt1"),
            (0, "addon", crate::CINEMETA_URL),
            (0, "addon", NORMAL),
        ] {
            s.conn
                .execute(
                    "INSERT INTO tombstones (profile_id, kind, item_key, deleted_at, dirty)
                     VALUES (?1, ?2, ?3, ?4, 0)",
                    rusqlite::params![profile, kind, key, old],
                )
                .unwrap();
        }
        s.drop_old_tombstones().unwrap();
        let left: Vec<(i64, String)> = s
            .conn
            .prepare("SELECT profile_id, item_key FROM tombstones ORDER BY profile_id")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(
            left,
            [
                (0, crate::CINEMETA_URL.to_owned()),
                (SEEDED_PROFILE, "tt1".to_owned())
            ]
        );

        // A new device brought its own to the account, which no longer knew: it is told again,
        // once. One somebody installed is theirs, and arrives.
        let stock = addon_row(crate::CINEMETA_URL, 0, false);
        s.apply_pull(
            "u",
            &pull_of(vec![stock.clone()]),
            &Default::default(),
            false,
        )
        .unwrap();
        assert!(s.pending_addons("u").unwrap().is_empty());
        let out = s.outbox().unwrap();
        let told: Vec<_> = out.addons.iter().filter(|r| r.deleted).collect();
        assert_eq!(told.len(), 1);
        assert_eq!(told[0].transport_url, crate::CINEMETA_URL);
        s.mark_pushed(&out).unwrap();
        assert!(s.outbox().unwrap().addons.iter().all(|r| !r.deleted));
        s.apply_pull(
            "u",
            &pull_of(vec![addon_row(crate::CINEMETA_URL, now(), false)]),
            &Default::default(),
            false,
        )
        .unwrap();
        assert_eq!(s.pending_addons("u").unwrap().len(), 1);
    }

    /// A position in an episode of "tt1", with a source that must never leave the device.
    pub(super) fn progress(video: &str, pos: f64, at: i64) -> Progress {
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

    fn fastest_of_three(mut f: impl FnMut()) -> std::time::Duration {
        (0..3)
            .map(|_| {
                let t = std::time::Instant::now();
                f();
                t.elapsed()
            })
            .min()
            .unwrap()
    }

    /// A sync that brings nothing must not hold the store for long: the app's commands wait
    /// on the same lock. Measured at ~0.4 s for 19,000 rows before (release build).
    #[test]
    fn an_empty_pull_applies_quickly_on_a_big_store() {
        let s = Store::open_in_memory().unwrap();
        for i in 0..19_000 {
            s.add_to_library(SEEDED_PROFILE, &format!("tt{i:07}"), "movie", "Film", None)
                .unwrap();
        }
        let out = s.outbox().unwrap();
        s.mark_pushed(&out).unwrap();
        s.apply_pull("user1", &Outbox::default(), &Default::default(), false)
            .unwrap();
        // The fastest of three: one slow moment on a busy machine is not the code.
        let took = fastest_of_three(|| {
            let pulled = s
                .apply_pull("user1", &Outbox::default(), &Default::default(), false)
                .unwrap();
            assert_eq!(pulled, 0);
        });
        assert!(took < std::time::Duration::from_millis(50), "{took:?}");
    }

    /// A pull re-reads the last two minutes (OVERLAP_SECS), so right after a big push the
    /// next sync gets its own rows back. Telling them apart must not hold the store for long.
    #[test]
    fn echoed_rows_apply_quickly_on_a_big_store() {
        let s = Store::open_in_memory().unwrap();
        for i in 0..19_000 {
            s.add_to_library(SEEDED_PROFILE, &format!("tt{i:07}"), "movie", "Film", None)
                .unwrap();
        }
        let out = s.outbox().unwrap();
        s.mark_pushed(&out).unwrap();
        let echo = Outbox {
            profiles: out.profiles.clone(),
            library: out.library.clone(),
            ..Outbox::default()
        };
        let took = fastest_of_three(|| {
            let pulled = s
                .apply_pull("user1", &echo, &Default::default(), false)
                .unwrap();
            assert_eq!(pulled, 0);
        });
        // 554 ms in a release build before statements were cached.
        let limit = if cfg!(debug_assertions) { 500 } else { 150 };
        assert!(took < std::time::Duration::from_millis(limit), "{took:?}");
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

    const SPELT: &str = "https://x.example/manifest.json/";
    const NORMAL: &str = "https://x.example/manifest.json";

    /// A pull bringing the add-on as another app spells its address.
    fn pull_of(rows: Vec<AddonRow>) -> Outbox {
        Outbox {
            addons: rows,
            ..Default::default()
        }
    }

    fn addon_row(url: &str, at: i64, deleted: bool) -> AddonRow {
        AddonRow {
            transport_url: url.into(),
            position: 0,
            enabled: true,
            updated_at: at,
            deleted,
        }
    }

    /// What the shell does with an add-on waiting to be installed, once its manifest is here.
    fn install_pending(st: &Store) {
        for row in st.pending_addons("u").unwrap() {
            let addon: crate::Addon = serde_json::from_value(serde_json::json!({
                "transportUrl": normal_spelling(&row.transport_url),
                "manifest": { "id": "x", "version": "1.0.0", "name": "X", "resources": [], "types": [] }
            }))
            .unwrap();
            st.upsert_addon(&addon).unwrap();
            st.adopt_synced_addon(&row).unwrap();
            st.drop_pending_addon("u", &row.transport_url).unwrap();
        }
    }

    fn installed(st: &Store) -> Vec<String> {
        let urls = st.addons().unwrap().into_iter().map(|a| a.transport_url);
        urls.filter(|u| u.contains("x.example")).collect()
    }

    /// The account holds an add-on under another spelling (`…/manifest.json/`, written by
    /// another app). Its row is retired only once the add-on is installed here: sent before
    /// (the add-on's server may be down for days), the deletion would reach the other devices
    /// with nothing to put in its place, and they would drop the add-on.
    #[test]
    fn a_row_under_another_spelling_is_not_retired_before_its_addon_is_installed() {
        let st = Store::open_in_memory().unwrap();
        st.mark_pushed(&st.outbox().unwrap()).unwrap();
        st.apply_pull(
            "u",
            &pull_of(vec![addon_row(SPELT, 5, false)]),
            &Default::default(),
            false,
        )
        .unwrap();
        assert_eq!(st.pending_addons("u").unwrap().len(), 1);
        assert!(st.outbox().unwrap().addons.is_empty());
    }

    /// Once installed, the add-on goes to the account under this app's spelling and the other
    /// row is retired, the add-on dated after the retirement: both normalise to one address,
    /// so read back (pulls overlap) the retired row would otherwise remove the add-on.
    #[test]
    fn an_installed_addon_replaces_the_row_under_another_spelling_and_survives_the_echo() {
        let st = Store::open_in_memory().unwrap();
        st.mark_pushed(&st.outbox().unwrap()).unwrap();
        st.apply_pull(
            "u",
            &pull_of(vec![addon_row(SPELT, 5, false)]),
            &Default::default(),
            false,
        )
        .unwrap();
        install_pending(&st);
        assert_eq!(installed(&st), [NORMAL]);

        let out = st.outbox().unwrap();
        let sent: Vec<(&str, bool)> = out
            .addons
            .iter()
            .map(|r| (r.transport_url.as_str(), r.deleted))
            .collect();
        assert_eq!(sent, [(NORMAL, false), (SPELT, true)]);
        assert!(out.addons[0].updated_at > out.addons[1].updated_at);

        // The account answers with what was sent.
        st.mark_pushed(&out).unwrap();
        st.apply_pull(
            "u",
            &pull_of(out.addons.clone()),
            &Default::default(),
            false,
        )
        .unwrap();
        // And the retired row alone, as a pull that missed the other would bring it.
        st.apply_pull(
            "u",
            &pull_of(vec![out.addons[1].clone()]),
            &Default::default(),
            false,
        )
        .unwrap();
        assert_eq!(installed(&st), [NORMAL]);
        assert!(st.outbox().unwrap().addons.is_empty());
        assert!(st.pending_addons("u").unwrap().is_empty());
    }

    /// The same when the add-on was already here: the row under the other spelling is retired
    /// at once, and the add-on outlives it.
    #[test]
    fn a_row_under_another_spelling_of_an_installed_addon_is_retired_at_once() {
        let st = Store::open_in_memory().unwrap();
        st.apply_pull(
            "u",
            &pull_of(vec![addon_row(NORMAL, 5, false)]),
            &Default::default(),
            false,
        )
        .unwrap();
        install_pending(&st);
        st.mark_pushed(&st.outbox().unwrap()).unwrap();

        st.apply_pull(
            "u",
            &pull_of(vec![addon_row(SPELT, 7, false)]),
            &Default::default(),
            false,
        )
        .unwrap();
        let out = st.outbox().unwrap();
        let sent: Vec<(&str, bool)> = out
            .addons
            .iter()
            .map(|r| (r.transport_url.as_str(), r.deleted))
            .collect();
        assert_eq!(sent, [(NORMAL, false), (SPELT, true)]);
        assert!(out.addons[0].updated_at > out.addons[1].updated_at);
        st.mark_pushed(&out).unwrap();
        st.apply_pull(
            "u",
            &pull_of(vec![out.addons[1].clone()]),
            &Default::default(),
            false,
        )
        .unwrap();
        assert_eq!(installed(&st), [NORMAL]);
    }

    /// The screens load again only after a pull that counted something: an add-on removed,
    /// switched off or moved on another device is one, and its rows read again are not.
    #[test]
    fn an_addon_removed_or_switched_elsewhere_counts_as_a_change() {
        let st = Store::open_in_memory().unwrap();
        let pull = |row: &AddonRow| {
            let rows = pull_of(vec![row.clone()]);
            st.apply_pull("u", &rows, &Default::default(), false)
                .unwrap()
        };
        pull(&addon_row(NORMAL, 5, false));
        install_pending(&st);

        let off = AddonRow {
            enabled: false,
            ..addon_row(NORMAL, 6, false)
        };
        assert_eq!((pull(&off), pull(&off)), (1, 0), "switched off");
        let gone = addon_row(NORMAL, 7, true);
        assert_eq!((pull(&gone), pull(&gone)), (1, 0), "removed");
        assert!(installed(&st).is_empty());
        let never_here = addon_row("https://y.example/manifest.json", 7, true);
        assert_eq!(pull(&never_here), 0, "nothing of it on screen");
    }

    /// A removal on another device takes the add-on out of the waiting list under whatever
    /// spelling either row has.
    #[test]
    fn a_removal_clears_a_pending_addon_across_spellings() {
        let st = Store::open_in_memory().unwrap();
        st.apply_pull(
            "u",
            &pull_of(vec![addon_row(SPELT, 5, false)]),
            &Default::default(),
            false,
        )
        .unwrap();
        assert_eq!(st.pending_addons("u").unwrap().len(), 1);
        st.apply_pull(
            "u",
            &pull_of(vec![addon_row(NORMAL, 6, true)]),
            &Default::default(),
            false,
        )
        .unwrap();
        assert!(st.pending_addons("u").unwrap().is_empty());
    }

    #[test]
    fn every_device_agrees_on_the_main_profile() {
        let a = Store::open_in_memory().unwrap();
        a.create_profile("Ana", "#8CA0C8", None).unwrap();
        a.create_profile("Leo", "#8CA0C8", None).unwrap();
        a.settle_main_profile().unwrap();
        let owner = a.setting(keys::MAIN_PROFILE).unwrap().unwrap();
        assert_eq!(owner, a.uid_for_test(SEEDED_PROFILE));

        // Device B gets the same profiles in another order, so its local ids differ.
        let b = Store::open_in_memory().unwrap();
        let mut rows = a.outbox().unwrap().profiles;
        rows.reverse();
        b.apply_profiles(&rows).unwrap();
        b.apply_settings(&a.outbox().unwrap().settings).unwrap();
        b.settle_main_profile().unwrap();
        let on_b = b.main_profile_id().unwrap().unwrap();
        assert_eq!(b.uid_for_test(on_b), owner);
        assert_ne!(
            on_b,
            b.profiles().unwrap().iter().map(|p| p.id).min().unwrap()
        );
    }

    #[test]
    fn the_main_profile_stays_when_the_account_first_records_it() {
        // A restored backup can leave two profiles at the same position.
        let s = Store::open_in_memory().unwrap();
        let leo = s.create_profile("Leo", "#8CA0C8", None).unwrap().id;
        for id in [SEEDED_PROFILE, leo] {
            s.restore_profile_look(
                id,
                &crate::store::ProfileData {
                    position: Some(0),
                    ..Default::default()
                },
            )
            .unwrap();
        }
        let before = s.main_profile_id().unwrap().unwrap();
        let first_uid = [SEEDED_PROFILE, leo]
            .map(|id| s.uid_for_test(id))
            .into_iter()
            .min()
            .unwrap();
        assert_eq!(
            s.uid_for_test(before),
            first_uid,
            "ties go to the lower uid"
        );
        s.settle_main_profile().unwrap();
        assert_eq!(s.main_profile_id().unwrap(), Some(before));
    }

    #[test]
    fn after_deleting_the_account_another_one_gets_no_more_profiles_than_it_has_room_for() {
        // This device synced 3 profiles to account X.
        let st = Store::open_in_memory().unwrap();
        st.create_profile("L1", "#8CA0C8", None).unwrap();
        st.create_profile("L2", "#8CA0C8", None).unwrap();
        st.add_to_library(SEEDED_PROFILE, "tt1", "movie", "One", None)
            .unwrap();
        st.remove_from_library(SEEDED_PROFILE, "tt1").unwrap();
        st.mark_pushed(&st.outbox().unwrap()).unwrap();
        st.set_setting(&cursor_key("x", "library"), "2026-12-17T10:00:00+00:00")
            .unwrap();
        st.set_setting("sync.joined.x", "1").unwrap();
        st.set_setting(keys::FAMILY_LOCK, "1").unwrap();
        // Removed on another device of X's: one of its own, and a stock one.
        let removed = |url: &str| AddonRow {
            transport_url: url.into(),
            position: 0,
            enabled: true,
            updated_at: 100,
            deleted: true,
        };
        st.apply_addons(&[
            removed("https://x/key/manifest.json"),
            removed(crate::OPENSUBTITLES_URL),
        ])
        .unwrap();

        st.forget_deleted_account("x").unwrap();
        // The stock one isn't offered again; the other is none of the next account's business.
        assert_eq!(
            st.pending_default_addons(&[crate::CINEMETA_URL]),
            Vec::<&str>::new()
        );
        // The lock was that account's: the next one says its own.
        assert!(st.setting(keys::FAMILY_LOCK).unwrap().is_none());
        assert!(st.setting(&cursor_key("x", "library")).unwrap().is_none());
        assert!(st.setting("sync.joined.x").unwrap().is_none());
        assert_eq!(st.profiles().unwrap().len(), 3, "local data stays");

        // Then it joins account Y, which has 6 profiles: only 2 of its own fit.
        let y = Store::open_in_memory().unwrap();
        for n in ["Y1", "Y2", "Y3", "Y4", "Y5"] {
            y.create_profile(n, "#8CA0C8", None).unwrap();
        }
        let remote = y.outbox().unwrap().profiles;
        st.mark_all_dirty().unwrap();
        let addons = st.outbox().unwrap().addons;
        assert!(!addons.iter().any(|a| a.transport_url.contains("/key/")));
        st.apply_profiles(&remote).unwrap();
        let out = st.outbox().unwrap();
        let new = out
            .profiles
            .iter()
            .filter(|p| !remote.iter().any(|r| r.uid == p.uid))
            .count();
        assert_eq!(new, 2);
        assert!(
            out.library.iter().all(|r| !r.deleted),
            "X's deletions don't go to Y"
        );
    }

    /// The main profile manages the add-ons and never becomes a kids one: whose it is, in a
    /// family that already chose, isn't changed by a device that comes from a deleted account.
    #[test]
    fn after_deleting_the_account_another_one_keeps_its_main_profile() {
        let st = Store::open_in_memory().unwrap();
        st.settle_main_profile().unwrap();
        let own = st.setting(keys::MAIN_PROFILE).unwrap().unwrap();
        st.mark_pushed(&st.outbox().unwrap()).unwrap();
        st.forget_deleted_account("x").unwrap();
        assert_eq!(st.setting(keys::MAIN_PROFILE).unwrap(), Some(own.clone()));

        // Account Y chose its own long before this device settled on one.
        let y = Store::open_in_memory().unwrap();
        let theirs = y.create_profile("Leo", "#8CA0C8", None).unwrap().uid;
        let family = Outbox {
            profiles: y.outbox().unwrap().profiles,
            settings: vec![SettingRow {
                key: keys::MAIN_PROFILE.into(),
                value: theirs.clone(),
                updated_at: 100,
            }],
            ..Default::default()
        };
        st.mark_all_dirty().unwrap();
        st.apply_pull("y", &family, &Default::default(), true)
            .unwrap();
        assert_eq!(st.setting(keys::MAIN_PROFILE).unwrap(), Some(theirs));
        let sent = st.outbox().unwrap().settings;
        assert!(sent.iter().all(|r| r.value != own), "{sent:?}");
    }

    #[tokio::test]
    async fn history_of_profiles_the_account_refused_waits_for_them() {
        use serde_json::Value;
        use wiremock::{Mock, MockServer, Request, ResponseTemplate, matchers::method};
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([])))
            .mount(&server)
            .await;
        let posted: std::sync::Arc<Mutex<Vec<Value>>> = Default::default();
        let log = posted.clone();
        Mock::given(method("POST"))
            .respond_with(move |req: &Request| {
                if req.url.path().ends_with("/profiles") {
                    return ResponseTemplate::new(400)
                        .set_body_string(r#"{"message":"row limit reached for profiles"}"#);
                }
                let rows: Vec<Value> = serde_json::from_slice(&req.body).unwrap();
                log.lock().unwrap().extend(rows);
                ResponseTemplate::new(201)
            })
            .mount(&server)
            .await;
        let cloud = Cloud {
            url: server.uri(),
            anon_key: "anon".into(),
        };
        let session = Session {
            access_token: "t".into(),
            refresh_token: "r".into(),
            expires_at: i64::MAX / 2,
            user_id: "u".into(),
            email: String::new(),
        };
        let st = Store::open_in_memory().unwrap();
        // The default profile is on the account; "New" is not yet.
        st.mark_pushed(&st.outbox().unwrap()).unwrap();
        st.set_setting("sync.joined.u", "1").unwrap();
        let new = st.create_profile("New", "#8CA0C8", None).unwrap();
        st.add_to_library(SEEDED_PROFILE, "tt1", "movie", "Known", None)
            .unwrap();
        st.add_to_library(new.id, "tt2", "movie", "Waits", None)
            .unwrap();
        let store = Mutex::new(st);
        let done = sync_once(&reqwest::Client::new(), &cloud, &session, &store)
            .await
            .unwrap();
        assert!(done.push_error.is_some());
        let sent: Vec<String> = posted
            .lock()
            .unwrap()
            .iter()
            .filter_map(|r| r.get("meta_id").and_then(Value::as_str).map(str::to_owned))
            .collect();
        assert_eq!(sent, ["tt1"]);
        let left = store.lock().unwrap().outbox().unwrap().library;
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].meta_id, "tt2");
    }

    /// One row the server won't take holds back itself, not the rest of its batch.
    #[tokio::test]
    async fn a_refused_row_waits_alone() {
        use serde_json::Value;
        use wiremock::{Mock, MockServer, Request, ResponseTemplate, matchers::method};
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([])))
            .mount(&server)
            .await;
        let taken: std::sync::Arc<Mutex<Vec<String>>> = Default::default();
        let asked: std::sync::Arc<Mutex<usize>> = Default::default();
        let (log, count) = (taken.clone(), asked.clone());
        Mock::given(method("POST"))
            .respond_with(move |req: &Request| {
                let rows: Vec<Value> = serde_json::from_slice(&req.body).unwrap();
                if !req.url.path().ends_with("/library") {
                    return ResponseTemplate::new(201);
                }
                *count.lock().unwrap() += 1;
                if rows
                    .iter()
                    .any(|r| r["meta_id"] == "tt77" || r["meta_id"] == "tt250")
                {
                    return ResponseTemplate::new(400).set_body_string(
                        r#"{"code":"23514","message":"new row violates check constraint"}"#,
                    );
                }
                let ids = rows
                    .iter()
                    .map(|r| r["meta_id"].as_str().unwrap().to_owned());
                log.lock().unwrap().extend(ids);
                ResponseTemplate::new(201)
            })
            .mount(&server)
            .await;
        let (cloud, session) = cloud_at(&server.uri());
        let st = Store::open_in_memory().unwrap();
        for i in 0..300 {
            st.add_to_library(SEEDED_PROFILE, &format!("tt{i}"), "movie", "A", None)
                .unwrap();
        }
        let store = Mutex::new(st);
        let http = reqwest::Client::new();
        let done = sync_once(&http, &cloud, &session, &store).await.unwrap();
        assert!(done.push_error.is_some(), "it is still said");
        assert_eq!(taken.lock().unwrap().len(), 298);
        let left = |store: &Mutex<Store>| {
            let rows = store.lock().unwrap().outbox().unwrap().library;
            let mut ids: Vec<String> = rows.into_iter().map(|r| r.meta_id).collect();
            ids.sort();
            ids
        };
        assert_eq!(left(&store), ["tt250", "tt77"]);
        // The next sync asks about those two and nothing else.
        *asked.lock().unwrap() = 0;
        sync_once(&http, &cloud, &session, &store).await.unwrap();
        assert!(*asked.lock().unwrap() <= 3);
        assert_eq!(left(&store), ["tt250", "tt77"]);
    }

    /// A refusal that isn't about a row (a server without a column, one that is down, a full
    /// account) is not looked for among them: the table waits, at one request a sync.
    #[tokio::test]
    async fn a_refusal_of_the_whole_table_is_asked_once() {
        use wiremock::{Mock, MockServer, Request, ResponseTemplate, matchers::method};
        for (code, body) in [
            (
                400,
                r#"{"code":"PGRST204","message":"Could not find the 'x' column"}"#,
            ),
            (
                400,
                r#"{"code":"P0001","message":"row limit reached for library"}"#,
            ),
            (400, r#"{"code":"P0001","message":"server storage full"}"#),
            (403, r#"{"code":"42501","message":"permission denied"}"#),
            (500, ""),
        ] {
            let server = MockServer::start().await;
            Mock::given(method("GET"))
                .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([])))
                .mount(&server)
                .await;
            let asked: std::sync::Arc<Mutex<usize>> = Default::default();
            let count = asked.clone();
            Mock::given(method("POST"))
                .respond_with(move |req: &Request| {
                    if !req.url.path().ends_with("/library") {
                        return ResponseTemplate::new(201);
                    }
                    *count.lock().unwrap() += 1;
                    ResponseTemplate::new(code).set_body_string(body)
                })
                .mount(&server)
                .await;
            let (cloud, session) = cloud_at(&server.uri());
            let st = Store::open_in_memory().unwrap();
            for i in 0..20 {
                st.add_to_library(SEEDED_PROFILE, &format!("tt{i}"), "movie", "A", None)
                    .unwrap();
            }
            let store = Mutex::new(st);
            let done = sync_once(&reqwest::Client::new(), &cloud, &session, &store)
                .await
                .unwrap();
            assert!(done.push_error.is_some());
            assert_eq!(*asked.lock().unwrap(), 1, "{code} {body}");
            assert_eq!(store.lock().unwrap().outbox().unwrap().library.len(), 20);
        }
    }

    /// The sync server at `url`, signed in.
    fn cloud_at(url: &str) -> (Cloud, Session) {
        let cloud = Cloud {
            url: url.into(),
            anon_key: "anon".into(),
        };
        let session = Session {
            access_token: "t".into(),
            refresh_token: "r".into(),
            expires_at: i64::MAX / 2,
            user_id: "u".into(),
            email: String::new(),
        };
        (cloud, session)
    }

    /// A server from before the lists tables answers 404 for them: the sync still lands
    /// everything else, and the lists wait here, still marked changed, for a server that has
    /// them.
    #[tokio::test]
    async fn a_server_without_lists_still_syncs_the_rest() {
        use wiremock::{Mock, MockServer, Request, ResponseTemplate, matchers::method};
        let server = MockServer::start().await;
        let missing = |req: &Request| {
            let p = req.url.path();
            p.ends_with("/lists") || p.ends_with("/list_items")
        };
        Mock::given(method("GET"))
            .respond_with(move |req: &Request| {
                if missing(req) {
                    return ResponseTemplate::new(404).set_body_string(
                        r#"{"code":"PGRST205","message":"Could not find the table"}"#,
                    );
                }
                ResponseTemplate::new(200).set_body_json(serde_json::json!([]))
            })
            .mount(&server)
            .await;
        let posted: std::sync::Arc<Mutex<Vec<String>>> = Default::default();
        let log = posted.clone();
        Mock::given(method("POST"))
            .respond_with(move |req: &Request| {
                if missing(req) {
                    return ResponseTemplate::new(404);
                }
                log.lock().unwrap().push(req.url.path().to_owned());
                ResponseTemplate::new(201)
            })
            .mount(&server)
            .await;
        let cloud = Cloud {
            url: server.uri(),
            anon_key: "anon".into(),
        };
        let session = Session {
            access_token: "t".into(),
            refresh_token: "r".into(),
            expires_at: i64::MAX / 2,
            user_id: "u".into(),
            email: String::new(),
        };
        let st = Store::open_in_memory().unwrap();
        let list = st.create_list(SEEDED_PROFILE, "Weekend").unwrap();
        st.add_to_list(
            SEEDED_PROFILE,
            &list.uid,
            &crate::store::LibraryItem {
                meta_id: "tt1".into(),
                meta_type: "movie".into(),
                name: "One".into(),
                poster: None,
                added_at: 0,
            },
        )
        .unwrap();
        st.add_to_library(SEEDED_PROFILE, "tt2", "movie", "Two", None)
            .unwrap();
        let store = Mutex::new(st);
        let done = sync_once(&reqwest::Client::new(), &cloud, &session, &store)
            .await
            .unwrap();
        assert!(done.push_error.is_none(), "{:?}", done.push_error);
        assert!(
            posted
                .lock()
                .unwrap()
                .iter()
                .any(|p| p.ends_with("/library"))
        );
        let left = store.lock().unwrap().outbox().unwrap();
        assert_eq!((left.lists.len(), left.list_items.len()), (1, 1));
        assert!(left.library.is_empty());
    }

    /// Lists, their titles and their deletions travel from one device to another.
    #[test]
    fn lists_travel_between_devices() {
        let item = |id: &str| crate::store::LibraryItem {
            meta_id: id.into(),
            meta_type: "movie".into(),
            name: id.into(),
            poster: None,
            added_at: 0,
        };
        let a = Store::open_in_memory().unwrap();
        let b = Store::open_in_memory().unwrap();
        // Both devices share the account's profile.
        let uid = a.uid_for_test(SEEDED_PROFILE);
        b.conn
            .execute("UPDATE profiles SET uid = ?1", [&uid])
            .unwrap();
        let weekend = a.create_list(SEEDED_PROFILE, "Weekend").unwrap();
        let other = a.create_list(SEEDED_PROFILE, "Other").unwrap();
        a.add_to_list(SEEDED_PROFILE, &weekend.uid, &item("tt1"))
            .unwrap();
        a.add_to_list(SEEDED_PROFILE, &weekend.uid, &item("tt2"))
            .unwrap();
        a.add_to_list(SEEDED_PROFILE, &other.uid, &item("tt3"))
            .unwrap();
        let out = a.outbox().unwrap();
        assert_eq!((out.lists.len(), out.list_items.len()), (2, 3));
        a.mark_pushed(&out).unwrap();
        b.apply_lists(&out.lists).unwrap();
        b.apply_list_items(&out.list_items).unwrap();
        assert_eq!(b.lists(SEEDED_PROFILE).unwrap().len(), 2);
        assert_eq!(b.list_items(SEEDED_PROFILE, &weekend.uid).unwrap().len(), 2);
        assert!(
            b.outbox().unwrap().lists.is_empty(),
            "what arrived isn't sent back"
        );

        // A removes a title and deletes a list; B follows.
        a.remove_from_list(SEEDED_PROFILE, &weekend.uid, "tt2")
            .unwrap();
        a.delete_list(SEEDED_PROFILE, &other.uid).unwrap();
        let out = a.outbox().unwrap();
        assert!(out.lists.iter().all(|r| r.deleted && r.uid == other.uid));
        assert!(out.list_items.iter().all(|r| r.deleted));
        assert_eq!(out.list_items.len(), 2);
        b.apply_lists(&out.lists).unwrap();
        b.apply_list_items(&out.list_items).unwrap();
        assert_eq!(b.lists(SEEDED_PROFILE).unwrap().len(), 1);
        assert_eq!(b.list_items(SEEDED_PROFILE, &weekend.uid).unwrap().len(), 1);
        assert!(b.list_items(SEEDED_PROFILE, &other.uid).unwrap().is_empty());
        // A late title of the deleted list (another device added it meanwhile) stays out.
        let late = ListItemRow {
            profile_uid: uid.clone(),
            list_uid: other.uid.clone(),
            meta_id: "tt9".into(),
            meta_type: "movie".into(),
            name: "Late".into(),
            poster: None,
            added_at: 1,
            updated_at: crate::clock::now() + 100,
            deleted: false,
        };
        assert_eq!(b.apply_list_items(&[late]).unwrap(), 0);
        // A list deleted elsewhere takes its titles here.
        let gone = ListRow {
            profile_uid: uid,
            uid: weekend.uid.clone(),
            name: String::new(),
            position: 0,
            updated_at: crate::clock::now() + 100,
            deleted: true,
        };
        b.apply_lists(&[gone]).unwrap();
        assert!(b.lists(SEEDED_PROFILE).unwrap().is_empty());
        assert!(
            b.list_items(SEEDED_PROFILE, &weekend.uid)
                .unwrap()
                .is_empty()
        );
    }
}
