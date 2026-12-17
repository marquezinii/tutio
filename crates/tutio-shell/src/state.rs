use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::RwLock;
use tutio_core::store::DEFAULT_PROFILE;
use tutio_core::{Addon, AddonClient, CINEMETA_URL, OPENSUBTITLES_URL, Store};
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
    cache_dir: PathBuf,
}

pub type Shared<'a> = tauri::State<'a, AppState>;

/// Synced account setting: only the owner profile may change addons.
pub const ADDONS_LOCKED: &str = "account.addons_locked";

/// Last sync outcome, shown in Settings.
#[derive(Debug, Clone, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncStatus {
    pub last_sync: Option<i64>,
    pub error: Option<String>,
}

/// The official backend is baked in at build time (`TUTIO_SUPABASE_URL` / `_KEY`);
/// a self-hosted one can be set in Settings and wins over it.
pub fn cloud_config(store: &Store) -> Option<tutio_core::sync::Cloud> {
    let custom = store
        .setting("sync.url")
        .ok()
        .flatten()
        .filter(|u| !u.trim().is_empty());
    let custom_key = store
        .setting("sync.key")
        .ok()
        .flatten()
        .filter(|k| !k.trim().is_empty());
    let (url, key) = match (custom, custom_key) {
        (Some(u), Some(k)) => (u, k),
        // CI always defines these; they are empty until the official backend exists.
        _ => (
            option_env!("TUTIO_SUPABASE_URL")
                .filter(|v| !v.trim().is_empty())?
                .to_owned(),
            option_env!("TUTIO_SUPABASE_KEY")
                .filter(|v| !v.trim().is_empty())?
                .to_owned(),
        ),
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
        let addons = store.addons()?;
        let profiles = store.profiles()?;
        let profile = store
            .setting("active_profile")?
            .and_then(|v| v.parse::<i64>().ok())
            .filter(|id| profiles.iter().any(|p| p.id == *id))
            .or_else(|| profiles.first().map(|p| p.id))
            .unwrap_or(DEFAULT_PROFILE);

        let cloud = cloud_config(&store);
        let session = store
            .setting("sync.session")?
            .and_then(|v| serde_json::from_str::<tutio_core::sync::Session>(&v).ok());

        let state = Self {
            store: Mutex::new(store),
            client: AddonClient::default(),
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
            cache_dir: app.path().app_cache_dir()?.join("torrents"),
            new_player,
        };

        // The same starting set as Stremio: catalog/metadata and subtitles. Each is offered
        // until it installs once (an offline first launch tries again next time), and never
        // again after that: removing one sticks, and removing them all doesn't bring them back.
        let defaults: Vec<&'static str> = {
            let st = state.store.lock().unwrap();
            let installed = |url: &str| {
                state
                    .addons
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
        };
        if !defaults.is_empty() {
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
        Ok(state)
    }

    pub fn profile(&self) -> i64 {
        *self.profile.lock().unwrap()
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
        let _ = st.set_setting("active_profile", &first.id.to_string());
        true
    }

    /// The main profile manages add-ons for the family (the same one on every device).
    pub fn is_owner_profile(&self) -> bool {
        let active = *self.profile.lock().unwrap();
        let st = self.store.lock().unwrap();
        st.owner_profile_id()
            .ok()
            .flatten()
            .is_none_or(|owner| owner == active)
    }

    /// Addons are shared by every profile. When the owner locks them, other profiles use them
    /// as they are (grandparents can't break the setup by accident).
    pub fn check_addons_editable(&self) -> Result<(), String> {
        let locked = self
            .store
            .lock()
            .unwrap()
            .setting(ADDONS_LOCKED)
            .ok()
            .flatten()
            .is_some_and(|v| v == "1");
        if locked && !self.is_owner_profile() {
            Err("addons_locked".into())
        } else {
            Ok(())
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
        if let Some(engine) = engine {
            engine.shutdown().await;
        }
    }

    /// The player is created lazily on first playback.
    pub fn player(&self, app: &AppHandle) -> anyhow::Result<SharedPlayer> {
        let mut slot = self.player.lock().unwrap();
        if let Some(p) = slot.as_ref() {
            return Ok(p.clone());
        }
        let player = (self.new_player)(app)?;
        *slot = Some(player.clone());
        Ok(player)
    }
}

/// Device setting saying a stock add-on was offered here. OpenSubtitles keeps the key copies
/// from before this marker already have.
fn default_marker(url: &str) -> String {
    if url == OPENSUBTITLES_URL {
        "defaults.opensubtitles".into()
    } else {
        "defaults.cinemeta".into()
    }
}
