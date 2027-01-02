# Architecture: the parts and their boundaries

The map for people and agents changing Tutio. Each rule below has a test that enforces it, so
it stays true without anyone having to remember it. Product rules (what the app does) live in
[product/jornadas-regras-estados.md](product/jornadas-regras-estados.md); the words in
[GLOSSARY.md](../GLOSSARY.md); each concept's identity, invariants and names per layer in
[domain-model.md](domain-model.md); the reasons behind hard-to-reverse choices in [adr/](adr/).

## The parts

One app process per device; the only servers are Supabase (optional sync) and the Workers behind
tutio.online (site and update feeds) and app.tutio.online (the account page, static; it talks to
Supabase straight from the browser, ADR 0007). The real boundaries are processes and IPC. In a
browser (Tutio in the browser) the same interface talks to the same core built for wasm32, through
`tutio-web` in a dedicated worker instead of the shell; the diagram after this one shows it.

```mermaid
flowchart LR
    subgraph device["Device (one app process)"]
        ui["WebView<br/>packages/ui (Svelte)"]
        shell["tutio-shell<br/>Tauri commands, app state"]
        core["tutio-core<br/>add-ons, library, sync, SQLite"]
        stream["tutio-stream<br/>librqbit + HTTP on 127.0.0.1"]
        player["tutio-player (libmpv, Windows)<br/>or the Kotlin Media3 plugin (Android)"]
        ui -- "invoke / events" --> shell
        shell --> core
        shell --> stream
        shell -- "Player trait" --> player
        player -- "HTTP Range + token" --> stream
    end
    core -- "HTTPS, Stremio protocol" --> addons["Third-party add-ons"]
    core -- "HTTPS" --> tmdb["TMDB"]
    core -- "HTTPS, GoTrue + PostgREST" --> supa["Supabase: Postgres, RLS, triggers,<br/>tutio-signup function"]
    shell -- "HTTPS, signed feed" --> site["tutio.online and GitHub Releases"]
    core -- "HTTPS, only for a profile that connected them" --> trackers["Trakt, SIMKL"]
    stream -- "BitTorrent" --> peers["Peers"]
```

```mermaid
flowchart LR
    subgraph tab["Browser tab (app.tutio.online)"]
        page["packages/ui in web mode<br/>lib/web.svelte.ts"]
        subgraph worker["Dedicated worker (apps/web/worker.js)"]
            web["tutio-web<br/>the commands, one owner per browser"]
            wcore["tutio-core (wasm32)<br/>SQLite on OPFS"]
            web --> wcore
        end
        page -- "postMessage" --> web
    end
    wcore -- "HTTPS (CORS)" --> waddons["Add-ons, TMDB, Supabase"]
```

| Part | Owns | Must not |
|---|---|---|
| `packages/ui` | Screens, texts (five languages), the order things are shown in | Call the network or the disk: everything goes through `#lib/api.ts` |
| `crates/tutio-shell` | The commands the UI calls, the app state, background sync, update schedule | Hold a business rule a test can't reach (see "Where rules live") |
| `crates/tutio-core` | Add-on protocol, ranking (automatic mode), library, progress, seen marks, profiles, sync, import, backup, the SQLite schema and every setting key | Know Tauri, a player, or another `tutio-*` crate |
| `crates/tutio-stream` | Torrents: the librqbit session, safe file names, file choice, the local HTTP server | Know the core or the shell |
| `crates/tutio-player` | The libmpv binding (Windows) | Know anything above it |
| `crates/tutio-web` | The browser's commands (the shell's twin for a page): its state, the worker glue, signing out by emptying the browser's database (R-SYNC-14), the sources and subtitles a `<video>` plays (R-PLAY-12; the `<video>` itself is `packages/ui/src/lib/webPlayer.ts`) | Depend on Tauri or any crate but the core; hold a rule the apps would need too (it goes in the core) |
| `apps/web` | The worker that owns the database (a Web Lock, one tab at a time), the service worker that keeps the program in the browser (`sw.js`: R-UPD-4) and the build that puts core, workers and interface together, within N-11's 2 MB | Ship the wasm in the apps' bundle: the interface only names `/tutio-worker.js` and `/sw.js` in web mode. Keep in the service worker anything but the program: what add-ons, TMDB and the sync server answer never passes through it, nor does the account page |
| `apps/desktop`, `apps/android` | What only one platform has: its player, its updater, its own commands | Reach the core except through the shell |
| `supabase/` | The sync server's tables, limits, row-level security and triggers | Trust the client: limits and the newest-row rule are enforced again there |
| `site/app` | The account page: the only writer of a profile's PIN and kids mark and of the family lock; email, password, devices and deletion. It also edits what belongs to a person (ADR 0008) | Share an origin with the public site, load a script it doesn't serve itself, or put server text in as HTML |

## Dependency rules (and the test that keeps each)

```mermaid
flowchart TB
    desktop["apps/desktop"] --> shell["tutio-shell"]
    desktop --> player["tutio-player"]
    android["apps/android"] --> shell
    shell --> core["tutio-core"]
    shell --> stream["tutio-stream"]
    web["tutio-web"] --> core
```

| Rule | Checked by |
|---|---|
| Crates depend only along the arrows above; no Tauri in core, stream or player | `scripts/architecture.test.mjs` `crates_depend_only_along_allowed_edges` (CI's tooling job runs it whenever a file it reads changes: `tooling_filter_covers_what_these_checks_read`) |
| Inside the core, `store` never uses `sync` or `import`; `keys` and `clock` use nothing; `autopick`'s ranking, what it learns (`learn.rs`, `habits.rs`) and its reader of file headers use only `types` (no network, no database, no clock: `gather.rs`, `check.rs` and `looks.rs` do the asking) | `core_modules_without_cycles` |
| In the shell, the state (`state.rs`, `player.rs`) never uses a command module; commands use the state | `app_state_does_not_use_commands` |
| The core builds for browsers (`wasm32-unknown-unknown`); outside unit tests it takes its clocks and timers from `rt` and `clock`, never from `std::time::Instant`, `SystemTime` or tokio (they compile for wasm and trap there) | CI's `core-wasm` job (clippy for wasm32, `tests/wasm.rs` in Node); `crates/tutio-core/tests/no_native_only_time.rs` |
| Both apps build the same interface under the same content security policy | `both_apps_share_build_and_csp` |
| Every command of the interface is answered in a browser in exactly one place: the worker (`tutio-web` `COMMANDS`), the page itself, or listed as not available there | `packages/ui/src/lib/web.test.ts` |
| The browser build stays within N-11 (2 MB brotli to start) and `tutio-web` lints for wasm32 | CI's `web` job (`apps/web/build.mjs` fails over the limit) |
| The browser build that goes live opens, answers from its core and finds its database again after a reload | `packages/ui/e2e-web/build.spec.ts` over `apps/web/dist` (CI's `web` job, before it keeps the files) |
| The service worker keeps a version whole or not at all (each file checked against the build's hash), and the next one waits until the page lets it in | `packages/ui/e2e/pwa.spec.ts` (the real `sw.js` in Chromium), `packages/ui/src/lib/pwa.test.ts`, `scripts/web-build.test.mjs` |
| app.tutio.online answers each address with one CSP: the app's at `/`, the strict one on the account page | `scripts/account-page.test.mjs` |
| Command names match between the UI and every `generate_handler!` | `packages/ui/src/lib/commands.test.ts`, run by CI's `ui` job also when those Rust files change (`ui_filter_covers_command_lists`) |
| Every command the UI calls has a mock, so `pnpm ui:dev` works without Rust | `packages/ui/src/lib/mock.ts` is typed by the command map |

## Where rules live

- **A business rule lives in `tutio-core`**, with a unit test on an in-memory database. The shell
  reads arguments, calls the core and maps the answer (decision: [ADR 0004](adr/0004-rules-live-in-the-core-the-shell-adapts.md)).
  Who may do what in a household (the main profile, the family lock, managing the account) is
  `tutio-core` `store/household.rs` (including which settings the page may save,
  `page_setting_refusal`); subtitles are `subtitles.rs`; merging imported people and reading a
  backup are `import.rs`; a reconfigured add-on replacing its old copy is
  `Store::retire_older_copies`; TMDB as the apps ask it (the gate, the breaker, the cache keys,
  localized titles, trailers, the cast, people and the kids filter) is `tmdb_service.rs`; the order of
  a saga's films and which one comes next is `saga.rs` (pure); what a
  search shows first is `relevance.rs` (pure: no network, no database), and `search.rs` gathers what it
  needs; what a profile likes and what to suggest is `taste/` (pure as well), and `for_you.rs`
  gathers for it ([descobrir.md](descobrir.md)); a device's side
  of sync (which server, the saved session, what a sign-in means for the data here, one full
  cycle) is `sync/device.rs`. What still lives in commands: the player's property mapping
  (mpv vocabulary, allowed to stay in the shell), sign-out (`sync_sign_out`: its safety copy is
  a file in the app's folder, which differs per app), and turning the player preferences into automatic mode's `Prefs`
  (`sources.rs` `prefs_for`: next to `autopick`, which waits for the branches that change it).
  The guards on what reaches the system and the player (`app.rs` `link_allowed`,
  `playback/guards.rs`) stay in the shell: they protect Tauri and mpv, not a product rule.
- **Setting keys** are named once, in `tutio_core::keys`, with the three kinds the app knows:
  account keys (`account.*`, they sync), device secrets (`sync.*`, the active profile: never in
  backups, gone with the account) and device preferences; `keys::travels_in_backup` says which
  go into a backup file. The interface writes two keys of its own (`home`, `welcome_done`, the
  latter also named in `keys` because a migration reads it), Settings › Playback and sound writes
  `skip.aniskip` (named in `keys` too: the core's `skip` reads it) and, on the desktop, Settings ›
  Connected services writes `discord.presence` (named in `keys`: the core keeps it out of backups and from kids
  profiles, the desktop's `discord.rs` asks the shell before every update), and an app may
  keep one when nothing else reads it (Android's `update.feed`).
- **The clock** is `tutio_core::clock`: dates of local changes and the sync server's timestamps.
  The monotonic clock, sleeps and time limits are `tutio_core::rt` (tokio on native, the
  browser's timers on wasm), which is also where a boxed future drops `Send` on wasm.
- **What differs in a browser** (the web version,
  [superpowers/specs/2026-12-20-tutio-no-navegador-design.md](superpowers/specs/2026-12-20-tutio-no-navegador-design.md)):
  `rt`, `addon::read_capped` (the 16 MiB cap over fetch's body stream), `AddonClient::new`
  (per-request limits, no User-Agent), `Store::open` (no WAL, no copy before a migration) and the
  Nuvio import (refused: a browser can't read another app's files). Everything else is the same
  code on every target.
- **The finished threshold** (92%) is `tutio_core::store::FINISHED_AT` on the Rust side and
  `FINISHED` in `packages/ui/src/lib/episodes.ts` on the interface side; `scripts/model.test.mjs`
  keeps them, the profile cap and the profile name limit equal across the interface, the core
  and the sync server's migrations.
- **Sync** ships row state with a `dirty` flag and deletion markers, newest row wins (ADR 0003).
  "Continue watching" is a query over progress and seen marks, not a stored table. The sync
  server repeats the limits and the newest-row rule in its triggers (`supabase/migrations`), so a
  change to either side changes both.

## Contracts across boundaries

| Boundary | Contract | Kept by |
|---|---|---|
| UI → shell | `packages/ui/src/lib/commands.ts` (names, arguments, answers), compared by the compiler with `commands.rust.ts`, which `scripts/command-types.mjs` writes from the Rust commands and the structs they take and give; events `player`, `sync-changed`, `addons-changed` carry nothing the screens read except `player` | `commands.contract.ts` (`pnpm check`), `scripts/command-types.test.mjs` (a stale `commands.rust.ts` fails; `tutio-web`'s own answers keep the shell's shapes), `commands.test.ts` |
| shell → UI, errors | A failure the person may see starts with a code (`invalid_addon_url: …`); the interface says `err.<code>` in every language, and what follows the code is for logs (`error.rs`, `errorText`) | `error.rs`, `i18n/index.test.ts`, `scripts/i18n.test.mjs` |
| Saved settings → UI | `player`, `home`, `ui` and what the page keeps in the browser are read field by field (`packages/ui/src/lib/saved.ts`, `pageStorage.ts`): a wrong one counts as unset, as in `player_prefs.rs` | `Readers<T>` (a field without its reader doesn't compile), `api.test.ts`, `pageStorage.test.ts` |
| shell → app | `tutio_shell::Platform`, the `Player` trait (mpv's vocabulary), `update::Updater` | the compiler |
| core → add-ons | Stremio's protocol, normalized in `addon.rs` and `types.rs` (16 MiB cap, timeouts; one wrong field or item costs only itself) | `tutio-core` tests with `wiremock` |
| Add-on playlist → mpv | A playlist may only name web addresses (`PLAYLIST_PROTOCOLS`): a `file:` in one opened this computer's files and network shares | `tutio-player` `tests/real_mpv.rs` |
| Downloaded subtitle → mpv | Read only by ffmpeg (`sub-demuxer=lavf`): as one of mpv's own lists of files (EDL, CUE) it opened any file or network share it named | `tutio-player` `tests/real_mpv.rs` |
| core → sync server | `sync/wire.rs` rows ↔ `supabase/migrations` | `wire.rs` pins the column names; `scripts/model.test.mjs` the shared limits; `tests/sync_offline.rs` (a mock server); `tests/live_sync.rs` and `live_limits.rs` against `pnpm supabase start` (CI's `sync-server` job, when either side changes) |
| app → update feed | Signed feeds (minisign on Windows, APK certificate and SHA-256 on Android) | `scripts/release-scripts.test.mjs`, `scripts/verify-minisign.test.mjs`, `docs/releasing.md` |

## What is deliberately not here

- **Services, queues, event sourcing, CQRS.** One process per device, a free-tier backend and no
  running cost; the sync's row state already gives checkpoints (a cursor per table), idempotent
  apply and compare-and-set on `dirty`. Why not an event log: [ADR 0003](adr/0003-local-first-sync-row-level-last-writer-wins.md).
- **A repository trait over the store, use-case classes.** One database, tests that already run
  on it in memory: [ADR 0004](adr/0004-rules-live-in-the-core-the-shell-adapts.md).
- **Turborepo or Nx.** pnpm workspaces, the Cargo workspace and CI's path filters cover two apps,
  one interface and four crates. The apps reach the interface through `tauri.conf.json`
  (`beforeBuildCommand`, `frontendDist`), not a `package.json` dependency.
- **Flutter, Qt or Compose.** Tauri uses the WebView2 Windows already has, the Rust ecosystem
  brings librqbit, and libmpv plays any codec. Flutter was the runner-up (a bigger binary, Dart
  apart from Rust); Qt costs a solo developer more and ships 60-100 MB; Compose brings the JVM's
  weight. On Linux, embedding mpv under Wayland needs its render API (a known risk).

## Known debts (planned, not forgotten)

- One descriptor per synced table instead of eight lists. Needs `tests/live_sync.rs`: sync is the
  most sensitive part.
- The resumable download shared by both updaters. It must never break the automatic update, and
  needs a real phone.
- `AppState` split by job (playback, sync, TMDB): it touches every command.
- One language table and one password rule, each now repeated per layer; one reader of
  `generate_handler!`.
- On Android a DASH film in several periods takes no subtitles from outside the video
  (`PlayerPlugin.kt`, `noSideSubs`): Media3 can't join its slots to more than one period.
- Someone with many networks (four /24s) can use up a day of sign-ups. A CAPTCHA or a proof of work
  would close it: a product decision.
- A torrent reopened while it closes can be removed under it, for `btmh`-only magnets.
- A silent Android update can still ask (the 30 s limit, another installer owning the updates):
  needs a real phone.
