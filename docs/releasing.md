# Branches and releases

> **Resumo (pt-BR).** Trabalhe na branch `dev`. Cada push nela roda o CI. Quando estiver bom,
> abra um Pull Request de `dev` para `main` e faça o merge: o GitHub publica sozinho uma versão
> nova só dos apps que mudaram. **O Android está em pausa**: não é compilado nem publicado junto,
> só se alguém pedir ([abaixo](#android-is-on-pause)). Para escolher na mão, ponha etiquetas no PR:
> `release:desktop`, `release:android`, `release:tv` ou `sem-release` (entra na `main` sem publicar
> nada).
> Ninguém cria tag nem roda `set-version` à mão.

## Pending

- **Everything is out since 2026-12-27**: the release of that day (`v1.1044243.2026`, the first
  in beta) brought the apps up to what the server, the site and the web app have. Live with it:
  - Supabase: migration `20261223000000`, the `tutio-signup` function of 2026-12-23 (version 6;
    deploy it with `--no-verify-jwt`) and the settings and emails of `supabase/config.jsonc`
    (`pnpm supabase config diff --remote` finds none different). `enable_confirmations` **stays on**:
    without it one code, the new address's, is enough to move an account (R-SYNC-17).
  - The web app with the account page: `4ae85a15`, CI's artifact of `f1e6b6d8` (before: `59ec5933`).
  - The site: `7ebd651a` (before: `7a348878`).

  Checked live: every file of both against what was deployed, one CSP per address, 404 with
  `no-store` for missing files, the redirects to the account page, and in Chromium the site, the web
  app (opened again without internet too) and the account page's sign-in at 360 px. Before the
  release: the Windows app over the new libmpv, a film played after a broken source, and Android's
  signed build installed over the public one, with its library and profile kept.
- **With the next release**: the web app with the account page (its "Show subtitles" and the way to the
  backup say what the apps now say) and the site (its help says what automatic mode learns from; its help
  and privacy policy name the settings by their new names).
- **Still to try, with a real account**: a password changed with an emailed code, a closed tab that
  leaves the list of devices, and the account page's other screens over the live server (they pass
  over the local stack). Also an update of the installed web app from one deploy to the next.
- **Never tried on real hardware**: an Android phone (performance, sound, picture-in-picture on
  Android 8), an iPhone or Safari, installing the web app on either and its film on the lock screen,
  a sound card with more than two channels, and Trakt, SIMKL and Discord live. Known and left: on
  Android, seeking into the last subtitle line doesn't show it, and 4.0 audio may use the wrong
  speakers (Media3 gives only the channel count).
- **When an app and the web part change together** (a privacy policy that names something new, the
  account page clearing something new): the site first, then the web app, then the release, the same
  day. The site's pictures show the app as it is: `node site/shots.mjs` takes them again (look at
  them before committing).
- **Pushing to Supabase from here**: the CLI works on the local stack unless told `--remote`
  (`pnpm supabase db push --remote --dry-run`, then without it), and `config push` needs
  `RESEND_API_KEY` in its shell.
- **Going back from a web app deploy**: every visitor keeps the program now, so an earlier deploy
  only works if it has `/sw.js` too (`84e74bcb` is the first). To undo the service worker itself,
  deploy a `sw.js` that clears the caches and unregisters itself; a missing file would leave the
  old one in charge for as long as the page opens from what it kept.
- **Putting a new build of the web app live** (`app.tutio.online`: the web app at the root, the
  account page at `/account`, each with its own CSP). The files come from CI: on pushes to `dev`
  the "Web version (wasm32)" job builds them with the release builds' server and keys and keeps
  them as the `app-tutio-online` artifact for 7 days. `gh run download <run id> -n
  app-tutio-online -D site/app/dist` (an empty folder), then from `site/`, `pnpm wrangler deploy
  --config app/wrangler.jsonc`, and check with `curl -I` that `/_app/immutable/none.js` is a 404 with
  `no-store` (`site/app/worker.js`; a page open since before the deploy asks for files that are
  gone) and that `/`, `/library` and `/account` each carry
  one `Content-Security-Policy` (the app's on the first two, the account page's on the last).
  Whoever has Tutio open gets the new version once they leave it for a minute or open it again.
  To build it locally instead: `node apps/web/build.mjs`, then `node site/app/build.mjs --web`,
  with the same variables as the app builds plus `CC_`/`AR_wasm32_unknown_unknown` and
  `WASM_BINDGEN` (see `apps/web/build.mjs`). To try a build against the local stack:
  `node apps/web/serve.mjs` (http://localhost:4174). Building the account page alone (`node
  app/build.mjs` without `--web`) and deploying it would take the web app off the root.
  Cloudflare's Web Analytics injects its beacon into pages; the CSP blocks it (no analytics, by
  design), which leaves one console error. `/` asks for no changes (`no-transform`), so it only
  happens on a first visit to another address. Excluding the host in the dashboard's Web Analytics
  rules would silence it there too.
- **Phase 4 site deployed 2026-12-19** (version `1eee79df`): the daily feed count is live
  (Analytics Engine dataset `tutio_feeds`), invocation logs are off, and the site shows
  contact@tutio.online. Baseline query, a day or more later: `SELECT blob1 AS platform, count()
  AS checks FROM tutio_feeds WHERE timestamp > NOW() - INTERVAL '1' DAY GROUP BY platform` in the
  Analytics Engine SQL API. Delete this item once the baseline is in the phase 4 results doc.
- **Trakt and SIMKL: what is left.** Done 2026-12-21: both apps exist (Trakt as Development),
  their client ids are the repository secrets `TUTIO_TRAKT_CLIENT_ID` and
  `TUTIO_SIMKL_CLIENT_ID`, and both were checked against the real APIs (each hands out a device
  code; Trakt's token route takes the code without a secret). Neither app has a client secret:
  the apps talk to `auth.trakt.tv` and `api.simkl.com` directly, nothing goes through the site.
  **Trakt's Production app is asked for and not approved yet (2026-12-22), so public releases
  go out without Trakt**: `release.yml` passes an empty id to both builds, while the test builds
  of `dev` keep the Development one. Once approved: put the Production id in the secret, give
  `release.yml` its two `secrets.TUTIO_TRAKT_CLIENT_ID` back, and say in the README (the
  features' table and "Connected services") and the changelog that Trakt is in. Trakt starts every
  app as Development (only its owner and up to 16 added people can connect) and approves
  Production as a separate app with its own client id: ask for it on the app's page
  (app.trakt.tv › Settings › Your API Apps › Tutio › Production access), then replace
  `TUTIO_TRAKT_CLIENT_ID` with the Production id. Released builds keep the id they were built
  with. Mind Trakt's clean-up: an app registration with no use for 30 days in a row, or used only
  for testing in its first 30 days, is deleted. The notice Trakt's policy requires ("Tutio uses
  Trakt but is not endorsed or certified by Trakt") is in Settings › Connected services, the
  README's Connected services section and the privacy pages; it also goes in any store
  description that names Trakt. For a new app or a rotation:
  1. Trakt: create an API app at app.trakt.tv › Settings › Your API Apps, named "Tutio",
     redirect URI `urn:ietf:wg:oauth:2.0:oob` (unused by the device flow), allowed origin
     `https://app.tutio.online` (the browser version). Its **Client ID** is the repository
     secret `TUTIO_TRAKT_CLIENT_ID`.
  2. SIMKL: create an **AUTH V2** app at simkl.com/settings/developer, type "Mobile, desktop &
     browser apps" (fixed at creation; it allows the device flow the apps use and the browser
     redirect the web version will), named "Tutio", homepage `https://tutio.online`, redirect
     URL `https://app.tutio.online/simkl/callback` (reserved for the web version). Its
     **Client ID** is the repository secret `TUTIO_SIMKL_CLIENT_ID`.
  3. To try locally: `TUTIO_TRAKT_CLIENT_ID=<id> TUTIO_SIMKL_CLIENT_ID=<id> pnpm dev`.
- **Optional: an Environment for the signing secrets.** The keys only reach the `*-sign` jobs
  and CI's `updater-signer` now; a GitHub Environment limited to `main` holding
  `TAURI_SIGNING_*` and `ANDROID_KEY*` would also keep them from a workflow edited on another
  branch (and from CI's own two jobs on `dev`). GitHub settings: yours.
- **Dependabot now opens Gradle PRs** (Media3, the FFmpeg decoder): each one needs
  `node scripts/third-party-notices.mjs` run on it before CI passes.

- **Decide on Android developer verification** when the app comes off its pause
  ([below](#android-is-on-pause)), or once Google sets the day of its 2027 global rollout. Since
  2026-09-30 Google enforces it only for installs from a few partner stores; sideloaded APKs
  like Tutio's aren't affected yet. Once it reaches all sources, installing *or updating* an
  unregistered app fails unless the person turns on the "advanced flow" (developer mode, a
  restart, a 24 h wait) or uses ADB
  ([FAQ](https://developer.android.com/developer-verification/guides/faq)). Registering takes
  a full-distribution account in the Android Developer Console (US$ 25 once, government ID) and
  claiming `app.tutio.android` with the release key (`APK_CERT_SHA256` in
  `.github/actions/android-sign/action.yml`); the
  free limited account covers only 50 devices. The maintainer's call (F-Droid argues against
  registering). Until then the app shows `unverified` in Settings if Android blocks an update.

Delete each item once it's done.

## Android is on pause

Since 2026-12-31, by the maintainer's decision: work goes to Windows and to the browser version, which
is what phones use meanwhile. The app stays where it is: its last release can be downloaded and keeps
working, its feed is carried over by every release, and `apps/android` isn't touched except for a
serious fix or to keep the workspace compiling after a change in shared code.

What the pause does:

- **Releases**: Android never ships by itself (`PAUSED` in `scripts/release-plan.mjs`). It takes somebody
  naming it: the PR label `release:android` (with `release:desktop`, if Windows ships too), or
  its tick in a manual run.
- **CI**: nothing builds, tests or signs it (`ANDROID_PAUSED` in `.github/workflows/ci.yml`), a change in
  `apps/android` included, so `dev` leaves no APK.
- **Dependabot**: no Gradle pull requests (`open-pull-requests-limit: 0` in `.github/dependabot.yml`).
- **Site, READMEs, help**: they offer the browser first on a phone and say the app is on pause.

The last commit whose Android jobs all passed before it is `a24a9aa4`: shared code changed since then may
have broken the Android build with nobody told.

**A serious fix while on pause**: turn both switches off (CI then builds and tests the app), release, and
turn them on again.

**Taking it off the pause** (when there is demand for the app, or to put it on the Play Store):

1. `PAUSED = []` and `ANDROID_PAUSED: "false"` (`release-plan.test.mjs` fails while they disagree), and take
   `open-pull-requests-limit` out of the Gradle entry.
2. Get CI green (`SoundTest.kt` counts 27 sound cases and lists three modes, twice; since Even volume there
   are 36 and four), then go through the emulator flow (`apps/android/maestro/smoke.yaml`) and a real phone.
3. Decide on developer verification (under Pending): registering costs US$ 25 and an ID, with or
   without the Play Store. The store asks for more: 12 testers for 14 days on a new personal account, an
   AAB, and a build without the updater.
4. Put the texts back: the site (`site/build.mjs`, `site/src/help.mjs`, `site/src/style.css`), both READMEs,
   `CONTRIBUTING.md`, `CLAUDE.md` and this page.

## The two branches

| Branch | What it is | What GitHub does on every push |
|---|---|---|
| `dev` | Work in progress: every round of changes lands here | CI (tests, lint, builds). When the Android jobs run ([on pause](#android-is-on-pause)), they leave a **signed APK** under the run's *Artifacts* (`tutio-android-<version>`), installable over the public app: it is signed with the production key, so any `dev` artifact is a valid update over it (accepted risk; the Play Store would need an AAB, a build without the updater and another signature). Pull requests get only `tutio-android-<version>-unsigned`, which phones won't install |
| `main` | What people have | CI, then **Release** (below) |

Day to day:

```bash
git switch dev
# …work, commit, push as often as you like…
git push
```

What people will notice goes in `CHANGELOG.md`, under the release being prepared, in the same commit.
It keeps that release and the one before it, in few words: older ones leave the file (they stay on
GitHub's releases page and in git history).

When `dev` is ready, open a pull request from `dev` into `main`
(`gh pr create --base main --head dev --fill`) and merge it. That merge is the release.
Pushing straight to `main` also releases, so small fixes can go either way.

After a release, bring `dev` up to date if `main` got anything `dev` doesn't have:
`git switch dev && git merge main && git push`.

## What a release ships

`scripts/release-plan.mjs` decides, first rule that applies wins:

1. **Manual run** (Actions › Release › *Run workflow*): the apps ticked in the form. Tick
   *dry run* to build, sign and check everything without publishing (the draft is deleted at the
   end): `gh workflow run release.yml -f desktop=true -f android=true -f dry-run=true`. A dry
   run's draft is tagged `v<version>-dry-run`, so it never shares a tag with a real release
   running at the same time.
   Only a release builds the Windows installer, so this is also where its size limit (45 MB)
   is checked; worth a dry run before merging a change that adds weight (a new library, a
   bigger libmpv). The APK's limit (25 MB) is checked whenever CI builds it.
2. **`[skip release]`** in the merge/commit message's subject line (its first line) or on a line
   of its own in it, anywhere in the merged PR's title, or the PR label **`sem-release`**:
   nothing. Quoted inside a sentence of a commit body it doesn't count: a squash merge of `dev`
   carries every commit's body, and those may talk about the token. The workflow doesn't read
   the PR's description apart from the commit message.
3. PR labels **`release:desktop`**, **`release:android`**, **`release:tv`**: exactly those.
4. Otherwise **the files changed since each app's last release** (the release its feed points
   at, so a release that shipped only Android doesn't hide earlier Windows changes). An app on
   pause, like Android now, is left out here: only rules 1 and 3 ship it:

| Changed | Ships |
|---|---|
| `apps/desktop/`, `crates/tutio-player/`, `scripts/fetch-libmpv.ps1` | Windows |
| `apps/android/` | Android (on pause: nothing by itself) |
| `apps/tv/` | TV (once it has a release job; until then it is listed as skipped) |
| `packages/ui/`, `crates/tutio-core/`, `crates/tutio-shell/`, `crates/tutio-stream/`, `assets/app-icons/`, `Cargo.toml`, `Cargo.lock`, `package.json`, `pnpm-lock.yaml`, `pnpm-workspace.yaml`, `.node-version`, `rust-toolchain.toml` | every app |
| anything else (any `.md`, even inside an app's folder; `site/`, `.github/`, `scripts/`, `supabase/`) | nothing |

The rules are tested in `scripts/release-plan.test.mjs` (`node --test scripts/release-plan.test.mjs`).

## How the Release workflow works

`.github/workflows/release.yml`, on every push to `main` (manual runs too, and only from `main`):

1. **plan**: waits for CI on the same commit (a red or cancelled CI ships nothing; on `main` CI
   runs every job, not only those for what changed, except those of an app on pause and the live
   sync tests, which run on `dev`; there the live TMDB check alone may fail without failing the run, so a TMDB outage
   can't hold back a release), checks the
   commit is still the tip of `main` (re-running an old run publishes nothing), runs the rules above, picks the version (`scripts/set-version.mjs`:
   `1.<minutes since 2025-01-01 UTC>.<year>`, always growing, so updaters can tell which is
   newer) and opens a **draft** release `v<version>` with notes for what ships.
2. **windows** (if Windows ships): stamps the version and builds the installer without any
   signing key (`tauri build --ci --no-sign`), checks its size (45 MB) and hands it to the next
   job as a build artifact.
3. **windows-sign**: downloads the installer and signs it for the updater with
   `scripts/sign-minisign.mjs` (`TAURI_SIGNING_PRIVATE_KEY`), the way `tauri signer sign
   --app-version` does: the signature names the version, which the app's updater requires
   (`requireSignedVersion`). The signature is checked against the pinned public key
   (`scripts/verify-minisign.mjs`), then `scripts/desktop-feed.mjs` checks it again, signed
   version included, writes `latest.json`, and the installer, its `.sig` and the feed are
   uploaded.
4. **android** (if Android ships): `.github/actions/android-apk` stamps the version (the build
   number becomes the `versionCode`) and builds the arm64 APK, unsigned.
5. **android-sign**: `.github/actions/android-sign` signs the APK with the runner's `apksigner`
   (after `zipalign`), checks it carries the pinned certificate (`APK_CERT_SHA256` in that
   action), 16 KB alignment and the 25 MB limit; then `scripts/android-feed.mjs` writes
   `latest-android.json` (version, URL, SHA-256) and both are uploaded.
6. **publish**: every feed that didn't ship is copied from the previous release, unchanged,
   then the draft is published and marked *Latest* (refused if a newer release exists).

Why step 6 matters: installed apps poll `latest.json` (Windows) and `latest-android.json`
(Android). Windows asks tutio.online (which relays `releases/latest/download/…` and counts
requests per platform) and GitHub only when the site fails; Android asks GitHub and the site
and takes the newest, GitHub winning a tie, and a release APK must be one of this project's
release files. tutio.online's `/download` routes read the same feeds. A release
that ships only Android still carries the Windows feed from before, which points at the old
installer with the old version, so PCs see nothing new and phones update.

If any build fails, nothing is published: only a draft is left behind (delete it from the
Releases page, fix, push again). Each app's installer only holds that app: the Windows setup
bundles libmpv and nothing from Android, and the APK holds nothing from Windows.

The version numbers in the repository's `Cargo.toml` and `package.json` files are only for
local builds. Releases (and `dev` APKs) stamp their own version in CI and never commit it back.

## If a release goes out broken

Installed apps never go back to an older version: the Windows updater and the Android update
check only move forward. So a broken release is fixed by releasing again:

1. On `dev`, revert the commit that broke it (`git revert <sha>`) or fix it, and push. Wait for
   CI to pass.
2. Merge `dev` into `main`. The Release workflow publishes a new version of the apps that
   changed, and every installed copy updates to it.
3. If the broken build can't update itself any more, say so in the release notes and on the
   site: people reinstall from tutio.online/download. Updates are silent, so this is the case
   when it crashes or hangs before its first check (2 s after it opens on Windows, 45 s on
   Android). A build that only can't open the data (a migration that fails) still updates: it
   looks while it says so (R-UPD-7). A Windows build that looks but never closes cleanly still updates: a package left
   waiting installs as Tutio opens, the second time it is found (`docs/atualizacao-windows.md`).

Marking an older release as **Latest** on GitHub only changes what new downloads get (the site's
download links and new installs). Apps already on the broken version stay there until a newer
release exists. Don't delete the broken release: its feed is what installed apps compare against.

Don't delete any release whose APK a feed still points to either. A release that didn't change
an app copies that app's feed from the previous release, URL included, so the newest
`latest-android.json` may point at an APK in an older release; deleting it leaves every phone
failing to download until the next Android release.

## Signing keys never meet the build

The signing keys can never be replaced (installed apps only accept updates signed with them), so
no job that holds one runs code the project doesn't own. The builds (pnpm, vite and its plugins,
cargo with every crate's `build.rs` and proc-macros, Gradle and its plugins) run without the
keys and upload what they made; the `*-sign` jobs check out only the few files they read, run
Node and the Android SDK's signer, and nothing else. CI's `android-sign` (pushes only) does the
same for the phone test builds, and its `updater-signer` tries the Windows key on a throwaway
file. `scripts/workflow-secrets.test.mjs` fails if a job that sees `TAURI_SIGNING_*` or
`ANDROID_KEY*` also installs packages, runs cargo, Gradle or `tauri build`, directly or through
one of `.github/actions`.

## Secrets the workflows use

| Secret | For |
|---|---|
| `TAURI_SIGNING_PRIVATE_KEY`, `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | Windows updater signature (public key in `apps/desktop/src-tauri/tauri.conf.json`). Only two jobs see them: `release.yml`'s `windows-sign` and CI's `updater-signer`, which signs a throwaway file on pushes that touch the signer |
| `ANDROID_KEYSTORE_B64`, `ANDROID_KEYSTORE_PASSWORD`, `ANDROID_KEY_ALIAS` | APK signature. Phones only accept updates signed with the same key. Only the `android-sign` jobs (CI and Release) see them |
| `TUTIO_SUPABASE_URL`, `TUTIO_SUPABASE_KEY` | Official sync backend baked into the apps |
| `TUTIO_TRAKT_CLIENT_ID`, `TUTIO_SIMKL_CLIENT_ID` | The Trakt and SIMKL apps' public client ids, baked into both apps (Settings › Connected services). Without one, that service isn't offered. Neither app has a client secret |
| `TUTIO_DISCORD_APP_ID` | The Discord application's public id, baked into the Windows app (Settings › Connected services, "Show what I'm watching on Discord"). Without it the switch isn't offered |
| `TUTIO_TMDB_TOKEN` | TMDB "API Read Access Token" (themoviedb.org › Settings › API) baked into the apps: official titles, synopses, posters and logos in the app's language. Without it the apps show the add-ons' data. Locally, set the same variable before `pnpm dev` / a build, or at run time, to try it |

The keys themselves live outside the repository (the maintainer keeps them backed up). Losing
the Windows key stops installed PCs from updating; losing the Android key means phones have to
uninstall and reinstall.

## Adding the TV app later

1. Build it in `apps/tv` like the other apps.
2. Add a `tv` job to `release.yml` that builds its package without any key, and a `tv-sign` job
   that signs it, uploads it with a feed (the signing rule above applies), then add both to
   `publish`'s `needs` and the feed's name to the loop in `publish`.
3. Add `"tv"` to the default `buildable` list in `scripts/release-plan.mjs` and update its test.
