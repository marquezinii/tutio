//! Optional cloud sync (Supabase: GoTrue auth + PostgREST), local-first.
//!
//! One sync cycle:
//! 1. **Pull** every table's rows whose server `synced_at` is past our cursor and apply
//!    them when they are at least as new as the local row (last-writer-wins on
//!    `updated_at`). Remote deletions arrive as rows with `deleted = true`.
//! 2. **Push** rows marked `dirty` locally (plus deletion tombstones) as batched upserts.
//! 3. Clear `dirty` only on rows that did not change while the push was in flight.
//!
//! Stream links (which can carry personal tokens) never leave the device.

mod account;
mod apply;
mod auth;
mod outbox;
mod rest;
mod wire;

pub use auth::SignUp;
pub use wire::{
    ACCOUNT_PREFIX, AddonChanges, AddonRow, Cloud, LibraryRow, OWNER_KEY, Outbox, ProfileRow,
    ProgressRow, Session, SettingRow, SyncReport, WatchedRow,
};

use std::collections::HashSet;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::OptionalExtension;

use crate::error::{Error, Result};
use crate::store::Store;
/// How long deletion markers are kept, here and on the server.
const TOMBSTONE_DAYS: i64 = 180;

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or_default()
}

impl Store {
    #[cfg(test)]
    fn uid_of(&self, profile_id: i64) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row(
                "SELECT uid FROM profiles WHERE id = ?1",
                [profile_id],
                |r| r.get(0),
            )
            .optional()?)
    }

    fn id_of(&self, uid: &str) -> Result<Option<i64>> {
        Ok(self
            .conn
            .prepare_cached("SELECT id FROM profiles WHERE uid = ?1")?
            .query_row([uid], |r| r.get(0))
            .optional()?)
    }

    #[cfg(test)]
    pub(crate) fn uid_for_test(&self, id: i64) -> String {
        self.uid_of(id).unwrap().unwrap()
    }
}

const TABLES: [&str; 6] = [
    "profiles", "addons", "library", "progress", "watched", "settings",
];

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

/// Live rows synced under another spelling than this app's: retired on the server, or
/// removing the add-on here would leave them live there for new devices to install again.
fn misspelled_live(rows: &[AddonRow]) -> impl Iterator<Item = &str> {
    rows.iter()
        .filter(|r| !r.deleted && normal_spelling(&r.transport_url) != r.transport_url)
        .map(|r| r.transport_url.as_str())
}

fn cursor_key(user: &str, table: &str) -> String {
    format!("sync.cursor.{user}.{table}")
}

/// Add-ons installed on another device that this one still has to fetch. Kept on the device
/// (written with the cursor that moved past them), so a failed install or push retries on the
/// next sync instead of depending on the pull overlap.
fn pending_key(user: &str) -> String {
    format!("sync.pending_addons.{user}")
}

impl Store {
    /// The main profile: the account's choice when this device has that profile, else the
    /// first one (lowest position, then uid). The tie-break is the same as `settle_owner`'s,
    /// which a new account records: with `id` here (it differs between devices) two profiles
    /// at the same position, as a restored backup can leave them, could swap the main profile
    /// on the first sync.
    pub fn owner_profile_id(&self) -> Result<Option<i64>> {
        if let Some(uid) = self.setting(OWNER_KEY)?
            && let Some(id) = self.id_of(&uid)?
        {
            return Ok(Some(id));
        }
        Ok(self
            .conn
            .query_row(
                "SELECT id FROM profiles ORDER BY position, uid LIMIT 1",
                [],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// Land one pull: every table, the cursors and the "joined" mark, in one transaction (it
    /// lands whole or not at all, and SQLite writes it in one go instead of once per row).
    pub fn apply_pull(
        &self,
        user_id: &str,
        rows: &Outbox,
        cursors: &[Option<String>; 6],
        first_sync: bool,
    ) -> Result<usize> {
        let mut pulled = 0;
        let tx = self.conn.unchecked_transaction()?;
        // First sign-in on this device: a fresh install adopts the account's profiles instead
        // of adding an empty one, and a used one merges same-name profiles (no duplicates).
        let pristine_uid = if first_sync && !rows.profiles.is_empty() && self.is_pristine()? {
            self.profiles()?.first().map(|p| p.uid.clone())
        } else {
            None
        };
        pulled += self.apply_profiles(&rows.profiles)?;
        if let Some(uid) = pristine_uid {
            self.drop_pristine_default(&uid)?;
        } else if first_sync {
            self.merge_same_name_profiles(&rows.profiles)?;
        }
        let addons = normalised_addons(&rows.addons);
        let changes = self.apply_addons(&addons)?;
        self.track_pending_addons(user_id, &addons, &changes.install)?;
        pulled += self.apply_library(&rows.library)?;
        pulled += self.apply_progress(&rows.progress)?;
        pulled += self.apply_watched(&rows.watched)?;
        pulled += self.apply_settings(&rows.settings)?;
        self.settle_owner()?;
        for (table, c) in TABLES.iter().zip(cursors) {
            if let Some(c) = c {
                self.set_setting(&cursor_key(user_id, table), c)?;
            }
        }
        self.set_setting(&format!("sync.joined.{user_id}"), "1")?;
        tx.commit()?;
        Ok(pulled)
    }

    /// After a pull: give the account a main profile when it has none yet, or when its
    /// profile was deleted. Chosen from synced data only (position, then uid), so two devices
    /// doing this at once write the same answer.
    fn settle_owner(&self) -> Result<()> {
        if let Some(uid) = self.setting(OWNER_KEY)?
            && self.id_of(&uid)?.is_some()
        {
            return Ok(());
        }
        let first: Option<String> = self
            .conn
            .query_row(
                "SELECT uid FROM profiles ORDER BY position, uid LIMIT 1",
                [],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(uid) = first {
            self.set_setting(OWNER_KEY, &uid)?;
        }
        Ok(())
    }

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
        // Deletions made for that account. Add-on removals stay: they also keep a removed
        // stock add-on from being installed again at launch.
        tx.execute("DELETE FROM tombstones WHERE kind <> 'addon'", [])?;
        let keys = TABLES
            .iter()
            .map(|t| cursor_key(user_id, t))
            .chain([format!("sync.joined.{user_id}"), pending_key(user_id)]);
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
        let mut rows = self.pending_addons(user)?;
        rows.retain(|r| r.transport_url != url);
        self.set_pending_addons(user, &rows)
    }

    /// Fold a pull's add-on rows into the pending list: new installs join it, rows deleted
    /// or already installed here leave it. Rows come oldest first, so the last one wins.
    fn track_pending_addons(
        &self,
        user: &str,
        pulled: &[AddonRow],
        install: &[String],
    ) -> Result<()> {
        let mut rows = self.pending_addons(user)?;
        for r in pulled {
            rows.retain(|p| p.transport_url != r.transport_url);
            if !r.deleted && install.contains(&r.transport_url) {
                rows.push(r.clone());
            }
        }
        let installed: Vec<String> = {
            let mut stmt = self.conn.prepare("SELECT transport_url FROM addons")?;
            stmt.query_map([], |q| q.get(0))?
                .collect::<rusqlite::Result<_>>()?
        };
        rows.retain(|r| !installed.contains(&r.transport_url));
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

/// Run one pull-then-push cycle. The store lock is only held between network calls.
pub async fn sync_once(
    http: &reqwest::Client,
    cloud: &Cloud,
    session: &Session,
    store: &Mutex<Store>,
) -> Result<SyncOutcome> {
    let mut report = SyncReport::default();
    let epoch = "1970-01-01T00:00:00+00:00".to_owned();
    let cursor = |table: &str| -> String {
        store
            .lock()
            .unwrap()
            .setting(&cursor_key(&session.user_id, table))
            .ok()
            .flatten()
            .unwrap_or_else(|| epoch.clone())
    };

    // 1. pull (profiles first so the other tables can map profile uids)
    // The first sync of this device with this account: recorded once it succeeds, not read
    // off the cursor, which stays at the start while the account is still empty (and would
    // run the joining steps again on every sync).
    let joined_key = format!("sync.joined.{}", session.user_id);
    // Devices that synced before this marker existed have a cursor past the start.
    let first_sync =
        store.lock().unwrap().setting(&joined_key)?.is_none() && cursor("profiles") == epoch;
    let (profiles, c1) = cloud
        .pull::<ProfileRow>(http, session, "profiles", "uid", &cursor("profiles"))
        .await?;
    let (addons, c2) = cloud
        .pull::<AddonRow>(http, session, "addons", "transport_url", &cursor("addons"))
        .await?;
    let (library, c3) = cloud
        .pull::<LibraryRow>(
            http,
            session,
            "library",
            "profile_uid,meta_id",
            &cursor("library"),
        )
        .await?;
    let (progress, c4) = cloud
        .pull::<ProgressRow>(
            http,
            session,
            "progress",
            "profile_uid,video_id",
            &cursor("progress"),
        )
        .await?;
    let (watched, c5) = cloud
        .pull::<WatchedRow>(
            http,
            session,
            "watched",
            "profile_uid,item_id",
            &cursor("watched"),
        )
        .await?;
    let (settings, c6) = cloud
        .pull::<SettingRow>(http, session, "settings", "key", &cursor("settings"))
        .await?;
    {
        let pulled = Outbox {
            profiles,
            addons,
            library,
            progress,
            watched,
            settings,
        };
        let cursors = [c1, c2, c3, c4, c5, c6];
        report.pulled +=
            store
                .lock()
                .unwrap()
                .apply_pull(&session.user_id, &pulled, &cursors, first_sync)?;
    }

    // 2. push
    // Each table on its own: one rejected batch must not stop the others from syncing.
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
            let (gone, live): (Vec<_>, Vec<_>) =
                out.$field.iter().cloned().partition(|r| r.deleted);
            for rows in [gone, live] {
                match cloud.push(http, session, $table, &rows).await {
                    Ok(()) => done.$field.extend(rows),
                    Err(e) => {
                        failure.get_or_insert(e);
                        break;
                    }
                }
            }
        };
    }
    push!(profiles, "profiles");
    if failure.is_some() {
        // The account may lack this push's new profiles. Their rows would land under a
        // profile other devices don't have: skipped there while their cursors move past, so
        // never seen once the profile arrives. They stay marked here until it goes up.
        let known = store.lock().unwrap().cloud_profile_uids()?;
        out.library.retain(|r| known.contains(&r.profile_uid));
        out.progress.retain(|r| known.contains(&r.profile_uid));
        out.watched.retain(|r| known.contains(&r.profile_uid));
    }
    push!(addons, "addons");
    push!(library, "library");
    push!(progress, "progress");
    push!(watched, "watched");
    // Settings are never deleted, only changed.
    match cloud.push(http, session, "settings", &out.settings).await {
        Ok(()) => done.settings = out.settings.clone(),
        Err(e) => {
            failure.get_or_insert(e);
        }
    }
    report.pushed = done.len();
    let st = store.lock().unwrap();
    st.mark_pushed(&done)?;
    // Sent deletions older than the server keeps them (see the 20261216 migration).
    st.conn.execute(
        "DELETE FROM tombstones WHERE dirty = 0 AND deleted_at < ?1",
        [now() - TOMBSTONE_DAYS * 86_400],
    )?;
    Ok(SyncOutcome {
        report,
        install: st.pending_addons(&session.user_id)?,
        push_error: failure,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{DEFAULT_PROFILE, Progress};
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
            s.add_to_library(DEFAULT_PROFILE, &format!("tt{i:07}"), "movie", "Film", None)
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

    /// Every pull re-reads the last two minutes (OVERLAP_SECS), so right after a big push the
    /// next sync gets its own rows back. Telling them apart must not hold the store for long.
    #[test]
    fn echoed_rows_apply_quickly_on_a_big_store() {
        let s = Store::open_in_memory().unwrap();
        for i in 0..19_000 {
            s.add_to_library(DEFAULT_PROFILE, &format!("tt{i:07}"), "movie", "Film", None)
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

    #[test]
    fn every_device_agrees_on_the_main_profile() {
        let a = Store::open_in_memory().unwrap();
        a.create_profile("Ana", "#8CA0C8", None).unwrap();
        a.create_profile("Leo", "#8CA0C8", None).unwrap();
        a.settle_owner().unwrap();
        let owner = a.setting(OWNER_KEY).unwrap().unwrap();
        assert_eq!(owner, a.uid_for_test(DEFAULT_PROFILE));

        // Device B gets the same profiles in another order, so its local ids differ.
        let b = Store::open_in_memory().unwrap();
        let mut rows = a.outbox().unwrap().profiles;
        rows.reverse();
        b.apply_profiles(&rows).unwrap();
        b.apply_settings(&a.outbox().unwrap().settings).unwrap();
        b.settle_owner().unwrap();
        let on_b = b.owner_profile_id().unwrap().unwrap();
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
        for id in [DEFAULT_PROFILE, leo] {
            s.restore_profile_look(
                id,
                &crate::store::ProfileData {
                    position: Some(0),
                    ..Default::default()
                },
            )
            .unwrap();
        }
        let before = s.owner_profile_id().unwrap().unwrap();
        let first_uid = [DEFAULT_PROFILE, leo]
            .map(|id| s.uid_for_test(id))
            .into_iter()
            .min()
            .unwrap();
        assert_eq!(
            s.uid_for_test(before),
            first_uid,
            "ties go to the lower uid"
        );
        s.settle_owner().unwrap();
        assert_eq!(s.owner_profile_id().unwrap(), Some(before));
    }

    #[test]
    fn after_deleting_the_account_another_one_gets_no_more_profiles_than_it_has_room_for() {
        // This device synced 3 profiles to account X.
        let st = Store::open_in_memory().unwrap();
        st.create_profile("L1", "#8CA0C8", None).unwrap();
        st.create_profile("L2", "#8CA0C8", None).unwrap();
        st.add_to_library(DEFAULT_PROFILE, "tt1", "movie", "One", None)
            .unwrap();
        st.remove_from_library(DEFAULT_PROFILE, "tt1").unwrap();
        st.mark_pushed(&st.outbox().unwrap()).unwrap();
        st.set_setting(&cursor_key("x", "library"), "2026-12-17T10:00:00+00:00")
            .unwrap();
        st.set_setting("sync.joined.x", "1").unwrap();

        st.forget_deleted_account("x").unwrap();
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
        st.add_to_library(DEFAULT_PROFILE, "tt1", "movie", "Known", None)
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
}
