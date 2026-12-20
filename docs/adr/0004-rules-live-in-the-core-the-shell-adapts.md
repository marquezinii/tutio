# Business rules live in the core, the shell only adapts, and the store has no trait

A rule about what the app does (who may change add-ons, when a video is finished, what sync
sends, which source plays first) lives in `tutio-core` and is tested there on an in-memory
SQLite database. `tutio-shell` turns a UI call into a core call and the answer back, and holds
only what needs Tauri (the app state, events, the player). The core talks to its database through
the concrete `Store` type, not through a repository trait: there is one database, SQLite on
every platform, its tests need no Docker, and sync needs transactions across tables that a
per-table trait would hide.

## Considered Options

- **Ports and adapters everywhere** (a `Store` trait, use-case types between commands and the
  core). Dropped: no second adapter exists or is planned before the TV phase, every method would
  be written twice, and the tests it would make possible already run on the real store in memory.
  Revisit when a target without SQLite (Tizen/webOS in a browser) is actually started.
- **Rules in the Tauri commands**, as several older commands still do. They can't be tested
  without a Tauri app, and the same rule ends up written in more than one place (setting keys
  were named in three crates); they move to the core with the next change in their area.

## Consequences

- `tutio-core` never depends on Tauri or on another `tutio-*` crate, and its `store` never
  reaches back into `sync`; `scripts/architecture.test.mjs` fails if that changes.
