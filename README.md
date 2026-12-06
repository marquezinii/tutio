<p align="center">
  <img src="assets/brand/tutio-logo-horizontal-bold.webp" alt="Tutio" width="420" />
</p>

<p align="center">
  <b>A light, fast and stable media center — compatible with Stremio addons.</b><br/>
  <a href="README.pt-BR.md">Leia em português</a>
</p>

---

> **Status: early development (M0).** Windows first, official Linux support planned.

## Why Tutio

Stremio's desktop app ships an embedded Chromium, a Qt shell and a separate Node.js
streaming server. Nuvio Desktop runs on the JVM. Tutio is a single native process:

| | Tutio |
|---|---|
| Shell | [Tauri 2](https://tauri.app) — uses the system WebView2, no bundled browser |
| Core | Rust (addon protocol, aggregation, local storage) |
| Playback | [libmpv](https://mpv.io) rendered natively under a transparent UI — plays every codec |
| Torrents | [librqbit](https://github.com/ikatson/rqbit), in-process, localhost-only with a per-session token |
| UI | Svelte 5, GPU-composited animations, lazy everything |

Targets: installer ≤ 45 MB, ≤ 150 MB RAM idle, cold start ≤ 1 s, 60 fps scrolling.

## Features

- Stremio addon protocol v3: catalogs, metadata, streams, subtitles — install any addon by URL
- Parallel addon queries with per-addon timeouts; a broken addon never freezes the UI
- HTTP and torrent streams (info hash + file index, or magnet), with seeking
- Continue watching, library, seen marks, resume position (local SQLite, works offline)
- Profiles ("who's watching?"), each with its own library, progress and seen marks
- One-click import from **Nuvio** (reads its local data, no login) and **Stremio** (account addons + library)
- Addons can be disabled and reordered; home rows can be hidden
- Player preferences: audio/subtitle languages, subtitle size, hardware decoding
- Full data export/restore (JSON backup) — your data is portable
- Up to 8 profiles with built-in illustrated avatars
- English, Português (Brasil), Español, Français and Deutsch; follows the system language
- Signed auto-updates ("Update automatically", on by default)
- Keyboard-first player: audio/subtitle tracks, fullscreen, volume

Tutio ships with **metadata only** (Cinemeta). It does not host, index or distribute any
content, and you are responsible for the addons you install.

## Repository layout

```
crates/tutio-core     addon protocol, aggregation, SQLite store   (pure Rust, tested)
crates/tutio-stream   torrent engine + local HTTP range server    (librqbit)
crates/tutio-player   libmpv runtime binding                       (dynamic loading)
apps/desktop          Tauri 2 shell + Svelte 5 UI
assets/brand          official branding
docs/                 design documents
supabase/             optional cloud sync schema (RLS, delta sync)
```

## Building

Requirements: Rust (stable), Node 22 + pnpm, and on Windows the
[WebView2 runtime](https://developer.microsoft.com/microsoft-edge/webview2/) (preinstalled on Windows 11).

```bash
cd apps/desktop
pnpm install
pwsh ../../scripts/fetch-libmpv.ps1   # Windows: downloads the pinned LGPL libmpv
pnpm tauri dev
```

Release builds (`pnpm tauri build`) also sign the updater artifacts, so they need the
private key in the environment: `TAURI_SIGNING_PRIVATE_KEY` (path or content). CI reads it
from the repository secret of the same name; the public key lives in `tauri.conf.json`.

Core crates build and test anywhere:

```bash
cargo test -p tutio-core -p tutio-stream -p tutio-player
```

## Roadmap

M0 foundation · M1 browsing · M2 player polish · M3 torrent UX · M4 library ·
M5 signed releases + auto-update · M6 optional sync / self-hosting · M7 Linux.
Details in [the design document](docs/superpowers/specs/2026-12-06-tutio-desktop-design.md).

## Supporting

Tutio is free forever — playback, addons, torrents and sync are never paywalled.
Supporters will get cosmetic perks (themes, badge) only.

## License

[GPL-3.0-or-later](LICENSE). libmpv is used under the LGPL; librqbit under Apache-2.0.
