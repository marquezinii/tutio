# Tutio: notes for Claude

Free, open-source media center for Stremio add-ons. Tauri 2 + Svelte 5 + Rust. Windows and the
browser (installable, also on phones) now; the Android app is **on pause** since 2026-12-31 (see
"Android" below); TVs later. Talk to the maintainer in Portuguese (pt-BR); code, comments and commit
messages in English.

## Map

Where each thing lives and which check covers it: `CONTRIBUTING.md` (table at the top).
Short version: `packages/ui` (the one interface), `crates/tutio-core` (add-ons, library,
sync), `crates/tutio-stream` (torrents), `crates/tutio-shell` (Tauri commands shared by the
apps), `crates/tutio-player` (libmpv, Windows only), `crates/tutio-web` + `apps/web` (Tutio in
the browser: the core for wasm32 in a worker; live on app.tutio.online since 2026-12-21), `apps/desktop`,
`apps/android`, `apps/tv` (empty), `site` (tutio.online Worker), `supabase` (sync backend),
`scripts`, `docs`.
Boundaries (who may depend on whom, where rules and setting keys live, the test that keeps
each): `docs/architecture.md`; `node --test scripts/architecture.test.mjs` fails when one breaks.
Business rules go in `tutio-core` with a test, not in a Tauri command (ADR 0004); setting keys
are named only in `tutio_core::keys`.

## Knowledge graph (graphify)

`graphify-out/` is a local graph of the code and the docs: not committed, so a fresh clone has none and a
worktree reads the main checkout's with `--graph C:/Projects/Tutio/graphify-out/graph.json`. What it leaves
out: `.graphifyignore`. No graph: search as usual.

- Look there before the first grep or file read of a question about the code, and tell subagents that explore
  the code to do the same. One symbol or file: `graphify def|callers|callees NAME`, `graphify outline|importers
  FILE`. How a feature spans files: `graphify query "<question>" --seed <Symbol>` (without a seed, everyday
  words match unrelated names). Which code keeps a rule, or why: `graphify explain "<concept>"`, and
  `graphify section "<heading>"` for a part of a doc.
- **Nothing found is not proof.** Measured 2027-01-01: 1 in 5 Rust methods and 1 in 3 interface functions that are
  called show no caller, and nothing links the interface to the Tauri commands. `callers` adds the lines
  ripgrep finds, so read those too; `tests`, `chain` and `affected` don't: grep before trusting an empty answer.
- Git hooks rebuild the code part in the background after a commit, merge, rebase or branch switch (about
  20 s, one core; log in `~/.cache/graphify-rebuild.log`). For uncommitted work: `graphify update .`. What was
  read from a doc by a model only changes with `/graphify --update`, which costs tokens: run it when asked.
- New clone: `pip install "graphifyy[sql]"`, `/graphify .`, `graphify hook install`, then delete the
  `.gitattributes` that one creates (its merge driver is for a committed graph).

## Branches and releases (docs/releasing.md)

- Work on **`dev`**. Commit and push there freely: CI runs.
- **Merging into `main` publishes a release by itself**, only for the apps whose files changed;
  never Android, on pause, unless its label asks for it.
  PR labels override: `release:desktop`, `release:android`, `release:tv`, `sem-release`;
  `[skip release]` in the message's subject line (or on a line of its own) or the PR title ships nothing.
- Never create `v*` tags, never run `scripts/set-version.mjs` to commit a version, never edit
  version numbers by hand: CI stamps them. Only merge `dev` into `main` when the maintainer
  asks for a release.
- Rules live in `scripts/release-plan.mjs` (tests: `node --test scripts/release-plan.test.mjs`). Adding a platform:
  see the end of docs/releasing.md.

## Checks before committing

- Rust: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo test --workspace`. On a fresh checkout `--workspace` needs `pwsh
  scripts/fetch-libmpv.ps1` once and `pnpm --filter @tutio/ui build` (the desktop app embeds
  `packages/ui/build`). `tests/live_sync.rs` is `#[ignore]`: run it with `-- --ignored` against
  the local stack (`pnpm supabase start`) when sync or `supabase/` changes, with
  `TUTIO_LIVE_URL`, `TUTIO_LIVE_KEY`, `TUTIO_LIVE_MAIL` and `TUTIO_LIVE_SECRET_KEY` taken from
  `pnpm supabase status -o env` (the secret key lets a full run get past the sign-up limits). CI's
  `sync-server` job runs them on `dev` (never on `main`) when sync, `supabase/` or the account page change.
  `crates/tutio-player/tests/real_mpv.rs` drives the shipped libmpv (Windows only).
- Automatic source choice (`crates/tutio-core/src/autopick`, the player's attempts): `cargo test
  -p tutio-core --test autopick_eval -- --nocapture` plays the frozen old choice and today's on
  the same evenings and fails on a regression; update the tables in `docs/autopick.md` when the
  numbers move on purpose. Never edit `tests/autopick_eval/v1.rs` (the baseline). `--test
  autopick_season` does the same for what it learns on a device (`autopick/learn.rs`, `habits.rs`).
- Android (on pause: only when `apps/android` itself changes): the Kotlin plugins' Android-free
  rules live in `Rules.kt`, tested on the JVM with `gradlew.bat :app:testUniversalDebugUnitTest`
  in `apps/android/src-tauri/gen/android` (PowerShell). The emulator smoke flow is `apps/android/maestro/smoke.yaml` (local only).
- Toolchains are pinned, here and in CI: Rust in `rust-toolchain.toml` (Dependabot bumps it),
  Node in `.node-version`, pnpm in `package.json` (`packageManager`), the Supabase CLI and
  wrangler in the root `package.json` scripts. Change a version there, nowhere else; a new
  root file every app is built from goes in `SHARED` (`scripts/release-plan.mjs`) and CI's
  path filters (a test checks they agree).
- UI: `pnpm check` (0 errors), `pnpm test:ui` (vitest; tests sit next to the code as `*.test.ts`)
  and `pnpm --filter @tutio/ui e2e` (Playwright smoke flows over the mock; browsers from
  `C:\Tools`, so run `. /c/Tools/env.sh` first; `@playwright/test` is pinned to their version).
  `pnpm --filter @tutio/ui e2e:web` opens the real web build (after `node apps/web/build.mjs`). Texts go through `t("…")` in all five languages:
  `node --test scripts/i18n.test.mjs` (same keys and placeholders everywhere).
- A Tauri command, or a struct one takes or gives: `node scripts/command-types.mjs` rewrites
  `packages/ui/src/lib/commands.rust.ts`, and `pnpm check` fails where `commands.ts` or `types.ts`
  disagrees (`commands.contract.ts`). Never edit the generated file.
- Boundaries: a change to a `Cargo.toml`, a `tauri.conf.json`, `tutio-core/src/store`, `keys.rs`,
  `clock.rs`, the ranking or the shell state files runs `node --test scripts/architecture.test.mjs`
  (CI's tooling job runs it too).
- Scripts or workflows: `node --test "scripts/*.test.mjs"` (release plan, minisign, i18n, and
  `model.test.mjs`, which keeps the numbers the interface, the core and the Supabase migrations
  each repeat equal). A test that checks CI's path filters reads them through
  `scripts/ci-filters.mjs`. The account emails in `supabase/templates` are generated: edit
  `scripts/email-templates.mjs` and run it (`email-templates.test.mjs` fails on a stale one). Lint workflows
  with `actionlint` (in `C:\Tools`; CI runs it too) when changed. Actions are pinned by commit
  (`uses: owner/action@<sha> # vX.Y.Z`); Dependabot moves the pins.
- Secrets: the repository is public. CI's `secrets` job runs gitleaks over the whole history
  (`.gitleaks.toml` allows a few known look-alikes by exact value). Locally: `gitleaks git
  --redact .` (in `C:\Tools`). A real secret that reached a commit is burned: rotate it first,
  then decide with the maintainer about rewriting history.
- A dependency added, removed or bumped (Cargo, the UI's pnpm deps, Android Gradle): regenerate
  `node scripts/third-party-notices.mjs` (CI fails on a stale `THIRD_PARTY_NOTICES.md`). After a
  Gradle change, first refresh the resolved Android runtime classpath in `scripts/third-party-android.json`
  with `node scripts/third-party-android.mjs` (needs the Android build environment); the notices
  read that snapshot, including Maven transitives, instead of the `implementation()` lines.
- Disk: Cargo never deletes old build output (target/ once reached 166 GB).
  `pwsh scripts/tidy-target.ps1` runs `cargo clean` when the toolchain changed or target/ is
  over 40 GB; the maintainer's local `.claude/settings.local.json` runs it at session start.
  Dev builds keep line tables only and the apps' lib crate types are trimmed (root and apps'
  `Cargo.toml`): don't put Tauri's template `staticlib`/`cdylib` back on desktop.
- Commit trailer: `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.

## Deploys outside CI (ask the maintainer first)

CI only builds and releases the apps. These go out by hand, and only with the maintainer's OK:
- Supabase migrations and edge functions (`pnpm supabase db push --remote`, `pnpm supabase functions
  deploy …`), with the pinned CLI; the Supabase MCP connector can't see this project. If
  `pnpm supabase start` can't pull an image, delete `supabase/.temp/*-version` (linking pins the
  remote's versions). On Windows `supabase_vector` restarts in a loop (its log: listing the
  running containers through the Docker API fails): only Studio's logs miss it, sync and
  tests don't.
- The site: `node site/build.mjs`, then `pnpm wrangler deploy` (runs in `site/`).
- GitHub settings, rulesets and secrets.
- One-off steps waiting for a release are listed at the top of `docs/releasing.md`.

## Current plan

Phases 1, 2 and 5, the domain model and the December 2026 feature rounds are done; their specs and
plans are in git history (`git log -- docs/superpowers`). Phase 3 (TV) is on hold by the
maintainer's call and needs its own design document first (what has to change:
`apps/tv/README.md`). Manual deploys still waiting are at the top of `docs/releasing.md`.

Product, positioning and requirements (competitors, personas, requirement IDs P-/F-/N-, success
metrics that never track anyone): `docs/superpowers/specs/2026-12-19-objetivo-produto-requisitos-design.md`.
Phase 4 (`plans/2026-12-19-fase-4-produto-validacao.md`) validates demand before new features:
tasks 1-6 are done (approved 2026-12-19 with the defaults D-1..D-7); the maintainer's outside
actions and the 2027-01-31 close-out (task 7) remain.

How the product behaves (journeys J-, business rules R-<area>-, state machines E-, each pointing
at the code that enforces it): `docs/product/jornadas-regras-estados.md`; update a rule there in
the same commit that changes it. Vocabulary: `GLOSSARY.md` (one word per concept; new UI text and docs say
"source" for a way to play; old code comments saying "link" stay as they are). Hard-to-reverse decisions: `docs/adr/`.

Architecture and boundaries: `docs/architecture.md` (what was left for later, with the reason for
each, is under "Known debts"). Architecture skills are lenses, not requirements: no services,
CQRS, event sourcing, new layers or build tools without a concrete, shown need.

Domain model and consistency: `docs/domain-model.md` maps each concept to its identity, its invariants (and who enforces
each) and its name in each layer. Stored names (tables, setting keys, backup fields, the
Supabase schema) never change; code names follow `GLOSSARY.md` (ADR 0005). Who may do what in a
household is `tutio-core` `store/household.rs`. What was left for later is
under "Known gaps" there.

## Android

- **On pause since 2026-12-31, the maintainer's decision.** New work is for Windows and the browser: don't
  build, test, port or plan anything for Android, and don't touch `apps/android`, unless Felipe asks. Two
  exceptions: a serious fix (ask first), and the smallest edit that keeps `cargo clippy --workspace` and
  the script tests passing after a shared change. Shared code keeps its Android branches (`isAndroid`,
  `target_os = "android"`): leave them as they are, neither removed nor extended. A feature that would need
  native Android work ships without it. What the pause switches off, and how to end it:
  `docs/releasing.md`, "Android is on pause". The notes below are for then.
- Toolchain is in `C:\Tools` (read its README's Android note). Run Gradle/Tauri/Java from
  PowerShell after `. C:\Tools\env.ps1`; in Git Bash Java's loopback fails.
- Emulator build: `pnpm tauri android build --apk --debug --target x86_64` in `apps/android`.
  Debug builds can be driven over Chrome DevTools (`adb forward tcp:9222
  localabstract:webview_devtools_remote_<pid>`); release builds can't.
- Measure on a real phone: `scripts/android-measure.ps1` (targets: start ≤ 1.5 s, home ≤ 150 MB).
  Emulator memory numbers are inflated (software GPU) and don't count.
- `res/xml/network_security_config.xml` must keep allowing http: a dependency
  (rustls-platform-verifier) ships one that forbids it, which breaks http streams and subtitles.
- More gotchas (debug APK size, stale native libs, test update feed): `apps/android/README.md`.

## Never

- Regenerate the signing keys (`%USERPROFILE%\.tauri\tutio.key`, `tutio-android.jks`): installed
  apps would stop updating.
- Commit add-on URLs with personal keys, `.env` files, `keystore.properties`.
- Put the maintainer's email anywhere public (git identity uses the GitHub noreply address).
