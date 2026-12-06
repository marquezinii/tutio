//! Tutio desktop shell: wires the core crates to the Svelte UI through Tauri commands.

mod commands;
mod state;

use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_env("TUTIO_LOG")
                .unwrap_or_else(|_| "info,librqbit=warn,tutio=debug".into()),
        )
        .init();

    tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            let state = state::AppState::init(app.handle())?;
            app.manage(state);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::addons_list,
            commands::addon_install,
            commands::addon_remove,
            commands::addon_set_enabled,
            commands::addons_reorder,
            commands::board,
            commands::catalog,
            commands::meta,
            commands::streams,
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
            commands::update_check,
            commands::update_install,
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
        ])
        .build(tauri::generate_context!())
        .expect("error while building Tutio")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                // Tutio streams, it does not archive: drop torrents and their cache on exit.
                let state = app.state::<state::AppState>();
                if let Some(engine) = state.engine.get() {
                    tauri::async_runtime::block_on(engine.shutdown());
                }
            }
        });
}
