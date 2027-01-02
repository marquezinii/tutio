# Contributing to Tutio

Thanks for helping! Tutio is one interface and one Rust core shared by several apps, so most
changes touch a single folder. This page tells you which one.

> Português: [CONTRIBUTING.pt-BR.md](CONTRIBUTING.pt-BR.md)

## Where things live

| You want to change… | Look in | Check it with |
|---|---|---|
| Screens, layout, texts, translations | `packages/ui` | `pnpm check`, `pnpm test:ui`, `pnpm --filter @tutio/ui e2e`, `pnpm ui:dev` |
| How add-ons, catalogs, sources, the library or sync work | `crates/tutio-core` | `cargo test -p tutio-core` |
| Which source automatic mode plays first | `crates/tutio-core/src/autopick` ([docs/autopick.md](docs/autopick.md)) | `cargo test -p tutio-core --test autopick_eval -- --nocapture` |
| What happens when a source fails mid-film (Seamless Failover) | `packages/ui/src/lib/player/failover.ts`, `stall.ts`, `run.ts` ([docs/seamless-failover.md](docs/seamless-failover.md), in Portuguese) | `pnpm test:ui`, `pnpm --filter @tutio/ui e2e` |
| How much of the film is kept loaded (Smart Buffer) | `packages/ui/src/lib/player/buffer.ts`, `crates/tutio-player/src/buffer.rs`, `packages/ui/src/lib/webPlayer.ts` ([docs/smart-buffer.md](docs/smart-buffer.md), in Portuguese) | `pnpm test:ui`, `cargo test -p tutio-player`, `pnpm --filter @tutio/ui e2e` |
| How the next episode is made ready before this one ends (Predictive Preloading) | `packages/ui/src/lib/player/preload.ts`, `preload` in `crates/tutio-shell/src/commands/playback/play.rs` ([docs/predictive-preloading.md](docs/predictive-preloading.md), in Portuguese) | `pnpm test:ui`, `cargo test -p tutio-player -p tutio-stream`, `pnpm --filter @tutio/ui e2e` |
| Who decodes a film and how it is drawn on each computer (Decoder AutoTune) | `crates/tutio-player/src/tune.rs`, `packages/ui/src/lib/player/frames.ts` ([docs/decoder-autotune.md](docs/decoder-autotune.md), in Portuguese) | `cargo test -p tutio-player`, `pnpm test:ui`, `pnpm --filter @tutio/ui e2e` |
| A film's HDR and what the screen makes of it (Smart HDR) | `crates/tutio-core/src/hdr.rs`, `crates/tutio-player/src/hdr.rs`, `apps/desktop/src-tauri/src/hdr.rs`, `apps/desktop/src-tauri/src/screen.rs`, `packages/ui/src/lib/hdr.ts` ([docs/smart-hdr.md](docs/smart-hdr.md), in Portuguese) | `cargo test -p tutio-core -p tutio-player -p tutio-desktop hdr`, `pnpm test:ui`, `pnpm --filter @tutio/ui e2e` |
| The screen's refresh rate for each film (Frame Rate Matching) | `crates/tutio-core/src/rate.rs`, `apps/desktop/src-tauri/src/hdr.rs`, `apps/desktop/src-tauri/src/screen.rs` ([docs/frame-rate-matching.md](docs/frame-rate-matching.md), in Portuguese) | `cargo test -p tutio-core --lib rate`, `cargo test -p tutio-desktop --lib hdr`, `pnpm --filter @tutio/ui e2e` |
| The player's technical panel (Playback Diagnostics) | `packages/ui/src/lib/player/diagnostics.ts`, `packages/ui/src/lib/components/PlaybackDiagnostics.svelte`, `apps/desktop/src-tauri/src/stats.rs`, `packages/ui/src/lib/webPlayer.ts` ([docs/playback-diagnostics.md](docs/playback-diagnostics.md), in Portuguese) | `cargo test -p tutio-desktop stats`, `pnpm test:ui`, `pnpm --filter @tutio/ui e2e` |
| What the Add-ons page says of each source add-on (Source Health Engine) | `crates/tutio-core/src/health.rs`, `store/health.rs`, `packages/ui/src/lib/addonHealth.ts` ([docs/source-health.md](docs/source-health.md), in Portuguese) | `cargo test -p tutio-core --lib health`, `pnpm test:ui` |
| How films sound (sound modes, volume above 100 %) | `crates/tutio-core/src/sound.json`, `crates/tutio-player/src/sound.rs`, Android `SoundDsp.kt`, `packages/ui/src/lib/player/soundDsp.ts` ([docs/som.md](docs/som.md), in Portuguese) | `cargo test --release -p tutio-player --test sound -- --nocapture --test-threads 1` (Windows) |
| What a search shows first | `crates/tutio-core/src/relevance.rs` | `cargo test -p tutio-core --test search_eval -- --nocapture` |
| What Discover suggests, and why | `crates/tutio-core/src/taste`, `for_you.rs` ([docs/descobrir.md](docs/descobrir.md)) | `cargo test -p tutio-core --test taste_eval -- --nocapture` |
| Torrent streaming | `crates/tutio-stream` | `cargo test -p tutio-stream` |
| Commands the UI calls, app state, background sync | `crates/tutio-shell` | `cargo clippy -p tutio-shell` |
| Something only on Windows (video with libmpv, updater, installer, window) | `apps/desktop` | `pnpm dev` |
| Something only on Android (on pause, see [docs/releasing.md](docs/releasing.md): open an issue first) | `apps/android` | `pnpm android:dev`, `cargo test -p tutio-android`, `gradlew :app:testUniversalDebugUnitTest` (in `src-tauri/gen/android`) |
| Tutio in the browser (commands, worker, build) | `crates/tutio-web`, `apps/web` | `cargo test -p tutio-web`, `node apps/web/build.mjs`, then `pnpm --filter @tutio/ui e2e:web` and `node apps/web/serve.mjs` (needs the wasm32 target, clang and wasm-bindgen: see `apps/web/build.mjs`) |
| TVs | `apps/tv` (not started: open an issue first) | |
| tutio.online | `site` | `node site/build.mjs`, `node --test scripts/site-worker.test.mjs`; its pictures of the app, in each language: `node site/shots.mjs` |
| The account page (app.tutio.online) | `site/app` | `node --test scripts/account-page.test.mjs`; live: `live_sync.rs` `the_account_page_writes_reach_devices_and_survive_old_pushes` |

How the pieces fit:

```
packages/ui (Svelte) ──invoke──► crates/tutio-shell ──► tutio-core, tutio-stream
                                        ▲
              apps/desktop ─────────────┤  each app adds its video player,
              apps/android ─────────────┘  its own commands and plugins
```

- The UI is the same on every app. Phone-only styles hang off `html.mobile`;
  `layout.mobile` (`#lib/layout.svelte.ts`) says the same to the code, and `#lib/platform.ts`
  tells you where the page runs (`isAndroid`).
- The player page speaks mpv's vocabulary (`set_property`, `command`). Each app translates it to
  its engine through the `Player` trait in `crates/tutio-shell/src/player.rs`, so Seamless Failover,
  subtitles, next episode and progress work everywhere without changes.
- A command only one app has (Android's system bars) lives in that app and is registered through
  `tutio_shell::Platform`. Each app's updater plugs in there too (`Platform::updater`, the
  `tutio_shell::update::Updater` trait); the schedule and the Settings commands are shared.

Which part may depend on which, where each kind of rule lives, and the tests that keep those
boundaries: [docs/architecture.md](docs/architecture.md).

Before changing how something behaves, read its rule in
[docs/product/jornadas-regras-estados.md](docs/product/jornadas-regras-estados.md) (journeys,
business rules and states, in Portuguese) and use the words in [GLOSSARY.md](GLOSSARY.md).
How each concept is identified, which rule guarantees what, and the name it has in the
database, on the sync server and in backup files: [docs/domain-model.md](docs/domain-model.md).
Stored names (a table, a setting key, a backup field) never change; code names follow the
glossary ([ADR 0005](docs/adr/0005-stored-names-stay-the-code-speaks-the-glossary.md)).

## Getting set up

Rust, Node and pnpm, at the versions the repository pins so your build matches CI's:
`rust-toolchain.toml` (rustup installs it by itself on the first `cargo` command),
`.node-version` (read by fnm, nvm-windows, Volta and others) and `packageManager` in
`package.json` (`npm i -g pnpm@<that version>`). On Windows, also 7-Zip for
`scripts/fetch-libmpv.ps1`. Then, from the repository root:

```bash
pnpm install
pnpm ui:dev        # the interface in your browser; add ?mobile to the URL for the phone layout
pnpm dev           # the Windows app (run scripts/fetch-libmpv.ps1 once first)
pnpm android:dev   # Android: see apps/android/README.md for the SDK, NDK and JDK 21
```

Most UI work can be done with `pnpm ui:dev` alone: it runs over a stand-in for the Rust side
(`packages/ui/src/lib/mock.ts`), and `?seed` in the URL opens it as a returning user with sources
to play.

The core also builds for browsers (the web version). CI checks it; to do it yourself, add the
target once (`rustup target add wasm32-unknown-unknown`) and point the C compiler at a clang
that targets wasm (SQLite is C), then lint it and run `tests/wasm.rs` in Node with
`wasm-bindgen-test-runner` (`cargo install wasm-bindgen-cli` at the `wasm-bindgen` version in
`Cargo.lock`):

```bash
export CC_wasm32_unknown_unknown=clang AR_wasm32_unknown_unknown=llvm-ar
cargo clippy -p tutio-core --target wasm32-unknown-unknown -- -D warnings
CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUNNER=wasm-bindgen-test-runner \
  cargo test -p tutio-core --target wasm32-unknown-unknown --test wasm
```

Working on sync or `supabase/`? `pnpm supabase start` runs the backend locally in Docker, with
the migrations applied (the Supabase CLI's version is pinned in `package.json`). The
end-to-end sync tests run against it; see the top of `crates/tutio-core/tests/live_sync.rs`. CI
runs them the same way when the server or the sync code changes.

## Before you open a pull request

- Open it against the `dev` branch. `main` is what people have: merging into it publishes a
  release ([docs/releasing.md](docs/releasing.md)).
- One topic per pull request. A bug on Android and a new setting are two pull requests.
- Run the checks for the folders you touched (table above). CI runs only the jobs for what
  changed. The Android app is on pause, and CI doesn't build it.
- Interface: CI also opens it in a real browser, over the same stand-in (`packages/ui/e2e`).
  To run those flows, `pnpm --filter @tutio/ui exec playwright install --only-shell chromium` once,
  then `pnpm --filter @tutio/ui e2e` (add a file's name to run only that one).
- Rust: `cargo fmt --all` and `cargo clippy --workspace --all-targets -- -D warnings`. On a fresh
  checkout `--workspace` first needs `pwsh scripts/fetch-libmpv.ps1` and
  `pnpm --filter @tutio/ui build`, because it includes the Windows app; or name only the crates
  you touched (`-p tutio-core`).
- Texts the person sees go through `t("...")` in all five languages
  (`packages/ui/src/lib/i18n`). English is enough to start; say so in the pull request.
  `node --test scripts/i18n.test.mjs` lists missing texts and `{placeholders}` that differ.
- Changed a command the UI calls, or a struct it takes or gives? Run `node scripts/command-types.mjs`
  and then `pnpm check`: it says where the interface's types no longer match.
- Screenshots help a lot for anything visual, on a phone and on a computer if both changed.
- Never commit add-on URLs with personal keys, signing keys or `.env` files.

## Reporting bugs

Use the issue form and pick the platform. Please don't paste add-on URLs: they often carry
personal keys.

## License

By contributing you agree that your work is released under GPL-3.0-or-later, like the rest
of Tutio.
