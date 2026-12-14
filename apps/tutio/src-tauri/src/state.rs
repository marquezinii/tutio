use std::path::PathBuf;
use std::sync::Mutex;

use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::{OnceCell, RwLock};
use tutio_core::store::DEFAULT_PROFILE;
use tutio_core::{Addon, AddonClient, CINEMETA_URL, OPENSUBTITLES_URL, Store};
#[cfg(desktop)]
use tutio_player::{PlayerOptions, default_library_candidates};

use crate::player::Player;
use tutio_stream::StreamEngine;

pub struct AppState {
    pub store: Mutex<Store>,
    pub client: AddonClient,
    /// Every installed addon in user order, including disabled ones.
    pub addons: RwLock<Vec<Addon>>,
    /// Whose library, progress and seen marks are in use.
    pub profile: Mutex<i64>,
    pub engine: OnceCell<StreamEngine>,
    pub player: Mutex<Option<Player>>,
    /// Cloud sync: backend config (None = sync unavailable) and the signed-in session.
    pub cloud: Mutex<Option<tutio_core::sync::Cloud>>,
    pub sync_session: Mutex<Option<tutio_core::sync::Session>>,
    pub sync_status: Mutex<SyncStatus>,
    /// Serialises sync cycles so two never run at once.
    pub sync_lock: tokio::sync::Mutex<()>,
    /// Update found by the last check, waiting for the person to accept it.
    pub pending_update: Mutex<Option<tauri_plugin_updater::Update>>,
    /// Torrent currently feeding the player, closed when playback stops.
    pub active_torrent: Mutex<Option<String>>,
    /// Bumped by every play/stop, so a slow attempt that finishes after the player moved on
    /// (automatic mode skipping a source) is discarded instead of hijacking playback.
    pub play_gen: std::sync::atomic::AtomicU64,
    cache_dir: PathBuf,
    lib_dirs: Vec<PathBuf>,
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
    pub fn init(app: &AppHandle) -> anyhow::Result<Self> {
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

        let mut lib_dirs = Vec::new();
        if let Ok(dir) = app.path().resource_dir() {
            lib_dirs.push(dir.join("lib"));
            lib_dirs.push(dir);
        }
        if let Some(dir) = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(PathBuf::from))
        {
            lib_dirs.push(dir);
        }

        let cloud = cloud_config(&store);
        let session = store
            .setting("sync.session")?
            .and_then(|v| serde_json::from_str::<tutio_core::sync::Session>(&v).ok());

        let first_run = addons.is_empty();
        let state = Self {
            store: Mutex::new(store),
            client: AddonClient::default(),
            addons: RwLock::new(addons),
            profile: Mutex::new(profile),
            engine: OnceCell::new(),
            player: Mutex::new(None),
            cloud: Mutex::new(cloud),
            sync_session: Mutex::new(session),
            sync_status: Mutex::new(SyncStatus::default()),
            sync_lock: tokio::sync::Mutex::new(()),
            pending_update: Mutex::new(None),
            active_torrent: Mutex::new(None),
            play_gen: Default::default(),
            cache_dir: app.path().app_cache_dir()?.join("torrents"),
            lib_dirs,
        };

        // The same starting set as Stremio: catalog/metadata and subtitles. Copies installed
        // before subtitles were supported get OpenSubtitles once; removing it later sticks.
        const SUBS_OFFERED: &str = "defaults.opensubtitles";
        let offered = state
            .store
            .lock()
            .unwrap()
            .setting(SUBS_OFFERED)
            .ok()
            .flatten()
            .is_some();
        let defaults: Vec<&'static str> = match (first_run, offered) {
            (true, _) => vec![CINEMETA_URL, OPENSUBTITLES_URL],
            (false, false) => vec![OPENSUBTITLES_URL],
            (false, true) => vec![],
        };
        if !defaults.is_empty() {
            let handle = app.clone();
            tauri::async_runtime::spawn(async move {
                let state = handle.state::<AppState>();
                for url in defaults {
                    match state.install_addon(url).await {
                        Ok(_) => {
                            // Marked only once it worked, so an offline first launch tries again.
                            if url == OPENSUBTITLES_URL {
                                let _ = state.store.lock().unwrap().set_setting(SUBS_OFFERED, "1");
                            }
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

    /// The account owner is the oldest profile; it manages addons for the family.
    pub fn is_owner_profile(&self) -> bool {
        let active = *self.profile.lock().unwrap();
        let st = self.store.lock().unwrap();
        st.profiles()
            .ok()
            .and_then(|ps| ps.iter().map(|p| p.id).min())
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
        self.store.lock().unwrap().upsert_addon(&addon)?;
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

    pub async fn engine(&self) -> anyhow::Result<&StreamEngine> {
        self.engine
            .get_or_try_init(|| StreamEngine::start(&self.cache_dir))
            .await
    }

    /// The player is created lazily on first playback, inside the main window.
    pub fn player(&self, app: &AppHandle) -> anyhow::Result<Player> {
        let mut slot = self.player.lock().unwrap();
        if let Some(p) = slot.as_ref() {
            return Ok(p.clone());
        }
        #[cfg(mobile)]
        let player = Player::new(app)?;
        #[cfg(desktop)]
        let player = self.desktop_player(app)?;
        *slot = Some(player.clone());
        Ok(player)
    }

    #[cfg(desktop)]
    fn desktop_player(&self, app: &AppHandle) -> anyhow::Result<Player> {
        let window = app
            .get_webview_window("main")
            .ok_or_else(|| anyhow::anyhow!("main window not found"))?;
        #[cfg(windows)]
        let wid = Some(window.hwnd()?.0 as i64);
        #[cfg(not(windows))]
        let wid = {
            let _ = &window;
            None // Linux embedding (X11 wid / Wayland render API) lands in milestone M7.
        };
        let emitter = app.clone();
        let player = Player::new(
            &default_library_candidates(&self.lib_dirs),
            PlayerOptions {
                wid,
                config_dir: app.path().app_config_dir().ok().map(|d| d.join("mpv")),
            },
            move |event| {
                let _ = emitter.emit("player", &event);
            },
        )?;
        Ok(player)
    }
}
