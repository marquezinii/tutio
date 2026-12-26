# Tutio for Android

Phones (Samsung, Motorola, Xiaomi…), Android 7 and up. Same interface as the desktop
(`packages/ui`), with the phone layout (`html.mobile`), and video from Media3/ExoPlayer drawn
under a transparent WebView, so the player page and its controls are shared.

What lives here, and only here:

- `src-tauri/src/player.rs`: forwards player calls to the Kotlin plugin, in order, off the main thread.
- `src-tauri/src/translate.rs`: mpv vocabulary → Media3 calls. Plain Rust, tested anywhere
  (`cargo test -p tutio-android`).
- `src-tauri/gen/android/app/src/main/java/app/tutio/android/PlayerPlugin.kt`: ExoPlayer,
  subtitles, fullscreen/rotation, brightness, system bar sizes.
- Picture-in-picture (Android 8+, `PlayerPlugin.kt` "picture-in-picture", `PipRules` in
  `Rules.kt`): leaving the app with a film playing enters it (Android 12+ by itself through
  `setAutoEnterEnabled`, 8–11 from `MainActivity.onUserLeaveHint`), and the player bar has a
  button. Entering pauses the activity, so `onPause` must tell PiP from leaving
  (`isInPictureInPictureMode`): the film plays on and the ticker keeps running; closing the small
  window is `onStop`, which pauses. The WebView is hidden in PiP (paused with the activity, it
  would keep showing its last frame over the picture). Its buttons (back, play/pause, forward) are
  `RemoteAction`s that go through `setPlaying` and `seek`, as the page's own do, so audio focus
  and calls behave the same.
- Headset buttons and media keys: `SystemControls.kt`, a Media3 session around the player that
  exists only while a film is open and on screen (or in the small window), with no notification.
  Try it: `adb shell cmd media_session dispatch pause` (`play`, `fast-forward`, `rewind`) and
  `adb shell dumpsys media_session`. Real earbuds, cars and watches are untested.
- Subtitle delay: `SubtitleShift.kt` wraps Media3's text renderer and shifts the position it
  renders at. There is no audio delay on Android.
- `src-tauri/gen/android/app/build.gradle.kts`: Media3 and ffmpeg audio dependencies.
- Launcher icons: `uv run scripts/android-icons.py .` redraws every `mipmap-*` from `assets/brand`.
- `src-tauri/src/update.rs` + `updater.rs` + `UpdatePlugin.kt`: silent self-updates without a
  store. The release publishes `latest-android.json` (`version`, `versionCode`, `url`, `sha256`,
  `notes`). The schedule (`crates/tutio-shell/src/update.rs`) looks 45 s after launch and every 6 h
  while the app is on screen; the APK downloads only on unmetered networks and with no video
  open (unless Settings → Updates → Check). The feed is refused unless it holds together
  (`versionCode` matches `version`, a 64-hex SHA-256, https in release builds, under 64 KB).
  A cut download is kept (`tutio-<code>.part`, its
  SHA-256 beside it) and the next look asks for the rest with an HTTP Range (a server that
  ignores it, answers 206 without a range, or 416 for a part already whole is handled; parts of
  other builds are deleted). Before downloading, the phone must have room for the rest, the
  session's copy and 32 MB (`freeBytes` from Kotlin): otherwise `update_space`, and a disk that
  fills anyway deletes the part instead of leaving the phone full. An APK whose hash doesn't
  match twice in a row (`update-corrupt`) isn't downloaded again by automatic looks, only by
  Check. The APK is hash-checked, and `stage` in `UpdatePlugin.kt` (60 s at most) only takes it
  if it is
  this app, the versionCode the feed announced, newer than the installed one, for this phone's
  Android (`minSdkVersion`) and signed by the
  same key (else `update_mismatch` / `update_device` / `update_signature`, and Rust doesn't
  download that file again: `update-rejected` holds its SHA-256; the update already waiting
  stays). "Install now" during a download waits 15 s for it, then says so (`update_busy`). What it can't read passes, since Android checks
  it again when installing. Kotlin remembers what is staged, so a restart (even offline) shows
  it in Settings again; APKs of builds already installed are deleted at launch. It then installs
  it through PackageInstaller
  when the whole app goes to the background with no video open (8 s later, so a quick trip to
  another app doesn't replace it; coming back cancels the timer). When the page sends the
  person elsewhere on purpose (`api.openLink`, the backup file picker, the screens waiting for
  an emailed code) it calls `update_hold`: no quiet install until the hold ends, and if they
  are still away then, the job below installs it. Android's "install unknown apps" switch has
  its own hold (`openPermission`, 10 min at most) that ends as they come back: turning the
  switch on doesn't install under them, and leaving Tutio afterwards does. If the process ends
  first (swiped away from recent apps), a JobScheduler job (`UpdateJob`, asked for when the activity stops, cancelled when it comes
  back) starts a fresh process 10–20 s later that only commits the session already written.
  To test it: `adb shell cmd jobscheduler get-job-state app.tutio.android 1953853540` after
  leaving the app, and `adb shell pm set-silent-updates-policy --throttle-time 0` (Android
  allows one silent update per 30 s; `--reset` afterwards). No tap needed on Android 12+
  (`setRequireUserAction(USER_ACTION_NOT_REQUIRED)` + `UPDATE_PACKAGES_WITHOUT_USER_ACTION`), but
  only once Tutio's own "install unknown apps" switch is on: until then, and on Android 7–11 where
  the system always asks, Settings → Updates shows the button. Then, and only then, Tutio speaks
  up (`UpdateNotice` in `UpdatePlugin.kt`): a quiet notification the first time the whole app
  goes to the background after the update is ready (not with a video open, not during a hold),
  one reminder 3 days later, and after 3 days a dismissible notice on the home page
  (`UpdateNotice.svelte`). The page hands the texts over in the app's language
  (`update_notice`). A tap opens Tutio with a one-time token (MainActivity is exported) and the
  page installs as the Settings button does. Android 13+ starts apps with notifications off:
  Tutio asks as it opens with an update waiting for a tap; an answer ends it (a prompt closed
  without one comes back a day later at the soonest, three times at most). The tap is picked up by
  `MainActivity`: with the process gone but the task kept, Android recreates the activity and
  hands the notification's intent over through onNewIntent before any plugin is loaded. After
  an install the person started, the new version reopens Tutio (`UpdatedReceiver`,
  MY_PACKAGE_REPLACED): directly before Android 10 (seen on 7.0 and 8.0), through
  a notification ("Tutio was updated, tap to open it", its own id) on 10+, which forbids opening
  from the background. Android 11 restarts Tutio when the install
  switch is turned on; the ready update is restored. Test it: `adb shell dumpsys notification
  --noredact`, and on images whose WebView can't run the page (google_apis images ship an old
  one: Chrome 69 on API 24 and 26, 83 on API 30), drive the commands over CDP. The page is built
  for Chrome 111+ (Vite's default target, `WebViewRules.MIN_MAJOR`): on a phone whose Android
  System WebView is older it stays blank, and after 10 s `explainOldWebView` says why and offers
  the update. Real phones update it from the Play Store (Android 7 gets up to Chrome 119).
  How an install ended is kept (`lastStatus`, `lastMessage` in `shared_prefs/tutio-update.xml`,
  readable with `adb shell run-as app.tutio.android cat …`) and sorted for Settings: another
  key's copy (`incompatible`, STATUS_FAILURE_CONFLICT), a build this phone can't take
  (`device`, STATUS_FAILURE_INCOMPATIBLE), a full phone (`space`, also when writing the session
  runs out of room), Android's developer verification (`unverified`; verifier offline is
  retried, not counted), a device policy that forbids installing apps (`restricted`: no button,
  no notification). Only the session Tutio committed last counts (`EXTRA_SESSION_ID`): the
  "aborted" Android sends for sessions Tutio abandons itself isn't the person saying no. Quiet
  installs that keep failing (`retry`) are offered to the person like a tap. Coming back to
  Tutio clears the update notification (the dot and the notice take over); an install the
  person asked for whose confirmation Android won't open from the background (10+) becomes the
  notification instead. A confirmation left open (Home) is shown again by "Install now"
  rather than a new session: Android 11 brings the old screen back in front of the new one,
  and its Install then does nothing (its session was abandoned). That screen is remembered
  only while Tutio's process lives: if Android ends it meanwhile, the next tap still meets the
  old screen once. Where "no tap" doesn't hold:
  Xiaomi's HyperOS refuses such sessions ("Permission denied"; reported, not seen here): Tutio
  remembers it until the next system update and uses ordinary sessions, so Settings offers the
  button. Samsung's Auto Blocker (One UI 6.1.1+) can keep the install switch off: on those
  phones Settings mentions it while the switch is off. Tested on emulators (Android 7.0, 8.0,
  11, 16), not on real phones; HyperOS, Auto Blocker and verification are untested.
  Debug builds can point at a test feed: setting `update.feed` (e.g.
  `http://10.0.2.2:7000/latest-android.json`). `scripts/android-feed.mjs` writes https links only:
  for an APK served from this computer, change `url` in the file it wrote.
- Android 7: `app/build.gradle.kts` pins Jackson to 2.13.5. Tauri asks for 2.15, which links
  `java.lang.BootstrapMethodError` (Android 8+), and Tutio closed as it started on Android 7.
  Tauri's bridge only uses Jackson's basics; check Android 7 again when Tauri moves it.
- `src-tauri/tauri.conf.json`: identifier `app.tutio.android`, `versionCode` (stamped in CI by
  `scripts/set-version.mjs`; releases and `dev` builds are described in `docs/releasing.md`).

## Setting up

- JDK 21 (newer JDKs are too new for the Android Gradle plugin).
- Android SDK with platform 37 (`compileSdk` in `app/build.gradle.kts`) and NDK 30; `ANDROID_HOME` and `NDK_HOME` set.
- Rust targets: `rustup target add aarch64-linux-android x86_64-linux-android`, run inside the
  repository so they go to the pinned toolchain (`rust-toolchain.toml`). Run it again after
  that file's version changes.

```bash
pnpm android:dev                                   # emulator or phone over USB
pnpm --filter @tutio/android exec tauri android build --apk --debug --target x86_64   # emulator APK
pnpm android:build                                 # arm64 APK for phones
```

Debugging the page: open `chrome://inspect` with the phone connected; the app's WebView is listed.

## Gotchas

- A debug APK is about 100 MB (the Rust library keeps line tables, see the root `Cargo.toml`).
  For a realistic size, strip the `.so` and re-sign with the debug keystore, or build a release.
- If the APK balloons, look for stale libraries in `src-tauri/gen/android/app/src/main/jniLibs/`
  (one from before the monorepo split, `libtutio_desktop_lib.so`, was packed in by mistake once).
- Driving a debug build from the computer: `adb forward tcp:9222
  localabstract:webview_devtools_remote_<pid>`, then Chrome DevTools Protocol `Runtime.evaluate`
  of `window.__TAURI_INTERNALS__.invoke(...)`. Release builds can't be driven this way: use taps,
  screenshots or Maestro.
- Emulator memory numbers are inflated (software GPU; about 240 MB on the home, December 2026):
  measure on a real phone with `scripts/android-measure.ps1`, still to do. If the home passes
  150 MB there, the first cut: on phones of density 3 and up, Continue watching cards still load
  Cinemeta's 1920×1080 `background/medium` (`cardBackground` in `ui.svelte.ts`: the others get
  `background/small`, 480×270, which would look a little soft there).
- Smoke flow (local, not in CI): with the app installed on a phone or emulator in English,
  `maestro test apps/android/maestro/smoke.yaml` (from PowerShell after `. C:\Tools\env.ps1`)
  goes launch → "Who's watching?" → home → search → a title → Watch → the player screen. It needs
  the network (Cinemeta) but no source add-on: the player saying no source was found counts.
  The interface's own smoke flows run in CI with Playwright: `pnpm --filter @tutio/ui e2e`.
