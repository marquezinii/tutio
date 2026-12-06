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
        .setup(|app| {
            let state = state::AppState::init(app.handle())?;
            app.manage(state);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::addons_list,
            commands::addon_install,
            commands::addon_remove,
            commands::board,
            commands::catalog,
            commands::meta,
            commands::streams,
            commands::search,
            commands::continue_watching,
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
        .run(tauri::generate_context!())
        .expect("error while running Tutio");
}
