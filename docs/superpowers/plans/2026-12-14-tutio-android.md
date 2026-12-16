# Tutio Android Implementation Plan

> **Status (2026-12-16): done, kept as history.** The Android app shipped, but not with this plan's
> layout: there is no `apps/tutio`. Windows lives in `apps/desktop`, Android in `apps/android`, and the
> commands both share in `crates/tutio-shell`. The checkboxes below were never ticked. Do not execute
> this plan; the current one is `docs/superpowers/plans/2026-12-16-fase-1-fundacoes.md`.

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Ship Tutio as a signed arm64 APK for Android phones, built from the same Tauri app as Windows, with shared sync and a free self-updating distribution.

**Architecture:** One Tauri 2 project (`apps/tutio`) targets Windows and Android. The Svelte UI and Rust commands are shared; desktop-only pieces (libmpv, tauri-plugin-updater, title bar) sit behind `cfg(desktop)` and their Android counterparts behind `cfg(target_os = "android")`. Video on Android is a Media3 `SurfaceView` behind a transparent WebView, driven through the same mpv-style vocabulary (`set_property`, `command`, `get_property`, `player` events) the player page already speaks, so source fallback, next episode, subtitles and progress keep working unchanged.

**Tech Stack:** Tauri 2 (Android), Rust 2024, Svelte 5, Kotlin, AndroidX Media3 (ExoPlayer) + `org.jellyfin.media3:media3-ffmpeg-decoder`, Gradle, GitHub Actions.

**Spec:** `docs/superpowers/specs/2026-12-14-tutio-android-design.md`

## Global Constraints

- minSdk 24 (Android 7). ABI: `arm64-v8a` only for release (emulator debug builds may add `x86_64`).
- Android identifier `app.tutio.android`; Windows identifier stays `app.tutio.desktop`; crate name stays `tutio-desktop`.
- Version stays `1.<build>.<year>` from `scripts/set-version.mjs`; Android `versionCode` = `<build>`.
- APK ≤ 25 MB; home RAM ≤ 150 MB; cold start ≤ 1.5 s on a mid-range phone.
- No change to the Supabase schema. Only `account.*` settings sync (already true).
- Stream links never leave the device.
- Windows behaviour must not change; `cargo test --workspace`, `pnpm check`, `pnpm build` and the Windows clippy job stay green after every task.
- Tools go to `C:\Tools` (portable, via `toolbox.json` + `scripts\install-tools.ps1` + `scripts\rebuild-bin.ps1`), never a system installer.
- Creating GitHub secrets needs Felipe's explicit approval.

## Review Focus

1. Player opened, then the app sent to background (home button) and reopened: video surface must come back without a black screen, and progress must have been saved. → test in Task 5, step "lifecycle".
2. A link that fails mid-play on Android (HTTP 403/404, unsupported codec): the player must emit `endFile` with an error so automatic mode moves to the next source, never hang on a spinner. → test in Task 5 (`translate_error_event`).
3. Update feed unreachable, malformed, or the downloaded APK hash differs: no crash, no install, the app keeps working and retries in 24 h. → tests in Task 8.
4. Hardware back button: inside the player it leaves the player (saving progress); on a sub-page it goes back; on home it exits. Never kills playback without saving. → Task 6.
5. Phone rotated during playback and notch/gesture-bar devices: controls stay inside safe areas, video keeps aspect ratio. → Task 6 visual check.

---

### Task 1: Rename `apps/desktop` → `apps/tutio`

**Files:** move the folder; modify `.claude/launch.json`, `.github/workflows/ci.yml`, `.github/workflows/release.yml`, `Cargo.toml`, `README.md`, `README.pt-BR.md`, `scripts/fetch-libmpv.ps1`, `scripts/installer-art.py`, `scripts/set-version.mjs`, `site/src/style.css`. Do **not** touch `docs/superpowers/specs/2026-12-06-*` (history) or crate/package names.

- [ ] `git mv apps/desktop apps/tutio`, then replace every `apps/desktop` path in the files above.
- [ ] Verify: `rg "apps/desktop" -g '!docs/**' -g '!target/**'` returns nothing.
- [ ] Verify: in `apps/tutio`, `pnpm install --frozen-lockfile && pnpm check && pnpm build` pass; `cargo clippy -p tutio-desktop --all-targets -- -D warnings` and `cargo test --workspace` pass.
- [ ] Commit: `Rename apps/desktop to apps/tutio (it now builds Android too)`.

### Task 2: Android toolchain in `C:\Tools`

**Files (C:\Tools repo):** `toolbox.json`, `scripts\install-tools.ps1`, `env.ps1`, `env.sh`, `README.md`.

- [ ] Add portable entries: Temurin JDK 21 (`sdk\jdk21`), Android SDK (`sdk\android`: cmdline-tools latest, `platform-tools`, `platforms;android-36`, `build-tools;36.0.0`, `ndk;<latest stable>`, `emulator`, `system-images;android-36;google_apis;x86_64`).
- [ ] `env.ps1`/`env.sh`: set `ANDROID_HOME`, `ANDROID_SDK_ROOT`, `NDK_HOME` and `JAVA_HOME` (JDK 21); add `platform-tools` and `emulator` to PATH.
- [ ] `rustup target add aarch64-linux-android x86_64-linux-android`.
- [ ] Verify: `. C:\Tools\env.ps1; java -version` prints 21; `adb version` and `sdkmanager --list_installed` work.
- [ ] Commit in `C:\Tools`.

### Task 3: Android target boots to the home screen

**Files:**
- Create: `apps/tutio/src-tauri/tauri.android.conf.json`, `apps/tutio/src-tauri/capabilities/mobile.json`, `apps/tutio/src-tauri/gen/android/**` (generated, committed minus build outputs).
- Modify: `apps/tutio/src-tauri/Cargo.toml` (desktop-only deps under `[target.'cfg(not(any(target_os = "android", target_os = "ios")))'.dependencies]`: `tutio-player`, `tauri-plugin-updater`), `src/lib.rs`, `src/state.rs`, `src/commands.rs` (cfg-gate libmpv, updater, window-only code), `capabilities/default.json` (`"platforms": ["windows","linux","macOS"]`), `scripts/set-version.mjs` (also writes `bundle.android.versionCode`).

**Interfaces — Produces:** `tauri.android.conf.json` = `{ "identifier": "app.tutio.android", "bundle": { "android": { "minSdkVersion": 24, "versionCode": <build> } } }`; `set-version.mjs` keeps it in sync.

- [ ] Run `pnpm tauri android init` in `apps/tutio`.
- [ ] Gate desktop-only code until `cargo check -p tutio-desktop --target aarch64-linux-android` compiles (desktop `player`/update commands return `Err("unsupported_platform")` on Android for now).
- [ ] Unit test in `scripts/set-version.mjs` style: run `node scripts/set-version.mjs 1.1016000.2026` → `tauri.android.conf.json` has `versionCode: 1016000`; restore the real version afterwards.
- [ ] Verify: `pnpm tauri android dev` on the emulator shows profile gate → home with catalogs; screenshot.
- [ ] Verify Windows unchanged (Task 1 verification commands).
- [ ] Commit.

### Task 4: Spike — Media3 video under a transparent WebView (throwaway)

- [ ] In a scratch branch, add a `SurfaceView` behind the Tauri WebView in `MainActivity`, WebView background transparent, play `https://download.blender.org/peach/bigbuckbunny_movies/BigBuckBunny_320x180.mp4` with ExoPlayer, HTML button on top toggles pause.
- [ ] Pass criteria on emulator **and** on a real phone if available: smooth video, HTML visible above, no black frame on pause/resume/background.
- [ ] Record outcome in the spec (section 3.2). Pass → Task 5 as written. Fail → stop and revise Task 5 to the separate-Activity plan B with Felipe.

### Task 5: Android player backend behind the mpv vocabulary

**Files:**
- Create: `plugins/tauri-plugin-tutio-player/` (Rust crate + `android/` Kotlin library: `PlayerPlugin.kt`, `VideoHost.kt`), `apps/tutio/src-tauri/src/player.rs`.
- Modify: `apps/tutio/src-tauri/src/state.rs`, `commands.rs` (use `crate::player::Player`), `Cargo.toml` (android dep on the plugin), `gen/android/app/build.gradle.kts` (Media3 + ffmpeg decoder deps).
- Test: `plugins/tauri-plugin-tutio-player/src/translate.rs` unit tests (run on desktop).

**Interfaces — Produces:**
- `crate::player::Player` with `load(&self, url: &str, start: Option<f64>) -> Result<()>`, `set_property(&self, name: &str, value: &str) -> Result<()>`, `get_property(&self, name: &str) -> Result<Option<String>>`, `command(&self, args: &[&str]) -> Result<()>`. Desktop = newtype over `tutio_player::Player`; Android = plugin handle.
- `translate::to_call(args: &[&str]) -> Option<Call>` and `translate::set(name, value) -> Option<Call>` where `Call` is `{ method: &'static str, payload: serde_json::Value }`. Supported: `pause`, `volume`, `mute`, `speed`, `aid`, `sid` (`no`/`auto`/id), `time-pos`; commands `seek <s> absolute|relative`, `sub-add <url> <flag> <title> <lang>`, `stop`, `cycle pause`. Subtitle style properties map to one `subStyle` call. Unknown names → `None` (ignored, logged at debug).
- Kotlin emits `player` events with the exact `PlayerEvent` JSON shape from `crates/tutio-player/src/lib.rs` (`fileLoaded`, `playbackRestart`, `endFile{reason,error}`, `property{name,value}` for `time-pos`, `duration`, `pause`, `paused-for-cache`, `track-list`, `aid`, `sid`, `speed`, `eof-reached`), `track-list` as mpv-style JSON string.

- [ ] Write failing tests: `seek_absolute` (`["seek","42.5","absolute"]` → `seekTo{ms:42500}`), `seek_relative`, `pause_yes_no`, `sid_no_disables_text`, `sub_add_keeps_lang_and_title`, `unknown_property_ignored`, `translate_error_event` (Kotlin error code → `endFile{reason:"error", error:Some(..)}`).
- [ ] Implement `translate.rs` until they pass.
- [ ] Kotlin: ExoPlayer with `DefaultRenderersFactory.EXTENSION_RENDERER_MODE_PREFER` (ffmpeg audio), HTTP headers from `http-header-fields`, side-loaded subtitles via `MediaItem.SubtitleConfiguration`, progress events every 500 ms, audio focus, keep screen on while playing.
- [ ] Lifecycle test (Review Focus 1): play, press home, reopen → video resumes paused at same position; progress row updated.
- [ ] Verify on emulator: Big Buck Bunny via an HTTP addon stream plays, seek/pause/subs work, automatic mode skips a deliberately broken first link.
- [ ] Verify Windows unchanged; commit.

### Task 6: Mobile layout and navigation

**Files:** Create `apps/tutio/src/lib/platform.ts` (`export const isMobile: boolean`, from `navigator.userAgent` containing `Android` inside Tauri), `apps/tutio/src/lib/components/BottomNav.svelte`. Modify `routes/+layout.svelte` (BottomNav instead of TitleBar on mobile, `env(safe-area-inset-*)` padding), `Hero.svelte`, `Shelf.svelte`, `ResumeCard.svelte`, `PosterCard.svelte`, `routes/player/+page.svelte` (gestures, fullscreen landscape), `routes/settings/+page.svelte` (hide Nuvio import and desktop updater on mobile), `routes/import/+page.svelte`.

- [ ] Back button: Tauri Android back → `history.back()` except on home; in player → `api.playerStop()` then back (Review Focus 4).
- [ ] Player gestures: tap toggles controls; double-tap left/right ±10 s; vertical drag left = brightness, right = volume.
- [ ] Orientation: player requests landscape on open, releases on close (plugin call `setOrientation`).
- [ ] Verify: `pnpm check` passes; emulator screenshots of home, detail, profiles, player in portrait and landscape; desktop screenshots unchanged.
- [ ] Commit.

### Task 7: Torrent streaming on Android

**Files:** `crates/tutio-stream` only if it fails to build/run; `apps/tutio/src-tauri/src/state.rs` (cache cap).

- [ ] Verify `cargo check -p tutio-stream --target aarch64-linux-android`.
- [ ] Cap torrent cache at 2 GB on Android (setting `player.cacheGb`, local only); clear on exit as on desktop.
- [ ] Verify: Sintel's public magnet plays on the emulator.
- [ ] Commit.

### Task 8: Android self-updater

**Files:** Create `apps/tutio/src-tauri/src/android_update.rs`; Kotlin `installApk` in the player plugin (rename the plugin's Kotlin class to cover "system" calls or add `SystemPlugin.kt`); `AndroidManifest.xml` (`REQUEST_INSTALL_PACKAGES`, `FileProvider`). Modify `commands.rs` (`update_check`/`update_install` dispatch by platform), `UpdateDialog.svelte` (Android permission explainer, Android 7 vs 8+ copy, all 5 languages).

**Interfaces — Produces:** feed `latest-android.json` = `{ "version": "1.<build>.<year>", "versionCode": <build>, "url": "<apk url>", "sha256": "<hex>", "notes": "<text>" }`. `fn newer(feed: &Feed, current_code: u64) -> bool`; `async fn download_verified(url, sha256, dest) -> Result<PathBuf>`.

- [ ] Failing tests (wiremock): `newer_only_when_code_greater`, `malformed_feed_is_none`, `hash_mismatch_deletes_file_and_errors`, `feed_404_is_none`.
- [ ] Implement; check at start and at most every 24 h (timestamp in local setting `update.lastCheck`).
- [ ] Verify on emulator with a local feed served from the dev machine: dialog → download → system installer opens.
- [ ] Commit.

### Task 9: Signing, release job, CI and site

**Files:** Create `scripts/android-feed.mjs` (writes `latest-android.json` from version, APK path, release URL). Modify `.github/workflows/release.yml` (job `android`: ubuntu, Java 21, `android-actions/setup-android`, NDK, `pnpm tauri android build --apk --target aarch64`, sign with apksigner from secrets `ANDROID_KEYSTORE_B64`, `ANDROID_KEYSTORE_PASSWORD`, `ANDROID_KEY_ALIAS`, `ANDROID_KEY_PASSWORD`, upload `Tutio_<version>_arm64.apk` + `latest-android.json` to the same release), `.github/workflows/ci.yml` (unsigned debug APK build), `site/worker.js` (`/latest-android.json`, `/download/android`), site download section, both READMEs.

- [ ] Generate keystore at `%USERPROFILE%\.tauri\tutio-android.jks` (outside repo), tell Felipe where and to back it up; save a memory note.
- [ ] Ask Felipe before creating the four GitHub secrets.
- [ ] Verify locally: signed APK installs on the emulator; `apksigner verify` passes; APK size ≤ 25 MB.
- [ ] Commit; release happens on the next tag.

### Task 10: Measure and polish

- [ ] Measure on a real phone (or emulator if none): APK size, cold start, home RAM (`adb shell dumpsys meminfo app.tutio.android`), scroll smoothness; record in the spec.
- [ ] Fix whatever breaks a target; commit.
