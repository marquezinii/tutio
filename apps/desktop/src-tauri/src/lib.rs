//! Tutio for Windows (and later macOS/Linux): libmpv for video, silent signed self-updates.
//! Everything else the app does lives in `crates/tutio-shell` and `packages/ui`.

mod discord;
mod download;
mod minimized;
mod player;
mod updater;

use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tutio_shell::init_logging();
    let builder = tauri::Builder::default()
        // First, so a second copy quits before anything else starts.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(window) = app.webview_windows().values().next() {
                let _ = window.unminimize();
                let _ = window.show();
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .on_window_event(minimized::on_window_event);
    tutio_shell::run(
        builder,
        tauri::generate_context!(),
        tutio_shell::Platform {
            new_player: Box::new(player::create),
            updater: Some(Box::new(updater::DesktopUpdater::default())),
            commands: &["discord_available", "discord_presence"],
            handler: Box::new(tauri::generate_handler![
                discord::discord_available,
                discord::discord_presence
            ]),
            on_start: |_| {},
            in_foreground: tutio_shell::always_in_foreground,
        },
    );
}
