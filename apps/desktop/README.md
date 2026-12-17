# Tutio for Windows

The desktop app: a Tauri 2 window around the shared interface (`packages/ui`), with libmpv
drawing video under the WebView and silent signed self-updates from GitHub Releases.

What lives here, and only here:

- `src-tauri/src/player.rs`: libmpv as the `tutio_shell::Player` (video in the main window).
- `src-tauri/src/updater.rs`: the desktop half of the silent updater (`crates/tutio-shell/src/update.rs`
  runs the schedule). Downloads the signed package (minisign; public key in `tauri.conf.json`) to
  `%LOCALAPPDATA%\app.tutio.desktop\updates`, checks it again right before installing, and installs
  it quietly when Tutio closes, without reopening it. Settings → Updates can restart into it sooner.
- `src-tauri/tauri.conf.json`: window, installer (NSIS), updater feed. Identifier `app.tutio.desktop`.
- `src-tauri/installer/`: installer artwork (`scripts/installer-art.py`).
- `src-tauri/lib/`: libmpv-2.dll, downloaded by `scripts/fetch-libmpv.ps1`, not committed.

Everything else (commands, state, sync) is in `crates/tutio-shell`.

```bash
pwsh scripts/fetch-libmpv.ps1   # once
pnpm dev                        # from the repository root
pnpm build                      # installer in target/release/bundle/nsis
```

Releases: merging into `main` builds and signs the installer when something the Windows app is
built from changed (`.github/workflows/release.yml`, see `docs/releasing.md`).
