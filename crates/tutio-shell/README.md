# tutio-shell

The Tauri layer every Tutio app shares: the commands the interface calls (`commands.rs`),
app state (`state.rs`), background sync and clean exit (`lib.rs`), and the `Player` trait
(`player.rs`) each app implements with its own video engine.

An app calls `tutio_shell::run(builder, tauri::generate_context!(), Platform { .. })` with its
player, its own commands and plugins. See `apps/desktop/src-tauri/src/lib.rs`.
