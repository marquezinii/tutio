use std::path::PathBuf;
use std::sync::Mutex;

use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::{OnceCell, RwLock};
use tutio_core::store::DEFAULT_PROFILE;
use tutio_core::{Addon, AddonClient, CINEMETA_URL, Store};
use tutio_player::{Player, PlayerOptions, default_library_candidates};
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
    /// Update found by the last check, waiting for the person to accept it.
    pub pending_update: Mutex<Option<tauri_plugin_updater::Update>>,
    /// Torrent currently feeding the player, closed when playback stops.
    pub active_torrent: Mutex<Option<String>>,
    cache_dir: PathBuf,
    lib_dirs: Vec<PathBuf>,
}

pub type Shared<'a> = tauri::State<'a, AppState>;

impl AppState {
    pub fn init(app: &AppHandle) -> anyhow::Result<Self> {
        let data_dir = app.path().app_data_dir()?;
        std::fs::create_dir_all(&data_dir)?;
        let store = Store::open(data_dir.join("tutio.db"))?;
        let addons = store.addons()?;
        let profiles = store.profiles()?;
        let profile = store
            .setting("active_profile")?
            .and_then(|v| v.parse::<i64>().ok())
            .filter(|id| profiles.iter().any(|p| p.id == *id))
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

        let first_run = addons.is_empty();
        let state = Self {
            store: Mutex::new(store),
            client: AddonClient::default(),
            addons: RwLock::new(addons),
            profile: Mutex::new(profile),
            engine: OnceCell::new(),
            player: Mutex::new(None),
            pending_update: Mutex::new(None),
            active_torrent: Mutex::new(None),
            cache_dir: app.path().app_cache_dir()?.join("torrents"),
            lib_dirs,
        };

        if first_run {
            let handle = app.clone();
            tauri::async_runtime::spawn(async move {
                let state = handle.state::<AppState>();
                match state.install_addon(CINEMETA_URL).await {
                    Ok(_) => {
                        let _ = handle.emit("addons-changed", ());
                    }
                    Err(e) => tracing::warn!(error = %e, "could not install default addon"),
                }
            });
        }
        Ok(state)
    }

    pub fn profile(&self) -> i64 {
        *self.profile.lock().unwrap()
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
        *slot = Some(player.clone());
        Ok(player)
    }
}
