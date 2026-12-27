# Tutio for Windows

The desktop app: a Tauri 2 window around the shared interface (`packages/ui`), with libmpv
drawing video under the WebView and silent signed self-updates from GitHub Releases.

What lives here, and only here:

- `src-tauri/src/player.rs`: libmpv as the `tutio_shell::Player` (video in the main window).
- `src-tauri/src/media.rs`: the media keys and Windows' media panel (SystemMediaTransportControls).
  Its live test needs a desktop session: `cargo test -p tutio-desktop --lib media -- --ignored`.
- `src-tauri/src/updater.rs`: the desktop half of the silent updater (`crates/tutio-shell/src/update.rs`
  runs the schedule). Downloads the signed package (minisign; public key in `tauri.conf.json`) to
  `%LOCALAPPDATA%\app.tutio.desktop\updates`, checks it again right before installing, and installs
  it quietly when Tutio closes, without reopening it. Settings → Updates can restart into it sooner.
  Every way a run can end and what becomes of the update: `docs/atualizacao-windows.md`.
- `src-tauri/src/pace.rs`: how fast the package may download beside a video (the video comes first).
- `src-tauri/src/installs.rs`: what became of the last install, and whether a package that missed
  its chance installs as Tutio opens.
- `src-tauri/src/download.rs`: the package's resumable download (HTTP Range), so a download cut
  short continues where it stopped.
- `src-tauri/src/place.rs`: opens the window at the size and place it was left at.
- `src-tauri/src/links.rs`: the "Install" buttons of add-on pages (`stremio://` links): the switch
  in Settings that has Windows open them with Tutio, and the address they bring to the page.
- `src-tauri/tauri.conf.json`: window, installer (NSIS), updater feed. Identifier `app.tutio.desktop`.
- `src-tauri/installer/`: installer artwork (`scripts/installer-art.py`) and `hooks.nsh`: before a
  silent update copies anything, it waits for files in `lib\` that another program holds open,
  and stops the update unchanged if they stay locked (NSIS would skip them and report success).
  When somebody opened Tutio during the install, it opens Tutio at the end. Uninstalled, it
  gives `stremio://` links back to the program that had them (`src/links.rs`) and deletes the
  torrent, subtitle and update caches, whatever the "delete app data" box says.
- `src-tauri/lib/`: libmpv-2.dll, downloaded by `scripts/fetch-libmpv.ps1`, not committed.

Everything else (commands, state, sync) is in `crates/tutio-shell`.

```bash
pwsh scripts/fetch-libmpv.ps1   # once
pnpm dev                        # from the repository root
pnpm build                      # installer in target/release/bundle/nsis
```

Releases: merging into `main` builds and signs the installer when something the Windows app is
built from changed (`.github/workflows/release.yml`, see `docs/releasing.md`).

## Testing a real self-update (local, by hand)

Two signed builds and a feed are enough; nothing touches the installed Tutio or the real key.
Every build below uses a twin identity, so it installs beside the real app, not over it.

1. A throwaway key: `pnpm --filter @tutio/desktop exec tauri signer generate --ci -w <dir>/test.key -p <pw>`.
2. A config override per version (`--config <file>` merges it into `tauri.conf.json`):
   `productName` `Tutio UpdTest`, `identifier` `app.tutio.updtest`, `version` A or B, and
   `plugins.updater` with the throwaway `pubkey`, `endpoints: ["https://127.0.0.1:8443/latest.json"]`
   and `dangerousAcceptInvalidCerts: true` (a self-signed certificate; the release config is
   pinned off by `scripts/desktop-updater-config.test.mjs`).
3. Build both: `pnpm --filter @tutio/desktop exec tauri build --debug --no-sign --ci --config <file>`.
4. Sign B: `tauri signer sign -f test.key -p <pw> --app-version <B> <B-setup.exe>`, and write a
   `latest.json` (as `scripts/desktop-feed.mjs` does) pointing at it, served over HTTPS (Range
   support, to test resuming).
5. Install A with `/S /NS`, open it, and wait some seconds: `%LOCALAPPDATA%\app.tutio.updtest\updates`
   gets the package. Close the window (WM_CLOSE to the "Tutio" window: the process's first
   window is single-instance's hidden one), and watch the top-level windows meanwhile.
6. Clean up: `%LOCALAPPDATA%\Tutio UpdTest\uninstall.exe /S`, then remove
   `%APPDATA%` and `%LOCALAPPDATA%\app.tutio.updtest` and `%TEMP%\Tutio UpdTest-*`. A later
   normal build replaces what `target/debug` built with the test identity.

What it showed (2026-12-19, debug builds, tauri-cli 2.13):
- Closing Tutio: the installer ran with no window, no UAC and no shortcut; the new version was
  in the registry and on disk 9-10 s after the close. The next start cleaned `updates/` and
  swept the installer's copy from `%TEMP%`.
- "Restart and update": the same, and the installer reopened the new version (a debug build
  also opens a console, which a release build doesn't have).
- A download cut at 15 MB continued with `Range: bytes=14942208-` on the next start.
- Reopening Tutio while the update installs: 6 s after the close, the new version opened.
  Within the first seconds the click used to be passed to the closing app and lost; since
  2026-12-21 that app opens a new window (`crates/tutio-shell/src/closing.rs`).
- A file in `lib\` held open by another program during a silent update: without
  `installer/hooks.nsh`, NSIS skipped it and exited 0 (new `Tutio.exe`, old `libmpv-2.dll`).
  With it: a lock of 8 s was waited out (exit 0, file replaced); a lock that stayed stopped the
  update after 30 s with exit code 5 and nothing changed.
