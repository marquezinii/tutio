//! Tutio for Windows (and later macOS/Linux): libmpv for video, silent signed self-updates.
//! Everything else the app does lives in `crates/tutio-shell` and `packages/ui`.

mod discord;
mod download;
mod installs;
mod media;
mod minimized;
mod pace;
mod player;
mod updater;

use tauri::{Window, WindowEvent};

pub fn run() {
    tutio_shell::init_logging();
    let builder = tauri::Builder::default()
        // First, so a second copy quits before anything else starts. Also when this one has no
        // window any more and is only finishing an update.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            tutio_shell::open_again(app);
        }))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(updater::launch_plugin())
        .on_window_event(on_window_event);
    tutio_shell::run(
        builder,
        tauri::generate_context!(),
        tutio_shell::Platform {
            new_player: Box::new(player::create),
            updater: Box::new(updater::DesktopUpdater::default()),
            commands: &["discord_available", "discord_presence", "media_controls"],
            handler: Box::new(tauri::generate_handler![
                discord::discord_available,
                discord::discord_presence,
                media::media_controls
            ]),
            on_start: |_| {},
            in_foreground: tutio_shell::always_in_foreground,
        },
    );
}

fn on_window_event(window: &Window, event: &WindowEvent) {
    minimized::on_window_event(window, event);
    // The page that would say so is gone, and the process may stay a while for an update.
    if matches!(event, WindowEvent::Destroyed) {
        discord::discord_presence(tauri::Manager::app_handle(window).clone(), None);
        media::window_closed();
    }
}
