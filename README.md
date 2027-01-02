<p align="center">
  <img src="assets/brand/tutio-logo-horizontal-bold.webp" alt="Tutio" width="380" />
</p>

<h3 align="center">Your add-ons, Netflix-simple.</h3>

<p align="center">
  A light, fast media center for Windows and the browser that works with Stremio-compatible add-ons.<br/>
  Press <b>Watch</b> and Tutio finds a source that plays. No server lists, no guesswork.
</p>

<p align="center">
  <a href="https://github.com/marquezinii/tutio/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/marquezinii/tutio?label=download&color=7c5cff&style=for-the-badge"></a>
  <a href="https://github.com/marquezinii/tutio/releases"><img alt="Downloads" src="https://img.shields.io/github/downloads/marquezinii/tutio/total?color=2b2f3e&style=for-the-badge"></a>
  <a href="LICENSE"><img alt="License GPL-3.0" src="https://img.shields.io/badge/license-GPL--3.0-2b2f3e?style=for-the-badge"></a>
  <img alt="Windows 10/11" src="https://img.shields.io/badge/Windows-10%20%7C%2011-2b2f3e?style=for-the-badge&logo=windows">
</p>

<p align="center">
  <b>English</b> · <a href="README.pt-BR.md">Português (Brasil)</a>
</p>

<p align="center">
  <img src="docs/screenshots/home.webp" alt="Tutio home screen" width="900" />
</p>

> **Beta.** Tutio is ready for every day and still moving fast: something may go wrong now and
> then. Bug reports are very welcome in [Issues](https://github.com/marquezinii/tutio/issues).

## Download

1. Grab **`Tutio_<version>_x64-setup.exe`** from the [latest release](https://github.com/marquezinii/tutio/releases/latest).
2. Run it. No admin rights needed; it installs for your user in a few seconds.
3. Windows may show "Windows protected your PC" because the installer is new and not yet
   code-signed with a paid certificate. Click **More info → Run anyway**.

After that Tutio keeps itself up to date: new versions download in the background and install
when you close the app. Windows 10 and 11, 64-bit.

**In the browser**, on computers and phones, with nothing to install:
[app.tutio.online](https://app.tutio.online/). It plays direct links in the formats the browser
understands; torrents and some formats (HEVC, DTS) need the app. It can be installed from there
too, and opens without internet.

**Android phones** (Android 7 or newer, 64-bit ARM): **the app is on pause.** It keeps working and can
still be [downloaded](https://tutio.online/download/android), but it gets nothing new for now, only a
fix for something serious. Tutio isn't on the Play Store, so Android asks you to allow installs from
your browser the first time.

## Why Tutio

**It just plays.** People install several add-ons; some have the title, some don't, some are
slow, some are broken today. Tutio's automatic mode asks all of them at once, ranks every source,
starts the best one and, if it fails or takes too long, quietly moves to the next. It learns
which add-ons actually work on *your* connection. You can still pick by hand whenever you want.

**Set it up once for the whole family.** One person installs the add-ons; every profile and
every device signed in to that account gets them automatically. Grandparents just pick their
profile and press Watch. The family add-on lock, set on your account's page at tutio.online, keeps the
setup from being broken by accident.

<p align="center">
  <img src="docs/screenshots/profiles.webp" alt="Who's watching? with family profiles" width="640" />
</p>

**Picks up exactly where you stopped.** Pause, close the app, pull the plug: your position is
saved every 10 seconds, on pause and on exit. With the optional free sync it follows you to your other
devices, so you can start on the PC and finish somewhere else.

**Light.** One native process: no bundled browser, no Node server, no Java. On Windows, about a
40 MB installer and around 150 MB of RAM while browsing, with the home screen up in under a
second. On phones, a 25 MB app; the target is 150 MB of memory on the home screen.

<p align="center">
  <img src="docs/screenshots/detail.webp" alt="Title page" width="440" />
  <img src="docs/screenshots/player.webp" alt="Player" width="440" />
</p>

## Features

| | |
|---|---|
| **Automatic sources** | Ranks sources by the quality you prefer (up to 1080p by default, 4K or data saver), seeders, your language and each add-on's track record; skips failures by itself |
| **For you** | Suggestions from what each profile watches, and why each one is there ("Because you finished Dark"). Worked out on your device; "Not interested" changes them at once |
| **Tonight** | How long you have and what you feel like, in two taps: three titles that fit, each with its reason and the time it would end. Or let it surprise you |
| **Explore** | The whole catalog of your add-ons (Cinemeta brings the IMDb catalog of movies and series) by popularity, release year or rating, filtered by genre, with endless scrolling and sharp posters |
| **Manual mode** | Prefer choosing? Every source, grouped by add-on, one click away |
| **Profiles** | Up to 8, each with its own library, progress and seen marks; 42 built-in illustrated avatars, people of every look |
| **Continue watching** | One click resumes at the exact second, even after closing the app mid-film |
| **Cloud sync (optional, free)** | Profiles, library, progress, seen marks and add-ons across devices. Private, delta-based, works offline first. The first screen offers *Sign in*, *Create account* or *Continue without an account* |
| **Family add-ons** | Add-ons belong to the account; a lock on your account's page (tutio.online/account) leaves them to the main profile |
| **Connected services** | Per profile and optional: scrobble what you watch to [SIMKL](https://simkl.com) and bring in your history from it; [Trakt](https://trakt.tv) follows once it approves Tutio's app (see [Connected services](#connected-services)) |
| **Import** | One click from **Nuvio** (reads its local data, no login) and **Stremio** (account add-ons and library) |
| **Player** | mpv inside: every codec, 4K/HDR with hardware decoding, audio and subtitle tracks, sound modes (clearer voices, even volume, night), the cast during the film, next episode by itself, keyboard shortcuts, a technical panel (I) |
| **Settings** | By subject, with the technical part folded away. Subtitle language, size, color, style and position with a live preview; starting volume, skip length, full screen; source filters (max file size, torrents, words to avoid, no cinema recordings by default); poster size and motion |
| **Torrents** | Built-in, in-process engine with seeking; its stream is served to your PC only. As with any torrent app, watching one also shares parts of it with other people (at most 2 Mbit/s) |
| **Languages** | English, Português (Brasil), Español, Français, Deutsch; follows your system |
| **Updates** | Signed, silent updates: downloaded in the background, installed when you're not using Tutio |
| **Your data** | Full JSON export and restore. No ads, no tracking, no telemetry |

## How the automatic mode decides

For every title, Tutio queries all your enabled add-ons in parallel and waits a moment for the
slow ones (12 seconds at most once there is something to play; later answers still join the next try). Each source gets a score:

- **Picture**: the resolution you asked for wins; CAM/telesync rips are pushed to the bottom.
- **Health**: direct sources start fast; torrents earn points for seeders and lose them when dead or huge.
- **Language**: dubbed releases in the language you listen in (your audio preference, else the
  app's language) get a boost; dual-audio ones a smaller one.
- **Track record**: success rate and time-to-picture of each add-on *on this device*, with old
  results fading so a fixed add-on gets a fair second chance.

The player then tries the best source. No picture in time or a playback error? It reports the
failure, keeps your position and moves to the next source, spreading attempts across add-ons so one
broken add-on can't burn every try.

**Seamless Failover** does the same in the middle of a film. When the source playing falters, Tutio finds
another while the film still runs, keeps the last picture on screen and goes on from the same second.

**Smart Buffer** keeps it from stopping in the first place. When the connection falters, Tutio loads
further ahead, and after a stop it waits for enough not to stop again right away.

**Predictive Preloading** gets the next episode ready before this one ends: its source is found, opened and
starts loading behind the film, once the film has all it needs. Then it starts at once.

**Decoder AutoTune** finds the best way to play each kind of film on your computer. If one loses frames, it
tells slow decoding from slow drawing, changes the right one while the film plays and remembers it. When
nothing on the device keeps up, automatic mode goes on with a lighter source.

**Smart HDR** tells HDR10, HDR10+ and Dolby Vision from the file itself, and whether your screen really shows
HDR or only takes the signal. When it does, Tutio can turn HDR on in Windows for the film and back off after
it; when it doesn't, the picture is adapted, and the player says why.

**Frame Rate Matching** puts your screen at the film's own frame rate in full screen, when it takes it, so slow
camera moves don't jerk. Off until you turn it on in Settings (Windows).

**Audio Normalizer** ends the reaching for the volume. With the *Even volume* sound mode, action scenes come
down and whispers come up, closer to a normal conversation. Nothing distorts, and the action is still the
loudest part. In the browser it works with the sources that let the page handle their sound.

**Playback Diagnostics** is for when a film stutters and you want to know why. Press I in the player: codec,
size, who decodes it, dropped frames, connection and how much is loaded ahead, second by second. One button
copies it all for a bug report, without your source's address.

**Source Health Engine** tells you whose fault it is. The Add-ons page says how each source add-on has been
doing over the last 30 days: how often and how fast it answered, what went wrong and how its sources
played. Automatic mode doesn't wait for one that is down. None of it leaves your device.

## Roadmap

| Status | Milestone |
|:-:|---|
| ✅ | **Windows beta**: browsing, player, torrents, profiles, import, sync, auto-updates, automatic sources |
| ⏸️ | **Android phones beta**: the same app, Media3 video, updates itself without a store. On pause since December 31, 2026; phones use the browser version meanwhile |
| ✅ | **In the browser**: [app.tutio.online](https://app.tutio.online/), installable, opens without internet |
| 🔜 | **Linux** (AppImage/.deb/Flatpak), same app and features |
| 📺 | **TVs**: Android TV and Google TV (including Chromecast with Google TV), then Samsung (Tizen) and LG (webOS). Remote-first interface |
| 👪 | **Family sharing across accounts**: let relatives with their own accounts inherit your add-ons |
| 🎨 | Supporter themes and badges (cosmetic only; nothing is ever paywalled) |

The core (`crates/tutio-core`) is plain Rust with no UI code, written so the TV and mobile
apps can share the add-on protocol, ranking, storage and sync.

## About content

Tutio is a player. It ships with **metadata only** (the public Cinemeta catalog: titles,
posters, descriptions; and the OpenSubtitles add-on for subtitles) and **does not host, index, link to or distribute any video**. What you
watch comes from add-ons that **you** choose to install; you are responsible for them and for
respecting the laws of your country. Tutio doesn't provide, recommend or endorse any add-on that
gives access to content you don't have the right to watch. The screenshots in this README use
open movies from the Blender Foundation (CC-BY).

## Privacy

- Everything is stored locally first (SQLite in your user folder) and works offline.
- Sync is opt-in. Only profiles, library, lists, progress, seen marks, time watched, add-on addresses,
  what each profile chose for itself (language, audio, subtitles, next episode, skipping intros) and
  the account settings (the main profile, the family lock) travel; sources, searches, video quality,
  sound and appearance never go to the account. Rows are protected by per-user row-level security.
- Add-on addresses travel as they are. Some add-ons put a personal key in the address (a debrid
  key, for instance): with sync on, that key is stored in your cloud account, which only your
  account can read. On the device, the add-on list and the sign-in session are kept in Tutio's local database
  without extra encryption; moving them to the system's keychain is planned.
- Delete your cloud account on your account's page (tutio.online/account) at any moment; it
  erases everything stored for it.
- Trakt and SIMKL get nothing until a profile connects them; then the app talks to them
  directly (never through tutio.online), and the connection stays on that device only.
- The app has no analytics, no ads and no third-party trackers. The update check is counted
  per day and platform, nothing else (no IP, no device). Names, posters and trailers in your
  language, the cast and the saga a movie is part of come from TMDB, which gets the title's code and the language (and, like any
  website, your device's request); you can turn that off. Each profile's taste, for the suggestions in
  Discover, is worked out on the device and never sent: TMDB gets the codes of a few titles it liked,
  genres and people to look for and, for Tonight, a maximum length, under the same switch. (The
  website, tutio.online, counts visits with Cloudflare Web Analytics, which sets no cookies.)

## Building from source

Requirements: Rust, Node and pnpm at the versions in `rust-toolchain.toml`, `.node-version` and
`package.json`, and on Windows 7-Zip and the
[WebView2 runtime](https://developer.microsoft.com/microsoft-edge/webview2/) (preinstalled on Windows 11).

```bash
pnpm install
pwsh scripts/fetch-libmpv.ps1   # Windows: downloads the pinned LGPL libmpv
pnpm dev                        # desktop app
pnpm android:dev                # Android (needs the SDK, NDK and JDK 21, see apps/android)
pnpm ui:dev                     # just the interface, in a browser (add ?mobile for the phone layout)
```

Want to help? [CONTRIBUTING.md](CONTRIBUTING.md) says where each kind of change lives.

The core crates build and test anywhere:

```bash
cargo test -p tutio-core -p tutio-stream -p tutio-player
```

<details>
<summary>Repository layout</summary>

```
apps/desktop          Windows app: libmpv video, signed self-updates, installer
apps/android          Android phones: Media3 video (Kotlin), edge-to-edge layout
apps/tv               TVs (planned)
packages/ui           the interface (Svelte 5), the same on every app
crates/tutio-shell    Tauri commands, app state and sync every app shares
crates/tutio-core     add-on protocol, aggregation, automatic source ranking, SQLite store, sync
crates/tutio-stream   torrent engine + local HTTP range server (librqbit)
crates/tutio-player   libmpv runtime binding (dynamic loading)
supabase/             optional cloud sync: schema with RLS, sign-up function
site/                 tutio.online (Cloudflare Worker); site/app: the account page on app.tutio.online
assets/               branding and app icons
scripts/              release helpers (version stamp, libmpv, installer art)
```
</details>

<details>
<summary>Releases and versions</summary>

Versions look like `1.1014854.2026`: `1` is the generation, the middle number is the build
(minutes since 2025, so it always grows and the updater can tell which is newer) and the last
part is the year.

Work happens on the `dev` branch; merging into `main` publishes a release by itself, with only
the apps that changed (Android, on pause, only when it is asked for). Pull request labels
(`release:desktop`, `release:android`, `sem-release`) override that. Nobody tags or stamps versions by hand: see
[docs/releasing.md](docs/releasing.md).
</details>

<details>
<summary>Self-hosting sync</summary>

Sync runs on any Supabase project, including the free tier. From a copy of this repository:

```sh
pnpm supabase link --project-ref <ref>
pnpm supabase db push --remote   # without --remote it would change a local database
pnpm supabase functions deploy tutio-signup --no-verify-jwt
pnpm supabase config push   # turns off direct sign-ups: accounts go through the throttled function
```

Then, in the project's Auth settings, set up your own SMTP server and raise the limit of emails per
hour (the push leaves it at 2). Creating an account emails a code, and Supabase's built-in mailer
only reaches the project's own team.

In Tutio, open Settings → Account and sync → "Use my own server" and paste the project URL and
publishable key. To check it all, create an account in the app and sign in on a second device.
</details>

## Connected services

Settings › Connected services links a profile to SIMKL with a short code typed on its site.
From then on the player tells it what that profile watches (title, episode, progress) and the
app brings in what was watched there. Nothing is sent before a profile connects, never from a
kids profile, and disconnecting ends the session on the service.

Trakt works the same way and is ready in the code; released versions offer it once Trakt
approves Tutio's app for everyone.

**Tutio uses Trakt but is not endorsed or certified by Trakt.** Tutio is not affiliated with
SIMKL either.

## Contributing

Issues and pull requests are welcome, especially bug reports with steps to reproduce,
translations and Linux testing. Please don't open issues asking for, or sharing, add-ons
that provide pirated content.

## License

[GPL-3.0-or-later](LICENSE). libmpv is used under the LGPL; librqbit under Apache-2.0.
Tutio is not affiliated with Stremio, Nuvio, Netflix or Apple.
