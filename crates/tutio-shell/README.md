# tutio-shell

The Tauri layer every Tutio app shares: the commands the interface calls (`commands/`, one
module per area), app state (`state.rs`, with `sources_cache.rs` and `tmdb_gate.rs`), background
sync and clean exit (`lib.rs`), the update schedule (`update.rs`), and the `Player` trait
(`player.rs`) each app implements with its own video engine. Business rules are not here: the
commands ask `tutio-core` (ADR 0004).

An app calls `tutio_shell::run(builder, tauri::generate_context!(), Platform { .. })` with its
player, its own commands and plugins. See `apps/desktop/src-tauri/src/lib.rs`.
