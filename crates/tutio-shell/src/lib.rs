//! The Tauri layer every Tutio app shares: the commands the UI calls, app state, background
//! sync and clean exit. An app (`apps/desktop`, `apps/android`) only brings what differs on
//! its platform, in a [`Platform`]: the video player, its own commands and its plugins.

pub mod commands;
pub mod player;
pub mod state;

use std::sync::OnceLock;
use std::time::Instant;

use tauri::ipc::Invoke;
use tauri::{AppHandle, Manager, Wry};

pub use player::{BoxFuture, NewPlayer, Player, SharedPlayer};

/// Process start, for the startup-time measurement reported by `app_ready`.
pub(crate) static STARTED: OnceLock<Instant> = OnceLock::new();

/// What one platform plugs into the shared app.
pub struct Platform {
    /// Builds the video player the first time something plays.
    pub new_player: NewPlayer,
    /// Names of the commands only this app has (its updater, system bars...).
    pub commands: &'static [&'static str],
    /// Their handler, from `tauri::generate_handler!`.
    pub handler: Box<dyn Fn(Invoke<Wry>) -> bool + Send + Sync>,
    /// Runs first thing at startup, before the app state exists.
    pub on_start: fn(&AppHandle),
}

/// Logging to stderr/logcat, tuned with `TUTIO_LOG` (e.g. `TUTIO_LOG=debug`).
pub fn init_logging() {
    STARTED.get_or_init(Instant::now);
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_env("TUTIO_LOG")
                .unwrap_or_else(|_| "info,librqbit=warn,tutio=debug".into()),
        )
        .try_init();
}

/// Builds and runs the app. `builder` already carries the app's own plugins.
pub fn run(builder: tauri::Builder<Wry>, context: tauri::Context<Wry>, platform: Platform) {
    STARTED.get_or_init(Instant::now);
    let Platform {
        new_player,
        commands: own_commands,
        handler: own_handler,
        on_start,
    } = platform;
    let new_player = std::sync::Mutex::new(Some(new_player));

    let shared: Box<dyn Fn(Invoke<Wry>) -> bool + Send + Sync> =
        Box::new(tauri::generate_handler![
            commands::addons_list,
            commands::addon_install,
            commands::addon_remove,
            commands::addon_set_enabled,
            commands::addons_reorder,
            commands::board,
            commands::discover_catalogs,
            commands::cache_clear,
            commands::catalog,
            commands::meta,
            commands::streams,
            commands::auto_sources,
            commands::source_report,
            commands::source_stats_clear,
            commands::addons_editable,
            commands::search,
            commands::profiles_list,
            commands::profile_create,
            commands::profile_update,
            commands::profile_delete,
            commands::profile_switch,
            commands::continue_watching,
            commands::progress_remove,
            commands::watched_for,
            commands::watched_set,
            commands::setting_get,
            commands::setting_set,
            commands::import_sources,
            commands::import_nuvio,
            commands::import_stremio,
            commands::backup_export,
            commands::backup_import,
            commands::app_ready,
            commands::sync_status,
            commands::sync_sign_up,
            commands::sync_sign_in,
            commands::sync_request_reset,
            commands::sync_reset_password,
            commands::sync_sign_out,
            commands::sync_now,
            commands::sync_delete_account,
            commands::sync_configure,
            commands::progress_get,
            commands::progress_save,
            commands::library_list,
            commands::library_add,
            commands::library_remove,
            commands::play,
            commands::player_command,
            commands::player_set,
            commands::player_stop,
            commands::torrent_stats,
        ]);

    builder
        .setup(move |app| {
            on_start(app.handle());
            let new_player = new_player.lock().unwrap().take().expect("setup runs once");
            let state = state::AppState::init(app.handle(), new_player)?;
            app.manage(state);
            // Background sync: shortly after launch, then every two minutes while signed in.
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                loop {
                    let signed_in = handle
                        .state::<state::AppState>()
                        .sync_session
                        .lock()
                        .unwrap()
                        .is_some();
                    if signed_in {
                        let _ = commands::run_sync(&handle).await;
                    }
                    tokio::time::sleep(std::time::Duration::from_secs(120)).await;
                }
            });
            Ok(())
        })
        .invoke_handler(move |invoke| {
            if own_commands.contains(&invoke.message.command()) {
                own_handler(invoke)
            } else {
                shared(invoke)
            }
        })
        .build(context)
        .expect("error while building Tutio")
        .run(|app, event| {
            // Phones rarely get a clean exit: the system freezes or kills a backgrounded app.
            // So upload when Tutio leaves the screen, a moment after the player page has
            // saved where the person stopped (it does so on the pause that leaving causes).
            #[cfg(any(target_os = "android", target_os = "ios"))]
            if let tauri::RunEvent::WindowEvent {
                event: tauri::WindowEvent::Suspended,
                ..
            } = event
            {
                let signed_in = app
                    .state::<state::AppState>()
                    .sync_session
                    .lock()
                    .unwrap()
                    .is_some();
                if signed_in {
                    let app = app.clone();
                    tauri::async_runtime::spawn(async move {
                        tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
                        let _ = commands::run_sync(&app).await;
                    });
                }
                return;
            }
            if let tauri::RunEvent::Exit = event {
                // Last chance to upload where the person stopped watching (bounded wait).
                // Skipped when the token needs refreshing: cutting a refresh short at the
                // deadline could leave a consumed token saved and sign the person out.
                let signed_in = app
                    .state::<state::AppState>()
                    .sync_session
                    .lock()
                    .unwrap()
                    .as_ref()
                    .is_some_and(|s| !s.needs_refresh());
                if signed_in {
                    let _ = tauri::async_runtime::block_on(tokio::time::timeout(
                        std::time::Duration::from_secs(4),
                        commands::run_sync(app),
                    ));
                }
                // Tutio streams, it does not archive: drop torrents and their cache on exit.
                let state = app.state::<state::AppState>();
                if let Some(engine) = state.engine.get() {
                    tauri::async_runtime::block_on(engine.shutdown());
                }
            }
        });
}
