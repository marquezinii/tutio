//! Tutio for Windows (and later macOS/Linux): libmpv for video, signed self-updates.
//! Everything else the app does lives in `crates/tutio-shell` and `packages/ui`.

mod player;
mod updater;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tutio_shell::init_logging();
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(updater::Pending::default());
    tutio_shell::run(
        builder,
        tauri::generate_context!(),
        tutio_shell::Platform {
            new_player: Box::new(player::create),
            commands: &["update_check", "update_install"],
            handler: Box::new(tauri::generate_handler![
                updater::update_check,
                updater::update_install
            ]),
            on_start: |_| {},
            in_foreground: tutio_shell::always_in_foreground,
        },
    );
}
