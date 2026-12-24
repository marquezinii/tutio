# Streaming reliability round Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Recover from mid-film stalls, add Android subtitles without rebuilding video, select real PT-BR audio tracks, make sync timely and honest, and simplify first-launch copy.

**Architecture:** Small pure policies with tests drive the existing player and sync flows. Android keeps its video `MediaSource` alive while a small composite owns side-loaded subtitle sources. Shared Rust audio-language rules are adapted by Media3 and the shared player page; no new services, remote migrations or preference sync.

**Tech Stack:** Svelte 5 + Vitest, Rust/tutio-core, Tauri, Kotlin + Media3 1.9.4/JUnit.

**Spec:** `docs/superpowers/specs/2026-12-23-dores-streaming-confiabilidade-design.md`

## Global Constraints

- Branch `reliability-and-ptbr`, from `origin/dev` `2d7c727`; do not touch the uncommitted work in `C:\Projects\Tutio`.
- Code/comments/docs/commit messages in English except product rules and UI translations; no new dependencies, services, analytics, TV or deploys.
- A person’s explicit track choice always wins. PT-BR is not inferred from `und` or generic `pt`.
- Buffer watchdog: exactly 30 continuous seconds of reported buffering after the first picture, only while playback is wanted and visible; no hedged starts.
- Delays stay per-file and reset per source. Do not change the ranking weights or the sync protocol.
- Limit broad test suites/builds to 4 workers; no lingering servers or build processes. Tests requiring real devices are reported separately, never claimed from unit tests.
- Every product behavior changed updates `docs/product/jornadas-regras-estados.md` in the same commit; new command fields use `node scripts/command-types.mjs`, never manual edits of generated code.
- Commit trailer `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`; final push is the branch only, no PR and no merge.

## Review Focus

- A timer or `track-list` from an old source must not change the new source. Tests: Tasks 1 and 4 cover attempt invalidation.
- Pause, seek, background/PiP and phone calls must not trigger fallback. Tests: Tasks 1 and 6 cover the pause/background path.
- A side-loaded subtitle must not reset time, play state, manual track or buffer; tests: Task 3's Media3 composite test and Task 6's mock checks.
- An explicit manual English audio selection must survive new track metadata; tests: Tasks 4 and 5.
- A pull can succeed while a push/tombstone/account setting remains local; tests: Task 2 covers the status and all pending classes.
- Repeated foreground/online events must not launch duplicate cycles; tests: Tasks 2 and 6 cover wake edge/coalescing.

---

### Task 1: Mid-playback stall recovery

**Files:**
- Create: `packages/ui/src/lib/player/stall.ts`, `packages/ui/src/lib/player/stall.test.ts`
- Modify: `packages/ui/src/routes/player/+page.svelte`, `packages/ui/src/lib/i18n/{en,pt-BR,es,fr,de}.ts`
- Modify: `docs/product/jornadas-regras-estados.md`

**Interfaces:**
- Produces: `class StallWatch { buffering(attempt: number): void; recovered(): void; pause(): void; visible(on: boolean): void; dispose(): void }`, with callback `onStall(attempt: number)`, `STALL_AFTER_MS = 30_000`.
- Player supplies the same `attempt` used by `next()`/`failed()`; callbacks ignore stale attempts.

- [ ] **Step 1: Write failing timer tests**
  Cover: first buffering starts one timer; 29_999 ms no call; 30_000 one call; subsequent buffering events don't add timers; `recovered()` before timeout cancels; `pause()` and `visible(false)` cancel and `visible(true)` alone does not stall; `dispose()` cancels; timer for attempt 1 cannot invoke after attempt 2 is reported. Include a recovery-then-new-buffer cycle which is allowed on the same source.

- [ ] **Step 2: Run tests red**
  Run `pnpm --filter @tutio/ui exec vitest run src/lib/player/stall.test.ts --maxWorkers=1`; expect missing module.

- [ ] **Step 3: Implement and integrate the watchdog**
  Keep timer ownership in `StallWatch`; it does not touch playback state. In the page, create it with `onStall = (mine) => { if (mine === attempt && gotPicture && !paused && !exiting && !ending) failed(t("player.stalled")); }`. Call `buffering(attempt)` only for `paused-for-cache === true` with first picture, and `recovered()` for false, every new source, pause, seek, end, failure and exit. Wire page visibility through `visible()`; PiP stays visible for playback. Do not modify first-frame watchdogs.

- [ ] **Step 4: Verify tests and i18n**
  Run the test above and `node --test scripts/i18n.test.mjs`; expect PASS. New copy says the connection stopped and another source is being tried, in all five languages.

- [ ] **Step 5: Commit**
  `git add` only Task 1 files; commit `fix: recover when a playing source stalls` with required trailer.

### Task 2: Honest pending sync and foreground wake-up

**Files:**
- Modify: `crates/tutio-core/src/sync/account.rs`, `crates/tutio-core/src/sync/device.rs`
- Modify: `crates/tutio-shell/src/commands/sync.rs`, `crates/tutio-shell/src/lib.rs`
- Modify: `crates/tutio-web/src/account.rs`, `packages/ui/src/lib/web.svelte.ts`
- Modify: `packages/ui/src/lib/types.ts`, `packages/ui/src/lib/mock.ts`, `packages/ui/src/lib/components/SyncSection.svelte`, all five i18n files
- Modify: `docs/product/jornadas-regras-estados.md`

**Interfaces:**
- `Store::has_unsent() -> Result<bool>` includes dirty rows, tombstones and `account.*` settings only.
- `SyncInfo.pending: boolean`; shell/web `SyncWake::wake(foreground: bool) -> bool` returns true only on false→true transitions (start in background, or initial state explicitly set).
- `SyncStatus.succeeded()` remains the pull-success update; a `push_error` is recorded after it and stays visible.

- [ ] **Step 1: Write failing core and shell tests**
  Core: empty after `mark_pushed`; separately dirty tombstone and `account.owner` make `has_unsent` true; `player`, `sync.session`, local settings do not. Device: a pull success followed by `push_error` leaves `status.error` visible after existing `succeeded()`/`failed()` sequence. `SyncWake` tests first foreground, repeat foreground, false→true once, background does not wake.

- [ ] **Step 2: Run tests red**
  Run `cargo test -p tutio-core has_unsent -- --nocapture` and relevant device tests; expect current missing tombstone/account setting coverage to fail.

- [ ] **Step 3: Implement pending status and serial wake-ups**
  Extend `has_unsent` with early-return SQL checks and include tombstones. Add `pending` to both SyncInfo shapes via `has_unsent().unwrap_or(true)` (unknown is not claimed synced). Add `SyncWake` and call `run_sync` on transition in the shell loop and web `visibilitychange`; retain 2-minute cadence, foreground restriction and existing cycle mutex. Web removes online/visibility listeners in `stopBackgroundSync`.

- [ ] **Step 4: Expose pending state and regenerate contract**
  Settings text: `sync.pending` = “Some changes haven't reached your account yet.” Pending wins over lastSync display but not over `needsSignIn`/explicit error. Mock has `pending` too. Run `node scripts/command-types.mjs`; generated output only through this script.

- [ ] **Step 5: Verify**
  Run `cargo test -p tutio-core sync:: -- --nocapture`, `cargo test -p tutio-shell sync_wake -- --nocapture`, `cargo test -p tutio-web sync -- --nocapture`, `pnpm check`, i18n test. Expect PASS; then commit `fix: surface and send pending sync changes` with trailer.

### Task 3: Add Android subtitles without replacing the video source

**Files:**
- Create: `apps/android/.../SideSubtitleMediaSource.kt` and corresponding JVM test
- Modify: `apps/android/.../PlayerPlugin.kt`
- Modify: `docs/architecture.md`, `docs/product/jornadas-regras-estados.md`

**Interfaces:**
- `SideSubtitleMediaSource : CompositeMediaSource<Int>` keeps the primary source created by `DefaultMediaSourceFactory`; `addSubtitles(List<MediaItem.SubtitleConfiguration>)` prepares only added subtitle sources and refreshes the composite timeline.
- `PlayerPlugin.prepare()` sets a single composite source once. Late subtitle batches do not call `prepare()`, `setMediaSource()` or `rebuildSource()`.

- [ ] **Step 1: Inspect the Media3 1.9.4 sources and write failing composite tests**
  Use `MergingMediaSource`, `CompositeMediaSource`, `ProgressiveMediaSource`, `SingleSampleMediaSource` behavior from the spec. Test with fake `MediaSource`s: adding a subtitle preserves the primary instance and position/play state at plugin boundary, adds only a new subtitle child, refreshes once, and never invokes video `releaseSource`/`prepare`. Include an empty initial list and two batches. If fake timeline construction requires Robolectric, do not add a dependency: keep pure state/policy JVM tests plus Android compilation and an explicit instrumentation limitation.

- [ ] **Step 2: Run the JVM test red**
  From PowerShell after `. C:\Tools\env.ps1`, run `.\gradlew.bat :app:testUniversalDebugUnitTest --tests '*SideSubtitle*'` in the Android Gradle directory; expect missing class/failing behavior.

- [ ] **Step 3: Implement the composite and integrate it**
  Build subtitle sources with the same format/language/label/mime mapping as `DefaultMediaSourceFactory` 1.9.4. Keep child timeline handling and period ids consistent; create periods from the primary and added subtitle children only. Never replace the primary on `addSubtitles`. Preserve the HTTP/file subtitle security resolver and current grouping of 400 ms. `rebuildSource()` remains only for genuine audio pipeline changes.

- [ ] **Step 4: Verify Android and record actual limits**
  Run the JVM tests and `gradlew :app:compileUniversalDebugKotlin` (or the existing matching task). If no emulator is available, do not claim visual/buffer proof; record that limitation in the final report. Commit `fix: add android subtitles without reopening video` with trailer.

### Task 4: Prefer real Brazilian audio without overriding the viewer

**Files:**
- Create: `crates/tutio-core/src/audio_tracks.rs`
- Modify: `crates/tutio-core/src/lib.rs`, `packages/ui/src/lib/player/audio.ts`, `audio.test.ts`, `packages/ui/src/routes/player/+page.svelte`, `apps/android/.../PlayerPlugin.kt`, `Rules.kt` and JVM tests
- Modify: `packages/ui/src/lib/mockPlayer.ts`, settings page + five i18n files
- Modify: `docs/product/jornadas-regras-estados.md`

**Interfaces:**
- Rust: `AudioTrack { language: Option<String>, label: Option<String> }`; `preferred_audio_language(preferences: &str, tracks: &[AudioTrack]) -> Option<String>` returns exact track language for best match (pt-BR/pob > pt/por/pt-PT > other preferences, deterministic original order).
- UI: equivalent `bestAudioTrack(prefs: string, tracks: Track[]) -> Track | null` and `rememberAudioChoice(tracks: Track[], chosenId: number) -> AudioPreference | null`.
- Kotlin `MediaRules.preferredAudioLanguage(preferences: String, tracks: List<AudioTrack>) -> String?` follows the same core table; no independent scoring.

- [ ] **Step 1: Write failing cross-layer policy tests**
  Cover `pt-BR,pob,pt,por,en`: Brazilian label/code beats generic Portuguese; `pt-PT` is not Brazilian; unknown language never guessed Brazilian; explicit manual English stays English; stable tie order. UI test: first track-list may auto-apply once, second track-list does not overwrite a later manual choice; new file can apply preference once again. Android equivalent verifies per-file application flag.

- [ ] **Step 2: Run Rust/UI/JVM tests red**
  Run `cargo test -p tutio-core audio_tracks`, Vitest for audio.ts, and the JVM suite; expect missing or wrong selection.

- [ ] **Step 3: Implement selection and per-file memory**
  Implement the small Rust rule and matching thin adapters (no network/database in it). Player page reads `player` settings once and applies `aid` only if a preferred track isn't selected and auto selection is still allowed for this attempt; manual `selectTrack("aid")` locks automatic changes until next source, remembering language+label not numeric id. Media3 applies one `TrackSelectionOverride` after tracks arrive, resets that allowance on open, and never clears audio overrides on every `onTracksChanged`.

- [ ] **Step 4: Make the mock and explanatory copy useful**
  Mock exposes English, `por`, `pt-BR` tracks and emits late track changes. Setting hint gives `pt-BR,pob,pt,por,en` and says the app selects identified Brazilian audio and can be changed in the player. Browser limitation text is shown only where audio-track controls are absent, not a fake list.

- [ ] **Step 5: Verify and commit**
  Run the three policy suites, `pnpm check`, i18n and JVM tests; commit `feat: prefer brazilian audio tracks` with trailer.

### Task 5: Regression and mock playback tests

**Files:**
- Modify: `packages/ui/e2e/player-fixes.spec.ts`, `packages/ui/e2e/smoke.spec.ts`, `packages/ui/src/lib/mockPlayer.ts`
- Modify: `packages/ui/src/lib/webPlayer.ts` only if a test proves delayed cue shifts accumulate

**Interfaces:**
- Mock query `?stall` or `tutioMock.stall()` emits `paused-for-cache=true` and freezes time without ending the file; `resume()` clears it.
- Mock `tutioMock.tracks()` emits late track-list; mock records `prepare` count and last `time-pos` for assertions without leaking source URLs.

- [ ] **Step 1: Add failing e2e regressions**
  Start with mock time acceleration or fake timers: first source stalls, no fallback at 29.9 s, next source at 30 s and resume point preserved; paused video never falls back. Late track-list leaves chosen audio alone and doesn't reset time. Subtitle delay applied twice and late tracks still result in the exact original+delay times, never doubled.

- [ ] **Step 2: Run focused e2e red**
  After `. C:\Tools\env.ps1`, run `pnpm --filter @tutio/ui exec playwright test e2e/player-fixes.spec.ts --workers=1`; expect stall path missing / audio regression.

- [ ] **Step 3: Implement only demonstrated remaining fixes**
  Keep the mock deterministic and accessible through the same `tutioMock` test API. Fix actual timing/selection defects, not the test to hide them. For web cues, retain original cue times as now and add track-load coverage before changing production code.

- [ ] **Step 4: Verify**
  Rerun focused e2e and full UI unit tests with at most 4 workers; commit `test: cover playback recovery regressions` with trailer.

### Task 6: Simplify onboarding and finish validation

**Files:**
- Modify: five i18n files, `packages/ui/e2e/smoke.spec.ts` if text selectors need updating
- Modify: `docs/product/jornadas-regras-estados.md`, `docs/autopick.md` (mid-film limitation and 30 s watchdog), `docs/architecture.md` (remove resolved debt)
- Modify: `CHANGELOG.md` with Unreleased concise user-facing entries

**Interfaces:** Same onboarding steps and sync protocol; copy only.

- [ ] **Step 1: Apply the approved copy**
  Step 1 title “Traga o que você já usa”, short add-on explanation and optional action; family title “Continue em outros aparelhos”; preserve the no-content notice and every action. Use equivalent concise texts in all languages. No new mandatory steps.

- [ ] **Step 2: Run i18n and onboarding smoke tests**
  Run `node --test scripts/i18n.test.mjs` and `pnpm --filter @tutio/ui exec playwright test e2e/smoke.spec.ts --workers=1`; expect PASS, including skip and existing-account paths.

- [ ] **Step 3: Run all required checks**
  `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `pnpm check`, `pnpm test:ui` with max 4 workers, `node --test scripts/architecture.test.mjs`, `node --test "scripts/*.test.mjs"`, `node --test scripts/i18n.test.mjs`, `pnpm --filter @tutio/ui e2e -- --workers=1`, Android JVM tests. Run `cargo test -p tutio-core --test autopick_eval -- --nocapture` only if ranking code changed (expected: no ranking change). Sync live test is required because sync changes: start local Supabase, collect its env values without logging secrets and run `cargo test -p tutio-core --test live_sync -- --ignored`; do not deploy.

- [ ] **Step 4: Independent review and response hygiene**
  Review the full diff for stale timers, track-selection precedence, primary-source lifetime, pending sync and accidental scope. Run `git diff --check`, `gitleaks git --redact .`, verify no generated target/node_modules artifacts are staged. Update docs and commit `docs: describe the reliability round` plus `chore: simplify first-launch guidance` as appropriate with required trailer.

- [ ] **Step 5: Push only this branch**
  Confirm `git status --short --branch`, last commits and that `main`/`dev` weren't moved. `git push -u origin reliability-and-ptbr`; no PR, no deploy, no merge. Final response lists tested vs untested (real phone/emulator and live-sync status).
