use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::RwLock;
use tutio_core::{Addon, AddonClient, Store, keys};
use tutio_stream::StreamEngine;

use crate::player::{BoxFuture, NewPlayer, SharedPlayer};

/// Which network this device is on ([`crate::Platform::network`]).
pub type NetworkOf = fn(&AppHandle) -> BoxFuture<'static, Option<String>>;

/// This device's screens ([`crate::Platform::screens`]).
pub type ScreensOf = fn(&AppHandle, bool) -> Vec<tutio_core::hdr::Screen>;

/// A network that takes longer to name itself goes unnamed: a play waits for the answer.
const NETWORK_WAIT: std::time::Duration = std::time::Duration::from_millis(500);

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
    /// The torrent opened for the next episode while this one plays (Predictive Preloading). The
    /// next play takes its place, and a stop closes it.
    pub next_torrent: Mutex<Option<String>>,
    /// Bumped by every source opened ahead or called off: the last one asked for is the one that
    /// stays, however long an earlier one takes to open.
    pub preload_turn: std::sync::atomic::AtomicU64,
    /// Bumped whenever the player screen is left or is back: a torrent's rest still waiting for
    /// its time is called off. Held while the torrent is stopped or started, so one never
    /// overtakes the other.
    pub torrent_turn: tokio::sync::Mutex<u64>,
    /// Bumped by every play/stop, so a slow attempt that finishes after the player moved on
    /// (automatic mode skipping a source) is discarded instead of hijacking playback.
    pub play_gen: std::sync::atomic::AtomicU64,
    /// Counts the choices made in the player's subtitle menu: subtitles still downloading when
    /// one is made never switch themselves on over it (R-PLAY-10).
    pub sub_picks: std::sync::atomic::AtomicU64,
    /// Held while `play` checks it is still current and loads, and while `player_stop` moves
    /// the generation on and stops: a stop can't fall between a play's check and its load.
    pub play_lock: Mutex<()>,
    /// TMDB (titles and art in the app's language, trailers, people, the kids filter), with
    /// its gate and rest (`tutio_core::tmdb_service`). Unavailable when the build has no token.
    pub tmdb: tutio_core::tmdb_service::TmdbService,
    /// A player build holds `player` (see [`AppState::player_now`]).
    player_building: AtomicBool,
    /// The default add-ons are being installed ([`Self::offer_default_addons`]).
    offering_defaults: AtomicBool,
    /// The player that got the starting volume (see [`AppState::first_title_on`]).
    started_at_volume: Mutex<Option<std::sync::Weak<dyn crate::player::Player>>>,
    cache_dir: PathBuf,
    /// Automatic mode's links gathered lately (the next episode's, prefetched).
    pub sources: Arc<tutio_core::sources::SourceCache>,
    network: NetworkOf,
    pub(crate) screens: ScreensOf,
    /// Held while a PIN is checked, so two tries at once can't both count from the same
    /// record (the record itself is in the store: `tutio_core::store::PinTries`).
    pub pin_turn: Mutex<()>,
    /// Trakt and SIMKL (each `None` inside when the build has no client id for it).
    pub trackers: Arc<tutio_core::trackers::Trackers>,
    /// Read-held while the player's news is on its way to them: closing waits on it for a moment.
    pub tracker_sends: Arc<tokio::sync::RwLock<()>>,
    /// What the services were last told about the player (`tutio_core::trackers::Scrobbler`).
    pub scrobbler: Mutex<tutio_core::trackers::Scrobbler>,
}

pub type Shared<'a> = tauri::State<'a, AppState>;

/// Last sync outcome, shown in Settings (`tutio_core::sync::SyncStatus`).
pub use tutio_core::sync::SyncStatus;
pub use tutio_core::sync::custom_server;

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

/// The official sync server this build carries (CI always defines both; empty without one).
fn built_server() -> Option<(&'static str, &'static str)> {
    Some((
        option_env!("TUTIO_SUPABASE_URL")?,
        option_env!("TUTIO_SUPABASE_KEY")?,
    ))
}

/// The official backend is baked in at build time (`TUTIO_SUPABASE_URL` / `_KEY`); a
/// self-hosted one set in Settings wins over it (`tutio_core::sync::cloud_config`).
pub fn cloud_config(store: &Store) -> Option<tutio_core::sync::Cloud> {
    tutio_core::sync::cloud_config(store, built_server())
}

/// The state, once setup handed it to Tauri: `manage` comes after `init` returns, and a task
/// `init` started would panic on `state()` before that (with panic=abort, closing the app).
async fn managed(app: &AppHandle) -> tauri::State<'_, AppState> {
    loop {
        if let Some(state) = app.try_state::<AppState>() {
            return state;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
}

/// A little after opening, reads the installed add-ons' manifests again (R-ADD-10): what one
/// gained since then (a year, a catalog) shows at once.
fn refresh_manifests(app: &AppHandle) {
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(tutio_core::manifests::AFTER_START).await;
        let state = managed(&handle).await;
        match tutio_core::manifests::refresh(&state.client, &state.store).await {
            Ok(true) if state.reload_addons().await.is_ok() => {
                let _ = handle.emit("addons-changed", ());
            }
            Ok(_) => {}
            Err(e) => tracing::warn!(error = %e, "could not read the add-ons' manifests again"),
        }
    });
}

/// The database, in the app's data folder.
pub(crate) const DATABASE: &str = "tutio.db";

impl AppState {
    pub fn init(
        app: &AppHandle,
        new_player: NewPlayer,
        network: NetworkOf,
        screens: ScreensOf,
    ) -> anyhow::Result<Self> {
        let data_dir = app.path().app_data_dir()?;
        std::fs::create_dir_all(&data_dir)?;
        let store = Store::open(data_dir.join(DATABASE))?;
        // Responses older than a month are never shown again; keep the file small.
        let _ = store.cache_prune(30 * 24 * 3600);
        // Links nobody played for a month say nothing any more.
        let _ = store.prune_source_records(30 * 24 * 3600);
        let addons = store.addons()?;
        let profile = store.starting_profile()?;

        let cloud = cloud_config(&store);
        let session = tutio_core::sync::saved_session(&store);

        let client = AddonClient::default();
        let trackers = Arc::new(tracker_services(&client));
        let tmdb = tutio_core::tmdb_service::TmdbService::new(
            tmdb_token().and_then(|t| tutio_core::tmdb::Tmdb::new(client.http().clone(), &t)),
        );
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
            next_torrent: Mutex::new(None),
            preload_turn: Default::default(),
            torrent_turn: Default::default(),
            play_gen: Default::default(),
            sub_picks: Default::default(),
            play_lock: Mutex::new(()),
            tmdb,
            player_building: Default::default(),
            offering_defaults: Default::default(),
            started_at_volume: Default::default(),
            cache_dir: app.path().app_cache_dir()?.join("torrents"),
            sources: Default::default(),
            network,
            screens,
            pin_turn: Default::default(),
            trackers,
            tracker_sends: Arc::default(),
            scrobbler: Default::default(),
            new_player,
        };
        state.offer_default_addons(app);
        if state.addons.try_read().is_ok_and(|a| !a.is_empty()) {
            refresh_manifests(app);
        }
        Ok(state)
    }

    /// Who watches, on what and over which network: what automatic mode learns is kept by them.
    pub async fn here(&self, app: &AppHandle) -> tutio_core::sources::Here {
        let asked = tokio::time::timeout(NETWORK_WAIT, (self.network)(app)).await;
        let network = asked.ok().flatten();
        tutio_core::sources::Here {
            profile: self.profile(),
            network: network.map(|raw| tutio_core::sources::network_name(&raw)),
            mobile: cfg!(target_os = "android"),
        }
    }

    /// The default add-ons this device hasn't settled yet (`Store::pending_default_addons`).
    fn pending_default_addons(&self) -> Vec<&'static str> {
        let installed: Vec<String> = self
            .addons
            .try_read()
            .map(|a| a.iter().map(|a| a.transport_url.clone()).collect())
            .unwrap_or_default();
        let installed: Vec<&str> = installed.iter().map(String::as_str).collect();
        self.store
            .lock()
            .unwrap()
            .pending_default_addons(&installed)
    }

    /// Installs the default add-ons still pending (R-ADD-1), in the background and one try at a
    /// time. Called by `init`, after signing out, and every minute on screen until they are in:
    /// a first opening without internet has them once it is back.
    pub(crate) fn offer_default_addons(&self, app: &AppHandle) {
        let defaults = self.pending_default_addons();
        if defaults.is_empty() || self.offering_defaults.swap(true, Ordering::SeqCst) {
            return;
        }
        let handle = app.clone();
        tauri::async_runtime::spawn(async move {
            let state = managed(&handle).await;
            for url in defaults {
                match state.install_addon(url).await {
                    Ok(_) => {
                        // Settled only once it worked: until then it is tried again.
                        let _ = state.store.lock().unwrap().settle_default_addon(url);
                        let _ = handle.emit("addons-changed", ());
                    }
                    Err(e) => {
                        tracing::warn!(error = %e, url, "could not install default addon")
                    }
                }
            }
            state.offering_defaults.store(false, Ordering::SeqCst);
        });
    }

    /// The profile in use. Whoever holds this lock and the store's takes the store's first.
    pub fn profile(&self) -> i64 {
        *self.profile.lock().unwrap()
    }

    /// A setting as saved, for the commands that read one and carry on without it: one that
    /// can't be read counts as unset.
    pub fn setting(&self, key: &str) -> Option<String> {
        self.store.lock().unwrap().setting(key).ok().flatten()
    }

    /// Keeps what Decoder AutoTune learned of this computer, as the player tells it; it gets it back
    /// before every film (`apply_player_prefs`).
    pub fn keep_decoding(&self, learned: &str) {
        if let Err(e) = self.store.lock().unwrap().keep_decoding(learned) {
            tracing::warn!(error = %e, "could not keep what was learned of decoding here");
        }
    }

    /// The player was stopped for Tutio to close, or to be updated (`Store::closed_well`).
    pub fn closed_well(&self) {
        if let Err(e) = self.store.lock().unwrap().closed_well() {
            tracing::warn!(error = %e, "could not note that the player closed well");
        }
    }

    /// The language of whoever is using Tutio (`Store::language`); empty until one is settled.
    pub fn language(&self) -> String {
        let active = self.profile();
        let store = self.store.lock().unwrap();
        store.language(active).ok().flatten().unwrap_or_default()
    }

    /// After a sync the active profile may be gone: the first one takes its place
    /// (`Store::replace_missing_profile`). Returns true when it switched.
    pub fn ensure_active_profile(&self) -> bool {
        // The store before the profile, as in the commands that hold both.
        let store = self.store.lock().unwrap();
        let mut active = self.profile.lock().unwrap();
        match store.replace_missing_profile(*active) {
            Ok(Some(first)) => {
                *active = first;
                true
            }
            _ => false,
        }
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
        let active = self.profile();
        let st = self.store.lock().unwrap();
        st.check_manage_device(active).map_err(|e| e.to_string())
    }

    /// Add-ons are shared by every profile. With the family lock on, the other profiles use
    /// them as they are (grandparents can't break the setup by accident): `Store::may_change_addons`.
    pub fn check_family_lock(&self) -> Result<(), String> {
        let active = self.profile();
        let st = self.store.lock().unwrap();
        st.check_family_lock(active).map_err(|e| e.to_string())
    }

    /// Whether the profile in use is a kids profile, and why nothing shows when it is.
    pub fn kids_status(&self) -> tutio_core::tmdb_service::KidsStatus {
        self.tmdb.kids_status(&self.store, self.profile())
    }

    /// Refuses a title a kids profile may not see (`kids_blocked`).
    pub async fn check_kids_title(&self, kind: &str, id: &str) -> Result<(), String> {
        self.tmdb
            .check_kids_title(&self.store, self.profile(), kind, id)
            .await
            .map_err(str::to_owned)
    }

    /// Keeps the entries of `list` a kids profile may see (all of them for anyone else).
    pub async fn kids_keep<T>(
        &self,
        list: Vec<T>,
        title: impl Fn(&T) -> tutio_core::tmdb_service::TitleRef,
    ) -> Vec<T> {
        self.tmdb
            .kids_keep(&self.store, self.profile(), list, title)
            .await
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

    /// Re-read the addon list from the database after bulk changes. Read with the list already
    /// held: one installed while this waited for it would be missing until the next start.
    pub async fn reload_addons(&self) -> anyhow::Result<()> {
        let mut addons = self.addons.write().await;
        *addons = self.store.lock().unwrap().addons()?;
        Ok(())
    }

    /// The add-on installed, and whether its address is new here (`Store::install_addon`).
    pub async fn install_addon(&self, url: &str) -> anyhow::Result<(Addon, bool)> {
        let addon = self.client.install_typed(url).await?;
        let new = self.store.lock().unwrap().install_addon(&addon)?;
        let mut addons = self.addons.write().await;
        match addons
            .iter_mut()
            .find(|a| a.transport_url == addon.transport_url)
        {
            Some(existing) => *existing = addon.clone(),
            None => addons.push(addon.clone()),
        }
        Ok((addon, new))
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
        self.next_torrent.lock().unwrap().take();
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

impl AppState {
    /// Whether this is the first title `player` gets: true once for each player. By the player
    /// and not by the process, which can outlive its window and build another for the next one
    /// ([`crate::closing`]).
    pub(crate) fn first_title_on(&self, player: &SharedPlayer) -> bool {
        let mut last = self.started_at_volume.lock().unwrap();
        // The Weak keeps the address taken, so a later player can't be mistaken for this one.
        let this = Arc::downgrade(player);
        let known = last.as_ref().is_some_and(|p| p.ptr_eq(&this));
        *last = Some(this);
        !known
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
    struct Reset<'a>(&'a AtomicBool);
    impl Drop for Reset<'_> {
        fn drop(&mut self) {
            self.0.store(false, Ordering::SeqCst);
        }
    }
    if let Some(p) = held.as_ref() {
        return Ok(p.clone());
    }
    building.store(true, Ordering::SeqCst);
    let _reset = Reset(building);
    let built = build()?;
    Ok(held.insert(built).clone())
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
            next_torrent: Mutex::new(None),
            preload_turn: Default::default(),
            torrent_turn: Default::default(),
            play_gen: Default::default(),
            sub_picks: Default::default(),
            play_lock: Mutex::new(()),
            tmdb: tutio_core::tmdb_service::TmdbService::new(None),
            player_building: Default::default(),
            offering_defaults: Default::default(),
            started_at_volume: Default::default(),
            cache_dir: std::env::temp_dir().join("tutio-test-torrents"),
            sources: Default::default(),
            network: |_| Box::pin(async { None }),
            screens: |_, _| Vec::new(),
            pin_turn: Default::default(),
            trackers: Arc::new(tutio_core::trackers::Trackers::new(None, None)),
            tracker_sends: Arc::default(),
            scrobbler: Default::default(),
            new_player: Box::new(|_| anyhow::bail!("no player in tests")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::AppState;
    use tutio_core::Store;
    use tutio_core::keys::{FAMILY_LOCK, MAIN_PROFILE};

    /// The store first, then the profile in use, everywhere: a sync ending while the page lists
    /// the profiles used to take them the other way round, and the app froze.
    #[test]
    fn the_profile_is_never_held_while_waiting_for_the_store() {
        let state = AppState::for_tests(Store::open_in_memory().unwrap());
        let store = state.store.lock().unwrap();
        std::thread::scope(|s| {
            let sync = s.spawn(|| state.ensure_active_profile());
            std::thread::sleep(std::time::Duration::from_millis(100));
            assert!(state.profile.try_lock().is_ok());
            drop(store);
            assert!(!sync.join().unwrap());
        });
    }

    /// Stopping the engine forgets the torrent that was playing on it: the next play of the
    /// same hash runs on a new engine, and closing the old one's would delete it there.
    #[test]
    fn stopping_the_engine_forgets_the_playing_torrent() {
        let state = AppState::for_tests(Store::open_in_memory().unwrap());
        *state.active_torrent.lock().unwrap() = Some("ab".repeat(20));
        *state.next_torrent.lock().unwrap() = Some("cd".repeat(20));
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(state.stop_engine());
        assert!(state.active_torrent.lock().unwrap().is_none());
        assert!(state.next_torrent.lock().unwrap().is_none());
    }

    /// The add-on list read again while another add-on is being installed (what the installed
    /// ones gained, R-ADD-10, and a sync do that by themselves) doesn't lose the new one.
    #[test]
    fn the_addons_read_again_include_one_installed_meanwhile() {
        let state = AppState::for_tests(Store::open_in_memory().unwrap());
        let runtime = tokio::runtime::Builder::new_current_thread().build();
        runtime.unwrap().block_on(async {
            let in_use = state.addons.read().await;
            let installing = async {
                let addon = tutio_core::Addon {
                    transport_url: "https://a.example/manifest.json".into(),
                    manifest: serde_json::from_str(r#"{"id": "a", "name": "A"}"#).unwrap(),
                    enabled: true,
                };
                state.store.lock().unwrap().upsert_addon(&addon).unwrap();
                drop(in_use);
            };
            // Read again first: it waits for the list, still in use, while the other installs.
            let (read, ()) = tokio::join!(biased; state.reload_addons(), installing);
            read.unwrap();
            assert_eq!(state.addons.read().await.len(), 1);
        });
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
        *state.profile.lock().unwrap() = kid.id;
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
        assert_eq!(state.check_family_lock(), Err("addons_locked".into()));
        *state.profile.lock().unwrap() = kid.id;
        assert_eq!(state.check_family_lock(), Ok(()));
        // A main profile this device doesn't have: the first one stands in.
        state
            .store
            .lock()
            .unwrap()
            .set_setting(MAIN_PROFILE, "gone")
            .unwrap();
        assert_eq!(state.check_family_lock(), Err("addons_locked".into()));
        *state.profile.lock().unwrap() = first.id;
        assert_eq!(state.check_family_lock(), Ok(()));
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
}
