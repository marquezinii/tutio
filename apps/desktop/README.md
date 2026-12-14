# Tutio for Windows

The desktop app: a Tauri 2 window around the shared interface (`packages/ui`), with libmpv
drawing video under the WebView and signed self-updates from GitHub Releases.

What lives here, and only here:

- `src-tauri/src/player.rs`: libmpv as the `tutio_shell::Player` (video in the main window).
- `src-tauri/src/updater.rs`: update check and install (minisign; public key in `tauri.conf.json`).
- `src-tauri/tauri.conf.json`: window, installer (NSIS), updater feed. Identifier `app.tutio.desktop`.
- `src-tauri/installer/`: installer artwork (`scripts/installer-art.py`).
- `src-tauri/lib/`: libmpv-2.dll, downloaded by `scripts/fetch-libmpv.ps1`, not committed.

Everything else (commands, state, sync) is in `crates/tutio-shell`.

```bash
pwsh scripts/fetch-libmpv.ps1   # once
pnpm dev                        # from the repository root
pnpm build                      # installer in target/release/bundle/nsis
```

Releases: tag `v<version>` after `node scripts/set-version.mjs`; `.github/workflows/release.yml`
builds and signs the installer.
