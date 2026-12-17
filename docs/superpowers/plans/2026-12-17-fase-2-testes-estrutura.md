# Phase 2 — Tests and Structure Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Close the medium findings of the diagnosis that don't need the maintainer, put tests under the densest logic, then split the largest files while those tests hold.

**Architecture:** Thirteen tasks, run in order, one commit or more each on `dev`. Behaviour fixes come first (each with a failing test), then the extractions the TV work will need (`episodes.ts`, `keys.ts`, `playerPrefs`), then pure file moves of `sync.rs`, `store.rs` and `commands.rs` with every test green before and after. No visual redesign.

**Tech Stack:** Rust 2024 (rusqlite, reqwest, wiremock, tokio), Svelte 5 + vitest, Kotlin (Media3), GitHub Actions, Maestro, Playwright.

**Spec:** `docs/superpowers/specs/2026-12-16-diagnostico-proxima-fase-design.md` (sections 4 and 7, phase 2). Phase 1 ledger findings feed task 1.

## Global Constraints

Same as phase 1 (`docs/superpowers/plans/2026-12-16-fase-1-fundacoes.md`, Global Constraints), in short:
- Work and push on `dev`; never `main`, tags, `set-version.mjs` or version edits.
- Before every commit: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `pnpm check`, `pnpm test:ui`, `node --test "scripts/*.test.mjs"`, `actionlint` when workflows change.
- Texts through `t("…")` in en, pt-BR, es, fr, de, same keys and placeholders.
- Needs Felipe: production migrations, site deploy, GitHub settings and secrets, signing keys, new artwork.
- Installed apps must keep updating (no change to updater key, APK certificate, identifiers, feed format).
- Moves are moves: a task that splits a file changes no behaviour and no public name used outside the crate.

## Review Focus

1. **A sync of a big account that brings nothing new** holds the store lock for a fraction of a second, not most of one (measured 0.4 s locally at 19,000 rows in release while applying zero rows). → Task 1 test `an_empty_pull_applies_quickly_on_a_big_store`.
2. **Offline, or every add-on failing**: search, sources and the add-on list say the network/add-ons failed, never "nothing found". → Task 4 tests.
3. **Settings opened and changed before the saved preferences finish loading**: nothing saved is overwritten by the empty starting value. → Task 4 test `prefs_wait_for_the_saved_ones`.
4. **Next episode** from the title page and from the player pick the same episode in every case (last of a season, specials season 0, kitsu ids). → Task 5 tests on `lib/episodes.ts`.
5. **A failed app start** (database unreadable) shows a message instead of closing silently at every launch. → Task 6.

---

### Task 1: Sync applies an empty pull quickly; continue watching has an index; finished progress is pruned

Spec 4.1 (medium) and the phase 1 measurement: a no-op `sync_once` at 19,000 library rows spent ~0.4 s applying nothing under the store lock.

**Files:** `crates/tutio-core/src/sync.rs`, `crates/tutio-core/src/store.rs` (migrations, `continue_watching`)

**Interfaces:**
- Produces: a store migration adding `CREATE INDEX progress_meta ON progress(profile_id, meta_id, updated_at)`; `Store::prune_finished_progress(&self) -> Result<usize>` deleting progress rows that are finished (≥ 92 %) **and** have a seen mark, recording tombstones so the server follows; called once per sync before the outbox.

- [ ] **Step 1: Write the failing tests** in `sync.rs` tests:
  - `an_empty_pull_applies_quickly_on_a_big_store`: a store with 19,000 library rows, all marked pushed; run the apply part of a sync with empty row lists (extract it as `fn apply_pull(&self, pull: &Pull, first_sync: bool) -> Result<ApplyResult>` if needed); assert it takes under 50 ms in a debug build.
  - `finished_and_seen_progress_is_pruned`: one finished+seen, one finished not seen, one half-watched; after `prune_finished_progress` only the first is gone and a tombstone exists for it.
- [ ] **Step 2:** Run → first FAIL (time), second FAIL (missing function). Profile the apply with `Instant` probes (not committed) to find the slow statement before changing anything.
- [ ] **Step 3:** Fix the cause found (expected: a statement scanning every row per call; use an index, a `WHERE` on dirty/changed rows, or skip work when the pull is empty); add the index migration; implement pruning; use `prepare_cached` for the per-row statements in `apply_*`.
- [ ] **Step 4:** `cargo test -p tutio-core` → PASS; rerun `a_push_near_the_cap_lands_quickly` and `account_and_sync_round_trip` on the local stack.
- [ ] **Step 5: Commit** `Core: an empty pull applies at once; continue watching indexed; finished progress pruned`.

### Task 2: Offline tests for the network half of sync

Spec 4.1 (low): paging, cursors, partial push failure and `sync_once` branches only had live tests.

**Files:** `crates/tutio-core/tests/sync_offline.rs` (new)

- [ ] **Step 1: Write the tests** against a `wiremock` server that answers like PostgREST (`/auth/v1/token`, `/rest/v1/<table>` GET with `synced_at`/key filters, POST upsert):
  - `pull_pages_until_a_short_page`: 1,200 rows served 500 at a time by keyset; all 1,200 applied; the cursor ends at the last row's `synced_at`.
  - `a_rejected_table_does_not_stop_the_others`: POST `/rest/v1/library` answers 400 `row limit reached for library`; profiles and progress are still marked pushed; `push_error` carries the message; library rows stay dirty.
  - `cursors_never_move_back`: a pull that returns rows older than the stored cursor leaves the cursor where it was.
- [ ] **Step 2:** Run; any failure here is a real bug: fix it in `sync.rs` with the test as the proof.
- [ ] **Step 3: Commit** `Core: offline tests for sync paging, cursors and partial pushes`.

### Task 3: Typed command map in the UI

Spec 4.3 (medium): 58 command names as loose strings, types mirrored by hand, already drifting.

**Files:** `packages/ui/src/lib/api.ts`, `packages/ui/src/lib/types.ts`, `packages/ui/src/lib/mock.ts`

**Interfaces:**
- Produces: `type Commands = { [name: string]: { args: …; ret: … } }` listing every command registered in `crates/tutio-shell/src/lib.rs` and the two apps' `Platform` commands; `invoke<K extends keyof Commands>(cmd: K, args: Commands[K]["args"]): Promise<Commands[K]["ret"]>`; the mock is typed `{ [K in keyof Commands]: (args) => ret }` so a missing command fails `pnpm check`.
- Add the fields the Rust side already sends and the TS lacks (`proxyHeaders`, `trailerStreams`, `configurationRequired`), checking each against `crates/tutio-core/src/types.rs`.

- [ ] **Step 1:** Add a vitest `every_registered_command_is_typed`: read `crates/tutio-shell/src/lib.rs` and the apps' `lib.rs` as text, collect `commands::<name>` entries, assert each is a key of a runtime list exported next to `Commands`.
- [ ] **Step 2:** Run → FAIL listing the missing ones.
- [ ] **Step 3:** Implement; fix every `pnpm check` error the typing surfaces (each is a real drift).
- [ ] **Step 4:** `pnpm check`, `pnpm test:ui` → PASS.
- [ ] **Step 5: Commit** `UI: one typed map of the backend's commands; the mock must cover all of them`.

### Task 4: Interface messages and races

Spec 4.3 (medium/low).

**Files:** `packages/ui/src/routes/search/+page.svelte`, `routes/detail/[type]/[id]/+page.svelte`, `routes/settings/+page.svelte`, `lib/i18n/index.svelte.ts`, `lib/api.ts`, `components/Hero.svelte`, `routes/library/+page.svelte`, `routes/+layout.svelte`, `lib/i18n/*.ts`

- [ ] **Step 1: Write the failing tests** (vitest; extract the decision into a pure function where the page holds it):
  - `search_says_when_every_addon_failed`: `searchOutcome(results)` with every result an error → `"failed"`, with some empty and none failed → `"empty"`.
  - `sources_say_when_every_addon_failed`: same for the title page's source list (no "no add-on has sources" when all errored).
  - `prefs_wait_for_the_saved_ones`: the settings store refuses to save before `load()` resolved (returns without calling `api.savePlayerPrefs`).
  - `dates_from_addons_keep_their_day`: `formatDate("2011-04-17T00:00:00.000Z", {day:"numeric"})` in `America/Sao_Paulo` (`process.env.TZ`) gives 17.
  - `cached_forgets_old_entries`: `cached()` holds at most 200 entries and drops expired ones.
- [ ] **Step 2:** Run → FAIL.
- [ ] **Step 3:** Implement; new texts (e.g. `search.failed`) in all five languages. Also: genre labels through `genreLabel` in `Hero` and the title page; `library` sorts with the app's locale; the view transition and `scrollIntoView` respect reduced motion.
- [ ] **Step 4:** `pnpm check`, `pnpm test:ui`, `node --test "scripts/*.test.mjs"` → PASS.
- [ ] **Step 5: Commit** `UI: failures aren't "nothing found"; settings wait for saved prefs; add-on dates keep their day`.

### Task 5: One next-episode rule and one place for player preferences

Spec 4.3 (structure): next-episode logic duplicated in the title page and the player; player prefs loaded in three places; the player's key handling is needed by the TV work.

**Files:** create `packages/ui/src/lib/episodes.ts` + test, `packages/ui/src/lib/player/keys.ts` + test, `packages/ui/src/lib/playerPrefs.svelte.ts`; modify `routes/player/+page.svelte`, `routes/detail/[type]/[id]/+page.svelte`, `routes/settings/+page.svelte`, `lib/playback.svelte.ts`

**Interfaces:**
- `episodes.ts`: `sortEpisodes(videos: Video[]): Video[]`, `nextEpisode(videos: Video[], currentId: string): Video | undefined`, `FINISHED = 0.92`.
- `keys.ts`: `playerKeyAction(e: {key: string; code: string; shiftKey: boolean; ctrlKey: boolean}, ctx: {controlsVisible: boolean; menuOpen: boolean}): PlayerAction | null` where `PlayerAction` is a tagged union (`{kind:"seek", by:number}`, `{kind:"volume", by:number}`, `{kind:"toggle"}`, `{kind:"fullscreen"}`, `{kind:"mute"}`, `{kind:"back"}`, `{kind:"jump", fraction:number}`, `{kind:"nextEpisode"}`). Today's behaviour, moved, with one change: Space only toggles playback when focus isn't on a button.
- `playerPrefs.svelte.ts`: `playerPrefs` state with `load(): Promise<void>` and `save(patch: Partial<PlayerPrefs>): Promise<void>` (no save before load).

- [ ] **Step 1: Tests first:** `next_episode_crosses_seasons`, `specials_come_last`, `last_episode_has_no_next`; key table tests for each action the player handles today (read `player/+page.svelte` `onKey` and turn each branch into one assertion).
- [ ] **Step 2:** Run → FAIL (modules missing).
- [ ] **Step 3:** Move the logic; the pages call the modules.
- [ ] **Step 4:** `pnpm check`, `pnpm test:ui` → PASS; `pnpm ui:dev` with `?seed`, open a series, play, use the keys.
- [ ] **Step 5: Commit** `UI: one next-episode rule, player keys and preferences in their own modules`.

### Task 6: Shell and app robustness

Spec 4.2 and "Left as they are".

**Files:** `crates/tutio-shell/src/lib.rs`, `crates/tutio-shell/src/commands.rs`, `crates/tutio-core/src/sync.rs` (`apply_addons`), `apps/android/src-tauri/src/lib.rs` or the shell's sync loop, `PlayerPlugin.kt`

- [ ] **Step 1: Failing tests:**
  - `only_the_owner_renames_the_main_profile` (shell guard as a pure function `may_edit_profile(active_is_owner, target_is_owner) -> bool`).
  - `a_language_in_a_title_is_not_a_dub`: `dubbed_hint("French Kiss 1995 1080p")` is false; `"Movie DUAL Audio French Dub"` still true.
  - `synced_addon_urls_are_normalised`: `apply_addons` with `https://x/manifest.json/` and `https://x` gives one key, the normalised one.
- [ ] **Step 2:** Run → FAIL.
- [ ] **Step 3:** Implement. Also, without tests (platform code), verified by building: a start failure in `AppState::init` shows a native message box (desktop: `rfd`-free Win32 `MessageBoxW` through `windows-sys` if already in the tree, else `tauri-plugin-dialog` only if already a dependency; otherwise log and show the error page in the webview) instead of `expect`; Android pauses the 120 s sync loop while the activity is stopped; the Kotlin ticker stops while paused.
- [ ] **Step 4:** `cargo test --workspace`; Android clippy; emulator check of the player (pause → no events).
- [ ] **Step 5: Commit** per area.

### Task 7: Torrent engine edges

Spec 4.1 "Left as they are", 4.5 disk rule.

**Files:** `crates/tutio-stream/src/lib.rs`, `crates/tutio-shell/src/state.rs`, `apps/desktop/src-tauri/src/updater.rs`

- [ ] **Step 1: Failing tests** in `tutio-stream`:
  - `open_while_closing_keeps_the_new_holder` (simulate with the holder map: a close that started before an open of the same hash doesn't remove the reopened one).
  - `small_disks_can_stream_big_files`: `fits_on_disk(free, size)` accepts a 20 GB file with 6 GB free (streaming keeps a window, not the whole file); refuses below a floor (e.g. free < 1 GB).
- [ ] **Step 2:** Run → FAIL.
- [ ] **Step 3:** Implement: reserve the holder under the same lock before `prepare`; a `closing` set per hash; disk rule from the cache window size. Engine restartable: the shell keeps the engine behind something that can be re-created after `shutdown()` (the updater's failed-install path re-creates it).
- [ ] **Step 4:** `cargo test -p tutio-stream -p tutio-shell`.
- [ ] **Step 5: Commit** `Torrents: reopen during close keeps the stream; small disks can stream; engine restarts after a failed install`.

### Task 8: Accessibility

Spec 4.3 (medium).

**Files:** `components/ProfileGate.svelte`, `components/Welcome.svelte`, `components/UpdateDialog.svelte`, `components/TitleBar.svelte`, `routes/player/+page.svelte`, `lib/i18n/*` (plurals), `components/Seekbar.svelte`

- [ ] **Step 1: Failing tests:** `plural_uses_the_language_rules`: `tn("discover.end", 1)` → singular in each language, `tn(…, 2)` → plural (new `tn(key, count, vars?)` reading `key.one`/`key.other`).
- [ ] **Step 2:** Implement `tn`; replace the "(s)" strings and "1 titles".
- [ ] **Step 3:** Dialogs: native `<dialog>` with `showModal()` (focus trap and Esc for free) or `inert` on the rest; initial focus on the first control; focus returns to the opener. TitleBar menu: arrows, Home/End, Esc returns focus. Player menus: `aria-expanded` on audio and subtitles; Esc returns focus to the button. Seekbar reachable by Tab with arrow keys.
- [ ] **Step 4:** `pnpm check`, `pnpm test:ui`; keyboard-only walk-through in `pnpm ui:dev`.
- [ ] **Step 5: Commit** `UI: dialogs keep focus, menus work by keyboard, plurals follow each language`.

### Task 9: Third-party notices

Spec 4.4 (high, licence).

**Files:** `scripts/third-party-notices.mjs` (new), `THIRD_PARTY_NOTICES.md` (generated, committed), `apps/desktop/src-tauri/tauri.conf.json` (bundle resources), Android assets, `routes/settings/+page.svelte` (About: a link that opens the notices), `scripts/fetch-libmpv.ps1` (keep the archive's licence files)

- [ ] **Step 1: Test** `scripts/third-party-notices.test.mjs`: the generated file lists every crate in `Cargo.lock` and every npm package in the UI's production dependencies, each with a licence; includes the libmpv/FFmpeg LGPL text reference and Media3/ffmpeg decoder.
- [ ] **Step 2:** Implement the generator from `cargo metadata --format-version 1` and `pnpm licenses list --json --prod`; ship the file with both apps; About shows it.
- [ ] **Step 3:** CI `tooling` job regenerates and fails on a diff.
- [ ] **Step 4: Commit** `Licences: third-party notices shipped with both apps and shown in Settings`.

### Task 10: Android build hygiene and measurements in CI

Spec 4.2, 4.4 (measurement).

**Files:** `.github/actions/android-apk/action.yml`, `.github/workflows/ci.yml`, `.github/workflows/release.yml`, `scripts/android-measure.ps1`, `scripts/size-gate.mjs` + test

- [ ] **Step 1: Test** `size_gate_fails_over_the_limit`: `checkSize(file, limitBytes)` passes under, fails over with a message naming both sizes.
- [ ] **Step 2:** Implement; CI fails when the APK > 25 MB or the installer > 45 MB.
- [ ] **Step 3:** Pin the NDK version in the action (the one the runner image has today, read from `ls $ANDROID_HOME/ndk`); `zipalign -c -P 16 -v 4` on the APK in CI.
- [ ] **Step 4:** `android-measure.ps1` reads `startup stage=home ms=` from logcat for the interactive-home time.
- [ ] **Step 5: Commit** `CI: APK and installer size gates, 16 KB alignment check, pinned NDK; measure the interactive home`.

### Task 11: Docs, site text and project files

Spec 4.4 (docs drift, hygiene).

**Files:** `README.md`, `README.pt-BR.md`, `site/build.mjs`, `site/public/_headers`, `SECURITY.md` (new), `docs/releasing.md`, `.github/pull_request_template.md`, `.github/workflows/release.yml` (notes), `supabase/config.jsonc` (`otp_expiry`)

- [ ] README: Windows **and** Android in the tagline, badges and roadmap; RAM figure as measured (desktop) with the phone target; "no analytics" scoped to the app.
- [ ] Site: FAQ says Android ships; HSTS header; script hash in CSP instead of `'unsafe-inline'` if the inline script stays.
- [ ] `SECURITY.md`: how to report privately (GitHub private reporting once Felipe turns it on; the contact address on tutio.online otherwise).
- [ ] `docs/releasing.md`: "If a release goes out broken" (roll forward: revert on `dev`, merge, new version; marking an older release Latest only affects new installs).
- [ ] PR template: `site`, `supabase`, CI in "Where".
- [ ] Release notes list the commits since the app's previous release (`git log --oneline <previous>..HEAD -- <app paths>`).
- [ ] `otp_expiry` 900 in `supabase/config.jsonc` (production gets it with Felipe's `config push`).
- [ ] Verify: `node site/build.mjs`, `actionlint`, `node --test "scripts/*.test.mjs"`; commit `Docs: Android in the README and site, security policy, rollback, release notes`.

### Task 12: Split the largest Rust files (moves only)

Spec 4.1/4.2 structure.

- [ ] `sync.rs` → `sync/{mod, wire, outbox, apply, account, auth, rest}.rs` at the seams in spec 4.1; tests move with their code.
- [ ] `store.rs` → `store/{mod, migrations, model, profiles, addons, library, progress, watched, backup, settings, cache}.rs`.
- [ ] `commands.rs` → `commands/{mod, addons, browse, app, profiles, library, settings, backup, playback/{prefs, play, subtitles, guards}, sync}.rs`; `generate_handler!` uses full paths.
- [ ] After each file: `cargo test --workspace`, clippy, Android clippy → same test count as before. One commit per file: `Core: split sync.rs by responsibility (no behaviour change)` etc.

### Task 13: Smoke flows

Spec 7 (phase 2 item 5).

**Files:** `apps/android/maestro/smoke.yaml` (new), `packages/ui/e2e/smoke.spec.ts` + Playwright config (dev dependency), CI `ui` job

- [ ] Playwright against `pnpm ui:dev` with the mock (`?seed`): home loads with rows, open a title, the sources list shows, open Settings and change a subtitle size; runs in CI.
- [ ] Maestro (local, not CI): launch → profile gate → home → title → Play reaches the player screen; documented in `apps/android/README.md`.
- [ ] Commit `Tests: smoke flows for the interface (CI) and the Android app (Maestro)`.

---

## After the last task

- Mark the findings fixed in the spec, with commits.
- Run the final review of the phase (fresh reviewer over the whole range).
- Phase 3 (TV) starts with its own design document.
