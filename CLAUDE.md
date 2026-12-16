# Tutio: notes for Claude

Free, open-source media center for Stremio add-ons. Tauri 2 + Svelte 5 + Rust. Windows and
Android now, TVs later. Talk to the maintainer in Portuguese (pt-BR); code, comments and commit
messages in English.

## Map

Where each thing lives and which check covers it: `CONTRIBUTING.md` (table at the top).
Short version: `packages/ui` (the one interface), `crates/tutio-core` (add-ons, library,
sync), `crates/tutio-stream` (torrents), `crates/tutio-shell` (Tauri commands shared by the
apps), `crates/tutio-player` (libmpv, Windows only), `apps/desktop`, `apps/android`, `apps/tv`
(empty), `site` (tutio.online Worker), `supabase` (sync backend), `scripts`, `docs`.

## Branches and releases (docs/releasing.md)

- Work on **`dev`**. Commit and push there freely: CI runs, and Android pushes leave a signed
  APK artifact for testing on a phone.
- **Merging into `main` publishes a release by itself**, only for the apps whose files changed.
  PR labels override: `release:desktop`, `release:android`, `release:tv`, `sem-release`;
  `[skip release]` in the message ships nothing.
- Never create `v*` tags, never run `scripts/set-version.mjs` to commit a version, never edit
  version numbers by hand: CI stamps them. Only merge `dev` into `main` when the maintainer
  asks for a release.
- Rules live in `scripts/release-plan.mjs` (tests: `node --test scripts/release-plan.test.mjs`). Adding a platform:
  see the end of docs/releasing.md.

## Checks before committing

- Rust: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo test --workspace`.
- UI: `pnpm check` (0 errors). Texts go through `t("…")` in all five languages:
  `node --test scripts/i18n.test.mjs` (same keys and placeholders everywhere).
- Scripts or workflows: `node --test scripts/release-plan.test.mjs`, and lint workflows with actionlint when changed.
- Commit trailer: `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.

## Android

- Toolchain is in `C:\Tools` (read its README's Android note). Run Gradle/Tauri/Java from
  PowerShell after `. C:\Tools\env.ps1`; in Git Bash Java's loopback fails.
- Emulator build: `pnpm tauri android build --apk --debug --target x86_64` in `apps/android`.
  Debug builds can be driven over Chrome DevTools (`adb forward tcp:9222
  localabstract:webview_devtools_remote_<pid>`); release builds can't.
- Measure on a real phone: `scripts/android-measure.ps1` (targets: start ≤ 1.5 s, home ≤ 150 MB).
  Emulator memory numbers are inflated (software GPU) and don't count.
- `res/xml/network_security_config.xml` must keep allowing http: a dependency
  (rustls-platform-verifier) ships one that forbids it, which breaks http streams and subtitles.

## Never

- Regenerate the signing keys (`%USERPROFILE%\.tauri\tutio.key`, `tutio-android.jks`): installed
  apps would stop updating.
- Commit add-on URLs with personal keys, `.env` files, `keystore.properties`.
- Put the maintainer's email anywhere public (git identity uses the GitHub noreply address).
