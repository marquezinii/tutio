use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::RwLock;
use tutio_core::store::SEEDED_PROFILE;
use tutio_core::{Addon, AddonClient, CINEMETA_URL, OPENSUBTITLES_URL, Store, keys};
use tutio_stream::StreamEngine;

use crate::player::{NewPlayer, SharedPlayer};

pub struct AppState {
    pub store: Mutex<Store>,
    pub client: AddonClient,
    /// Every installed addon in user order, including disabled ones.
    pub addons: RwLock<Vec<Addon>>,
    /// Whose library, progress and seen marks are in use.
    pub profile: Mutex<i64>,
    /// The torrent engine, started on the first torrent. Taken out by [`stop_engine`]
    /// (exit, an update about to install): the next torrent starts a fresh one.
    ///
    /// [`stop_engine`]: Self::stop_engine
    engine: Mutex<Option<Arc<StreamEngine>>>,
    /// Held while an engine starts, so two first plays don't start two.
    engine_start: tokio::sync::Mutex<()>,
    pub player: Mutex<Option<SharedPlayer>>,
    /// The app's own player (libmpv, Media3...), built on first playback.
    new_player: NewPlayer,
    /// Cloud sync: backend config (None = sync unavailable) and the signed-in session.
    pub cloud: Mutex<Option<tutio_core::sync::Cloud>>,
    pub sync_session: Mutex<Option<tutio_core::sync::Session>>,
    pub sync_status: Mutex<SyncStatus>,
    /// Serialises sync cycles so two never run at once.
    pub sync_lock: tokio::sync::Mutex<()>,
    /// Torrent currently feeding the player, closed when playback stops.
    pub active_torrent: Mutex<Option<String>>,
    /// Bumped by every play/stop, so a slow attempt that finishes after the player moved on
    /// (automatic mode skipping a source) is discarded instead of hijacking playback.
    pub play_gen: std::sync::atomic::AtomicU64,
    /// Held while `play` checks it is still current and loads, and while `player_stop` moves
    /// the generation on and stops: a stop can't fall between a play's check and its load.
    pub play_lock: Mutex<()>,
    /// Titles and art in the app's language (None: the build has no TMDB token).
    pub tmdb: Option<tutio_core::tmdb::Tmdb>,
    /// Limits requests to TMDB at once, across every batch the UI sends.
    pub tmdb_gate: tokio::sync::Semaphore,
    /// TMDB failures in a row: past a few, it rests for a few minutes.
    pub tmdb_breaker: Mutex<crate::tmdb_gate::Breaker>,
    /// A player build holds `player` (see [`AppState::player_now`]).
    player_building: AtomicBool,
    cache_dir: PathBuf,
    /// Automatic mode's links gathered lately (the next episode's, prefetched).
    pub sources: Arc<crate::sources_cache::SourceCache>,
    /// Held while a PIN is checked, so two tries at once can't both count from the same
    /// record (the record itself is in the store: `tutio_core::store::PinTries`).
    pub pin_turn: Mutex<()>,
    /// Trakt and SIMKL (each `None` inside when the build has no client id for it).
    pub trackers: Arc<tutio_core::trackers::Trackers>,
    /// What the services were last told about the player (`tutio_core::trackers::Scrobbler`).
    pub scrobbler: Mutex<tutio_core::trackers::Scrobbler>,
    /// Connections waiting for the person to type their code: the code to poll with, for the
    /// profile that asked (a profile switch mid-way can't connect the wrong one).
    pub connecting: Mutex<std::collections::HashMap<(i64, tutio_core::trackers::Service), String>>,
}

pub type Shared<'a> = tauri::State<'a, AppState>;

/// Last sync outcome, shown in Settings.
#[derive(Debug, Clone, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncStatus {
    pub last_sync: Option<i64>,
    pub error: Option<String>,
    /// The last error was the server refusing this device's sign-in: signing in again (same
    /// account) is the fix, and keeps what hasn't been sent yet.
    pub needs_sign_in: bool,
}

impl SyncStatus {
    pub fn failed(&mut self, e: &tutio_core::Error) {
        self.error = Some(e.to_string());
        self.needs_sign_in = e.is_auth_failure();
    }

    pub fn succeeded(&mut self, at: i64) {
        self.last_sync = Some(at);
        self.error = None;
        self.needs_sign_in = false;
    }
}

/// A self-hosted sync server from Settings: `Ok(None)` when both fields are empty (the official
/// server), `Ok(Some((url, key)))` when both are filled and the address is safe to send a
/// password to. The URL comes back normalized, without a trailing slash.
pub fn custom_server(url: &str, key: &str) -> Result<Option<(String, String)>, &'static str> {
    let (url, key) = (url.trim(), key.trim());
    match (url.is_empty(), key.is_empty()) {
        (true, true) => return Ok(None),
        (false, false) => {}
        _ => return Err("sync_server_incomplete"),
    }
    let parsed = url::Url::parse(url).map_err(|_| "sync_server_insecure")?;
    let host = parsed.host().ok_or("sync_server_insecure")?;
    let secure = match parsed.scheme() {
        "https" => true,
        // Plain http only where nobody else is on the way: this computer or the home network.
        "http" => is_local_host(&host),
        _ => false,
    };
    if !secure {
        return Err("sync_server_insecure");
    }
    let normalized = parsed.as_str().trim_end_matches('/').to_owned();
    Ok(Some((normalized, key.to_owned())))
}

/// Loopback, private LAN (RFC 1918), link-local, or IPv6 unique-local (fc00::/7).
fn is_local_host(host: &url::Host<&str>) -> bool {
    match host {
        url::Host::Domain(d) => *d == "localhost",
        url::Host::Ipv4(ip) => ip.is_loopback() || ip.is_private() || ip.is_link_local(),
        url::Host::Ipv6(ip) => ip.is_loopback() || (ip.segments()[0] & 0xfe00) == 0xfc00,
    }
}

/// The TMDB token is baked in at build time (`TUTIO_TMDB_TOKEN`, a CI secret); the same
/// variable at run time wins, to try a token on a development machine without rebuilding.
pub fn tmdb_token() -> Option<String> {
    std::env::var("TUTIO_TMDB_TOKEN")
        .ok()
        .or_else(|| option_env!("TUTIO_TMDB_TOKEN").map(str::to_owned))
        .filter(|t| !t.trim().is_empty())
}

/// A tracker's public client id, baked in at build time (`TUTIO_TRAKT_CLIENT_ID`,
/// `TUTIO_SIMKL_CLIENT_ID`, CI secrets); the same variable at run time wins, to try one on a
/// development machine. Without it the service doesn't show (the integrations design, §1).
fn tracker_client_id(runtime: &str, built: Option<&str>) -> Option<String> {
    std::env::var(runtime)
        .ok()
        .or_else(|| built.map(str::to_owned))
        .filter(|t| !t.trim().is_empty())
}

/// The services this build can reach.
pub fn tracker_services(client: &AddonClient) -> tutio_core::trackers::Trackers {
    use tutio_core::trackers::{Simkl, Trackers, Trakt};
    let trakt = tracker_client_id(
        "TUTIO_TRAKT_CLIENT_ID",
        option_env!("TUTIO_TRAKT_CLIENT_ID"),
    )
    .map(|id| Trakt::new(client.clone(), &id));
    let simkl = tracker_client_id(
        "TUTIO_SIMKL_CLIENT_ID",
        option_env!("TUTIO_SIMKL_CLIENT_ID"),
    )
    .map(|id| Simkl::new(client.clone(), &id));
    Trackers::new(trakt, simkl)
}

/// The official backend is baked in at build time (`TUTIO_SUPABASE_URL` / `_KEY`);
/// a self-hosted one can be set in Settings and wins over it. A self-hosted address that is
/// set but incomplete or unsafe leaves sync unavailable: it never falls back to the official
/// server, which would take a password typed for another one.
pub fn cloud_config(store: &Store) -> Option<tutio_core::sync::Cloud> {
    let saved = |key| store.setting(key).ok().flatten().unwrap_or_default();
    let (url, key) = (saved(keys::SYNC_URL), saved(keys::SYNC_KEY));
    let (url, key) = if url.trim().is_empty() {
        // CI always defines these; they are empty until the official backend exists.
        (
            option_env!("TUTIO_SUPABASE_URL")
                .filter(|v| !v.trim().is_empty())?
                .to_owned(),
            option_env!("TUTIO_SUPABASE_KEY")
                .filter(|v| !v.trim().is_empty())?
                .to_owned(),
        )
    } else {
        custom_server(&url, &key).ok()??
    };
    Some(tutio_core::sync::Cloud {
        url: url.trim().to_owned(),
        anon_key: key.trim().to_owned(),
    })
}

impl AppState {
    pub fn init(app: &AppHandle, new_player: NewPlayer) -> anyhow::Result<Self> {
        let data_dir = app.path().app_data_dir()?;
        std::fs::create_dir_all(&data_dir)?;
        let store = Store::open(data_dir.join("tutio.db"))?;
        // Responses older than a month are never shown again; keep the file small.
        let _ = store.cache_prune(30 * 24 * 3600);
        // Links nobody played for a month say nothing any more.
        let _ = store.prune_source_records(30 * 24 * 3600);
        let addons = store.addons()?;
        let profiles = store.profiles()?;
        let profile = store
            .setting(keys::ACTIVE_PROFILE)?
            .and_then(|v| v.parse::<i64>().ok())
            .filter(|id| profiles.iter().any(|p| p.id == *id))
            .or_else(|| profiles.first().map(|p| p.id))
            .unwrap_or(SEEDED_PROFILE);

        let cloud = cloud_config(&store);
        let session = store
            .setting(keys::SYNC_SESSION)?
            .and_then(|v| serde_json::from_str::<tutio_core::sync::Session>(&v).ok());

        let client = AddonClient::default();
        let trackers = Arc::new(tracker_services(&client));
        let tmdb =
            tmdb_token().and_then(|t| tutio_core::tmdb::Tmdb::new(client.http().clone(), &t));
        let state = Self {
            store: Mutex::new(store),
            client,
            addons: RwLock::new(addons),
            profile: Mutex::new(profile),
            engine: Default::default(),
            engine_start: Default::default(),
            player: Mutex::new(None),
            cloud: Mutex::new(cloud),
            sync_session: Mutex::new(session),
            sync_status: Mutex::new(SyncStatus::default()),
            sync_lock: tokio::sync::Mutex::new(()),
            active_torrent: Mutex::new(None),
            play_gen: Default::default(),
            play_lock: Mutex::new(()),
            tmdb,
            tmdb_gate: tokio::sync::Semaphore::new(crate::tmdb_gate::PARALLEL),
            tmdb_breaker: Default::default(),
            player_building: Default::default(),
            cache_dir: app.path().app_cache_dir()?.join("torrents"),
            sources: Default::default(),
            pin_turn: Default::default(),
            trackers,
            scrobbler: Default::default(),
            connecting: Default::default(),
            new_player,
        };
        state.offer_default_addons(app);
        Ok(state)
    }

    /// The default add-ons this device hasn't settled yet. The same starting set as Stremio:
    /// catalog/metadata and subtitles. Each is offered until it installs once (an offline first
    /// launch tries again next time), and never again after that: removing one sticks, and
    /// removing them all doesn't bring them back. One already installed, or removed by the
    /// person, is marked as settled here.
    fn pending_default_addons(&self) -> Vec<&'static str> {
        let st = self.store.lock().unwrap();
        let installed = |url: &str| {
            self.addons
                .try_read()
                .is_ok_and(|a| a.iter().any(|a| a.transport_url == url))
        };
        [CINEMETA_URL, OPENSUBTITLES_URL]
            .into_iter()
            .filter(|url| {
                let key = default_marker(url);
                if st.setting(&key).ok().flatten().is_some() {
                    return false;
                }
                // Already here, or removed by the person: settled.
                if installed(url) || st.addon_was_removed(url).unwrap_or(false) {
                    let _ = st.set_setting(&key, "1");
                    return false;
                }
                true
            })
            .collect()
    }

    /// Installs the default add-ons still pending, in the background. Called by `init`.
    fn offer_default_addons(&self, app: &AppHandle) {
        let defaults = self.pending_default_addons();
        if defaults.is_empty() {
            return;
        }
        let handle = app.clone();
        tauri::async_runtime::spawn(async move {
            // This runs before setup hands the state to Tauri (`manage` comes after `init`
            // returns); `state()` would panic, and with panic=abort close the app.
            let state = loop {
                if let Some(state) = handle.try_state::<AppState>() {
                    break state;
                }
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            };
            for url in defaults {
                match state.install_addon(url).await {
                    Ok(_) => {
                        let st = state.store.lock().unwrap();
                        let _ = st.mark_default_addon(url);
                        // Marked only once it worked, so an offline first launch tries again.
                        let _ = st.set_setting(&default_marker(url), "1");
                        drop(st);
                        let _ = handle.emit("addons-changed", ());
                    }
                    Err(e) => {
                        tracing::warn!(error = %e, url, "could not install default addon")
                    }
                }
            }
        });
    }

    pub fn profile(&self) -> i64 {
        *self.profile.lock().unwrap()
    }

    /// A setting as saved, for the commands that read one and carry on without it: one that
    /// can't be read counts as unset.
    pub fn setting(&self, key: &str) -> Option<String> {
        self.store.lock().unwrap().setting(key).ok().flatten()
    }

    /// After a sync the active profile may be gone (merged into the account's copy, or deleted
    /// on another device). Falls back to the first profile; returns true when it switched.
    pub fn ensure_active_profile(&self) -> bool {
        let st = self.store.lock().unwrap();
        let profiles = st.profiles().unwrap_or_default();
        let mut active = self.profile.lock().unwrap();
        if profiles.iter().any(|p| p.id == *active) {
            return false;
        }
        let Some(first) = profiles.first() else {
            return false;
        };
        *active = first.id;
        let _ = st.set_setting(keys::ACTIVE_PROFILE, &first.id.to_string());
        true
    }

    /// Whether the active profile is the main profile (the same one on every device). The
    /// rule is the core's (`Store::is_main_profile`).
    pub fn is_main_profile(&self) -> bool {
        let active = *self.profile.lock().unwrap();
        let st = self.store.lock().unwrap();
        st.is_main_profile(active).unwrap_or(true)
    }

    /// Whether Discord may hear what the profile in use watches: the device's switch is on and
    /// it is not a kids profile (`tutio_core::presence::may_show`). Asked at every update, so a
    /// kids profile never sends anything even with the switch left on by someone else. A
    /// database that can't say counts as no.
    pub fn presence_allowed(&self) -> bool {
        let active = self.profile();
        let st = self.store.lock().unwrap();
        let switch = st.setting(keys::DISCORD_PRESENCE).ok().flatten();
        let kids = st.is_kids(active).unwrap_or(true);
        tutio_core::presence::may_show(tutio_core::presence::switched_on(switch.as_deref()), kids)
    }

    /// Importing, restoring a backup, signing out and pointing sync elsewhere are not for a
    /// kids profile (`Store::may_manage_device`, R-PROF-10).
    pub fn check_manage_device(&self) -> Result<(), String> {
        let active = *self.profile.lock().unwrap();
        let may = self.store.lock().unwrap().may_manage_device(active);
        if may.unwrap_or(true) {
            Ok(())
        } else {
            Err("kids_profile".into())
        }
    }

    /// Add-ons are shared by every profile. With the family lock on, the other profiles use
    /// them as they are (grandparents can't break the setup by accident): `Store::may_change_addons`.
    pub fn check_family_lock(&self) -> Result<(), String> {
        let active = *self.profile.lock().unwrap();
        let may = self.store.lock().unwrap().may_change_addons(active);
        if may.unwrap_or(true) {
            Ok(())
        } else {
            Err("addons_locked".into())
        }
    }

    /// Addons that should be queried (installed and enabled), in user order.
    pub async fn enabled_addons(&self) -> Vec<Addon> {
        self.addons
            .read()
            .await
            .iter()
            .filter(|a| a.enabled)
            .cloned()
            .collect()
    }

    /// Re-read the addon list from the database after bulk changes.
    pub async fn reload_addons(&self) -> anyhow::Result<()> {
        let fresh = self.store.lock().unwrap().addons()?;
        *self.addons.write().await = fresh;
        Ok(())
    }

    pub async fn install_addon(&self, url: &str) -> anyhow::Result<Addon> {
        let addon = self.client.install(url).await?;
        {
            let st = self.store.lock().unwrap();
            st.upsert_addon(&addon)?;
            // Adding an add-on that is here but switched off switches it back on: the list
            // shows it on, so the store (and the account) must say so too.
            if st
                .addons()?
                .iter()
                .any(|a| a.transport_url == addon.transport_url && !a.enabled)
            {
                st.set_addon_enabled(&addon.transport_url, true)?;
            }
        }
        let mut addons = self.addons.write().await;
        match addons
            .iter_mut()
            .find(|a| a.transport_url == addon.transport_url)
        {
            Some(existing) => *existing = addon.clone(),
            None => addons.push(addon.clone()),
        }
        Ok(addon)
    }

    /// The torrent engine, started if none is running.
    pub async fn engine(&self) -> anyhow::Result<Arc<StreamEngine>> {
        let _starting = self.engine_start.lock().await;
        if let Some(engine) = self.running_engine() {
            return Ok(engine);
        }
        let engine = Arc::new(StreamEngine::start(&self.cache_dir).await?);
        *self.engine.lock().unwrap() = Some(engine.clone());
        Ok(engine)
    }

    /// What a crash or a killed app left in the torrent cache: cleared while no engine runs
    /// (holding the start lock, so a first play waits for it).
    pub async fn clear_stale_cache(&self) {
        let _starting = self.engine_start.lock().await;
        if self.running_engine().is_some() {
            return;
        }
        if let Err(e) = tutio_stream::clear_cache(&self.cache_dir).await {
            tracing::warn!(error = %format!("{e:#}"), "stale torrent cache not cleared");
        }
    }

    /// The torrent engine if one is running (nothing to close or report otherwise).
    pub fn running_engine(&self) -> Option<Arc<StreamEngine>> {
        self.engine.lock().unwrap().clone()
    }

    /// Stop every torrent and drop their cache. A later torrent starts a new engine, so the
    /// app keeps working when an update that stopped it fails to install.
    pub async fn stop_engine(&self) {
        // Waits for an engine that is starting: it is stopped too, instead of landing in the
        // slot after this ran (and deleting the cache under the next one). Not for ever: a
        // start that hangs must not keep the app from closing or an update from installing.
        let _starting =
            tokio::time::timeout(std::time::Duration::from_secs(10), self.engine_start.lock())
                .await
                .ok();
        let engine = self.engine.lock().unwrap().take();
        // The playing torrent went with its engine: a later play mustn't close the same hash
        // on the next engine (it would delete the stream it just opened).
        self.active_torrent.lock().unwrap().take();
        if let Some(engine) = engine {
            engine.shutdown().await;
        }
    }

    /// The player, created on first use. Waits for a build running elsewhere: for async
    /// commands. Commands on the main thread use [`Self::player_now`].
    pub fn player(&self, app: &AppHandle) -> anyhow::Result<SharedPlayer> {
        shared_or_built(&self.player, &self.player_building, || {
            (self.new_player)(app)
        })
    }

    /// The player, for sync commands (they run on the main thread): `player_busy` instead of
    /// waiting while it is being built elsewhere, since building it waits for the main thread.
    pub fn player_now(&self, app: &AppHandle) -> anyhow::Result<SharedPlayer> {
        shared_or_built_now(&self.player, &self.player_building, || {
            (self.new_player)(app)
        })
    }
}

/// What `slot` holds, else what `build` makes, kept there. Built under the slot, so there is
/// only ever one (the page sets a property on mount while `play` starts; two builds meant two
/// mpv instances on the window). `building` says a build holds the slot.
fn shared_or_built<T: Clone>(
    slot: &Mutex<Option<T>>,
    building: &AtomicBool,
    build: impl FnOnce() -> anyhow::Result<T>,
) -> anyhow::Result<T> {
    fill(&mut slot.lock().unwrap(), building, build)
}

/// As [`shared_or_built`], but never waits for a build held elsewhere (`player_busy`): the
/// build may be waiting for this very thread. A slot held only for a moment (a clone) is
/// waited for.
fn shared_or_built_now<T: Clone>(
    slot: &Mutex<Option<T>>,
    building: &AtomicBool,
    build: impl FnOnce() -> anyhow::Result<T>,
) -> anyhow::Result<T> {
    loop {
        match slot.try_lock() {
            Ok(mut held) => return fill(&mut held, building, build),
            // A builder sets `building` right after taking the slot: seen here, or the slot
            // comes free.
            Err(std::sync::TryLockError::WouldBlock) => {
                if building.load(Ordering::SeqCst) {
                    anyhow::bail!("player_busy");
                }
                std::thread::yield_now();
            }
            Err(std::sync::TryLockError::Poisoned(e)) => {
                return fill(&mut e.into_inner(), building, build);
            }
        }
    }
}

fn fill<T: Clone>(
    held: &mut Option<T>,
    building: &AtomicBool,
    build: impl FnOnce() -> anyhow::Result<T>,
) -> anyhow::Result<T> {
    if let Some(p) = held.as_ref() {
        return Ok(p.clone());
    }
    building.store(true, Ordering::SeqCst);
    let built = build();
    building.store(false, Ordering::SeqCst);
    Ok(held.insert(built?).clone())
}

/// Device setting saying a stock add-on was offered here. OpenSubtitles keeps the key copies
/// from before this marker already have.
fn default_marker(url: &str) -> String {
    if url == OPENSUBTITLES_URL {
        keys::DEFAULTS_OPENSUBTITLES.into()
    } else {
        keys::DEFAULTS_CINEMETA.into()
    }
}

/// Test seam: the state without a Tauri app (no player, no TMDB, nothing on disk but the
/// store given).
#[cfg(test)]
impl AppState {
    pub(crate) fn for_tests(store: Store) -> Self {
        let profile = store.profiles().unwrap()[0].id;
        Self {
            store: Mutex::new(store),
            client: AddonClient::default(),
            addons: RwLock::new(Vec::new()),
            profile: Mutex::new(profile),
            engine: Default::default(),
            engine_start: Default::default(),
            player: Mutex::new(None),
            cloud: Mutex::new(None),
            sync_session: Mutex::new(None),
            sync_status: Mutex::new(SyncStatus::default()),
            sync_lock: tokio::sync::Mutex::new(()),
            active_torrent: Mutex::new(None),
            play_gen: Default::default(),
            play_lock: Mutex::new(()),
            tmdb: None,
            tmdb_gate: tokio::sync::Semaphore::new(crate::tmdb_gate::PARALLEL),
            tmdb_breaker: Default::default(),
            player_building: Default::default(),
            cache_dir: std::env::temp_dir().join("tutio-test-torrents"),
            sources: Default::default(),
            pin_turn: Default::default(),
            trackers: Arc::new(tutio_core::trackers::Trackers::new(None, None)),
            scrobbler: Default::default(),
            connecting: Default::default(),
            new_player: Box::new(|_| anyhow::bail!("no player in tests")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::custom_server;

    use super::AppState;
    use tutio_core::Store;
    use tutio_core::keys::{FAMILY_LOCK, MAIN_PROFILE};

    /// Stopping the engine forgets the torrent that was playing on it: the next play of the
    /// same hash runs on a new engine, and closing the old one's would delete it there.
    #[test]
    fn stopping_the_engine_forgets_the_playing_torrent() {
        let state = AppState::for_tests(Store::open_in_memory().unwrap());
        *state.active_torrent.lock().unwrap() = Some("ab".repeat(20));
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(state.stop_engine());
        assert!(state.active_torrent.lock().unwrap().is_none());
    }

    /// One player, ever: a second caller while the first builds waits for it and gets the
    /// same one. (The page sets a property on mount while `play` starts: two builds meant two
    /// mpv instances on the window, and the one dropped told the page playback had ended.)
    #[test]
    fn the_player_is_built_once_even_when_asked_twice_at_once() {
        use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
        let slot = std::sync::Mutex::new(None::<u32>);
        let building = AtomicBool::new(false);
        let builds = AtomicU32::new(0);
        let build = || {
            builds.fetch_add(1, Ordering::SeqCst);
            std::thread::sleep(std::time::Duration::from_millis(50));
            Ok(7)
        };
        std::thread::scope(|s| {
            let a = s.spawn(|| super::shared_or_built(&slot, &building, build).unwrap());
            let b = s.spawn(|| super::shared_or_built(&slot, &building, build).unwrap());
            assert_eq!((a.join().unwrap(), b.join().unwrap()), (7, 7));
        });
        assert_eq!(builds.load(Ordering::SeqCst), 1);
        // A failed build leaves the slot empty for the next try.
        let slot = std::sync::Mutex::new(None::<u32>);
        assert!(super::shared_or_built(&slot, &building, || anyhow::bail!("no libmpv")).is_err());
        assert!(slot.lock().unwrap().is_none());
        assert!(!building.load(Ordering::SeqCst));
    }

    /// The main thread never waits for a build running elsewhere: building waits for the main
    /// thread (the window handle), so waiting there froze the app for good. It is told the
    /// player is busy instead, and builds the player itself when nobody else is.
    #[test]
    fn the_main_thread_never_waits_for_a_build_elsewhere() {
        use std::sync::atomic::AtomicBool;
        use std::sync::mpsc;
        let slot = std::sync::Mutex::new(None::<u32>);
        let building = AtomicBool::new(false);
        let (started_tx, started) = mpsc::channel();
        let (release, release_rx) = mpsc::channel::<()>();
        let (slot_ref, building_ref) = (&slot, &building);
        std::thread::scope(|s| {
            let builder = s.spawn(move || {
                super::shared_or_built(slot_ref, building_ref, move || {
                    started_tx.send(()).unwrap();
                    release_rx.recv().unwrap();
                    Ok(1)
                })
            });
            started.recv().unwrap();
            let now = super::shared_or_built_now(&slot, &building, || Ok(2));
            assert_eq!(
                now.unwrap_err().to_string(),
                "player_busy",
                "answered without waiting"
            );
            release.send(()).unwrap();
            assert_eq!(builder.join().unwrap().unwrap(), 1);
        });
        assert_eq!(
            super::shared_or_built_now(&slot, &building, || Ok(3)).unwrap(),
            1
        );
        let empty = std::sync::Mutex::new(None::<u32>);
        assert_eq!(
            super::shared_or_built_now(&empty, &building, || Ok(4)).unwrap(),
            4
        );
    }

    /// The main profile: the account's choice when set, else the first profile. Only it may
    /// change add-ons once the family lock is on; anyone may while it is off.
    #[test]
    fn only_the_main_profile_changes_locked_addons() {
        let state = AppState::for_tests(Store::open_in_memory().unwrap());
        let (first, kid) = {
            let st = state.store.lock().unwrap();
            let kid = st.create_profile("Kid", "#000000", None).unwrap();
            (st.profiles().unwrap()[0].clone(), kid)
        };
        assert!(
            state.is_main_profile(),
            "no choice recorded: the first profile"
        );
        *state.profile.lock().unwrap() = kid.id;
        assert!(!state.is_main_profile());
        assert_eq!(state.check_family_lock(), Ok(()), "unlocked: anyone");
        {
            // The account's lock, on a device signed in to it.
            let st = state.store.lock().unwrap();
            st.set_setting(FAMILY_LOCK, "1").unwrap();
            st.set_setting(tutio_core::keys::SYNC_SESSION, "{}")
                .unwrap();
        }
        assert_eq!(state.check_family_lock(), Err("addons_locked".into()));
        *state.profile.lock().unwrap() = first.id;
        assert_eq!(state.check_family_lock(), Ok(()));
        // The account names the kid as main profile (synced from another device).
        state
            .store
            .lock()
            .unwrap()
            .set_setting(MAIN_PROFILE, &kid.uid)
            .unwrap();
        assert!(!state.is_main_profile());
        *state.profile.lock().unwrap() = kid.id;
        assert_eq!(state.check_family_lock(), Ok(()));
        // A main profile this device doesn't have: the first one stands in.
        state
            .store
            .lock()
            .unwrap()
            .set_setting(MAIN_PROFILE, "gone")
            .unwrap();
        assert!(!state.is_main_profile());
        *state.profile.lock().unwrap() = first.id;
        assert!(state.is_main_profile());
    }

    use super::SyncStatus;

    /// Settings shows the last outcome: a failure keeps the last good date, a refused
    /// sign-in asks for a new one, and a success clears both.
    #[test]
    fn the_sync_status_remembers_the_last_outcome() {
        let mut st = SyncStatus::default();
        st.succeeded(10);
        st.failed(&tutio_core::Error::Invalid("sync_failed".into()));
        assert_eq!(st.last_sync, Some(10));
        assert_eq!(st.error.as_deref(), Some("sync_failed"));
        assert!(!st.needs_sign_in);
        st.failed(&tutio_core::Error::Invalid(
            "refresh_token_not_found".into(),
        ));
        assert!(st.needs_sign_in);
        st.succeeded(20);
        assert_eq!(
            (st.last_sync, st.error.as_deref(), st.needs_sign_in),
            (Some(20), None, false)
        );
        assert_eq!(
            serde_json::to_value(&st).unwrap(),
            serde_json::json!({"lastSync": 20, "error": null, "needsSignIn": false})
        );
    }

    fn url_of(url: &str) -> Result<Option<String>, &'static str> {
        custom_server(url, "key").map(|s| s.map(|(u, _)| u))
    }

    #[test]
    fn a_custom_server_needs_both_fields() {
        assert_eq!(custom_server("", ""), Ok(None));
        assert_eq!(custom_server("  ", " "), Ok(None));
        assert_eq!(
            custom_server("https://x.example", ""),
            Err("sync_server_incomplete")
        );
        assert_eq!(custom_server("", "key"), Err("sync_server_incomplete"));
        assert_eq!(
            custom_server(" https://x.example/ ", " key "),
            Ok(Some(("https://x.example".into(), "key".into())))
        );
    }

    #[test]
    fn https_anywhere_plain_http_only_at_home() {
        for ok in [
            "https://sync.example.com",
            "https://203.0.113.5:8443/base",
            "http://127.0.0.1:54321",
            "http://127.8.9.10",
            "http://10.0.0.2",
            "http://172.16.0.1",
            "http://172.31.255.254",
            "http://192.168.1.20:8000",
            "http://169.254.10.1",
            "http://localhost:54321",
            "http://LOCALHOST",
            "http://[::1]:54321",
            "http://[fd00::1]",
            "http://[fc00::1]",
        ] {
            assert!(url_of(ok).is_ok(), "{ok}");
        }
        for bad in [
            "http://172.32.0.1",
            "http://8.8.8.8",
            "http://sync.example.com",
            "http://localhost.example.com",
            "http://[2001:db8::1]",
            "ftp://192.168.1.2",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "sync.example.com",
            "https://",
        ] {
            assert_eq!(url_of(bad), Err("sync_server_insecure"), "{bad}");
        }
    }

    /// A self-hosted server saved in Settings is the one used, trimmed and normalized; one that
    /// is incomplete or unsafe leaves sync unavailable instead of falling back to the official
    /// server (which would take a password typed for another one).
    #[test]
    fn a_saved_custom_server_is_used_or_nothing_is() {
        use tutio_core::keys::{SYNC_KEY, SYNC_URL};
        let store = Store::open_in_memory().unwrap();
        store.set_setting(SYNC_URL, " https://x.example/ ").unwrap();
        store.set_setting(SYNC_KEY, " key ").unwrap();
        assert_eq!(
            super::cloud_config(&store),
            Some(tutio_core::sync::Cloud {
                url: "https://x.example".into(),
                anon_key: "key".into(),
            })
        );
        store.set_setting(SYNC_KEY, "").unwrap();
        assert_eq!(super::cloud_config(&store), None, "no key");
        store.set_setting(SYNC_KEY, "key").unwrap();
        store
            .set_setting(SYNC_URL, "http://sync.example.com")
            .unwrap();
        assert_eq!(super::cloud_config(&store), None, "plain http, not local");
    }

    /// The default add-ons are offered until each is settled: one already here, or removed by
    /// the person, is never offered again (and is marked so); asking marks nothing else, so an
    /// offline first launch tries again.
    #[test]
    fn default_addons_are_offered_until_settled() {
        use tutio_core::keys::{DEFAULTS_CINEMETA, DEFAULTS_OPENSUBTITLES};
        use tutio_core::{Addon, CINEMETA_URL, OPENSUBTITLES_URL};
        let addon = |url: &str| Addon {
            transport_url: url.into(),
            manifest: serde_json::from_value(serde_json::json!({"id": url, "name": url})).unwrap(),
            enabled: true,
        };
        let state = AppState::for_tests(Store::open_in_memory().unwrap());
        let both = [CINEMETA_URL, OPENSUBTITLES_URL];
        assert_eq!(state.pending_default_addons(), both);
        assert_eq!(state.pending_default_addons(), both, "nothing was marked");
        {
            let st = state.store.lock().unwrap();
            st.upsert_addon(&addon(OPENSUBTITLES_URL)).unwrap();
            st.remove_addon(OPENSUBTITLES_URL).unwrap();
        }
        assert_eq!(state.pending_default_addons(), [CINEMETA_URL]);
        assert_eq!(state.setting(DEFAULTS_OPENSUBTITLES).as_deref(), Some("1"));
        state.addons.try_write().unwrap().push(addon(CINEMETA_URL));
        assert!(state.pending_default_addons().is_empty());
        assert_eq!(state.setting(DEFAULTS_CINEMETA).as_deref(), Some("1"));
        // Settled for good: removing them all doesn't bring them back.
        state.addons.try_write().unwrap().clear();
        assert!(state.pending_default_addons().is_empty());
    }

    /// A setting as the commands read it: unset until saved.
    #[test]
    fn a_setting_reads_as_saved() {
        use tutio_core::keys::LANGUAGE;
        let state = AppState::for_tests(Store::open_in_memory().unwrap());
        assert_eq!(state.setting(LANGUAGE), None);
        state
            .store
            .lock()
            .unwrap()
            .set_setting(LANGUAGE, "pt-BR")
            .unwrap();
        assert_eq!(state.setting(LANGUAGE).as_deref(), Some("pt-BR"));
    }

    #[test]
    fn the_address_is_stored_without_a_trailing_slash() {
        assert_eq!(
            url_of("https://Sync.Example.com/"),
            Ok(Some("https://sync.example.com".into()))
        );
        assert_eq!(
            url_of("https://x.example/base/"),
            Ok(Some("https://x.example/base".into()))
        );
    }
}
