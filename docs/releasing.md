# Branches and releases

> **Resumo (pt-BR).** Trabalhe na branch `dev`. Cada push nela roda o CI e deixa um APK de
> teste para baixar (aba Actions › execução › Artifacts). Quando estiver bom, abra um Pull
> Request de `dev` para `main` e faça o merge: o GitHub publica sozinho uma versão nova só dos
> apps que mudaram. Para escolher na mão, ponha etiquetas no PR: `release:desktop`,
> `release:android`, `release:tv` ou `sem-release` (entra na `main` sem publicar nada).
> Ninguém cria tag nem roda `set-version` à mão.

## Pending

- **Do not merge `dev` into `main` yet (2026-12-20 feature round).** A merge releases, and this
  round's apps link to `tutio.online/account` for PINs, kids profiles, the family lock, the
  password and deleting the account. Merge only after, in order: the Supabase steps below, the
  account page on `app.tutio.online` and the site's `/account` redirect are live (spec
  `docs/superpowers/specs/2026-12-20-conta-no-site-design.md`). Pushing `dev` is safe: the
  new app reads the hosted schema without the new columns (`select=*`, defaults) and never
  sends `pin`/`kids`; lists stay on the device until their table exists.
- **Supabase for profile PINs, kids profiles, lists and sign-in codes** (from the
  `worktree-agent-a75e88422137603cd` round; nothing deployed yet). With the maintainer's OK,
  before the app release that uses them and before the account page that writes `pin`/`kids`:
  1. `pnpm supabase db push`: applies `20261220000000_profile_pin.sql`,
     `20261220010000_kids_profiles.sql` and `20261220020000_custom_lists.sql`, in that order.
     Apps already installed keep working (they never read the new columns or tables).
  2. `pnpm supabase functions deploy tutio-signup`: answers the account page's CORS
     preflight (`https://app.tutio.online`). Check it afterwards (the local stack's gateway
     answers preflights itself, so only production shows the function's own answer):
     `curl -i -X OPTIONS https://ehrwblyhccstarumjtar.supabase.co/functions/v1/tutio-signup -H
     "Origin: https://app.tutio.online" -H "Access-Control-Request-Method: POST"` must name
     that origin in `Access-Control-Allow-Origin`.
  3. In a shell with `RESEND_API_KEY` exported: `pnpm supabase config push`, which adds the
     `magic_link` email (`supabase/templates/magic_link.html`) used by "Get a code by email
     instead". Check its diff before confirming: it pushes the whole auth config.
  Then the account page (app.tutio.online, next item), then the merge that publishes the apps.
- **The account page and the site's redirect** (`site/app`, `site/worker.js`; nothing deployed
  yet). With the maintainer's OK, after the Supabase steps above and before the merge:
  1. **App host first.** In a shell with the sync server the apps embed (the same values as
     the `TUTIO_SUPABASE_URL` and `TUTIO_SUPABASE_KEY` secrets; the key is the publishable
     one): `TUTIO_SUPABASE_URL=https://ehrwblyhccstarumjtar.supabase.co
     TUTIO_SUPABASE_KEY=<publishable key> node site/app/build.mjs`, then
     `pnpm wrangler deploy --config app/wrangler.jsonc` (the script runs in `site/`). It
     creates the Worker `tutio-app`; its `custom_domain` route makes the DNS record and the
     certificate for `app.tutio.online` by itself, so check first that the zone has no other
     record for `app` (Cloudflare refuses the custom domain over an existing one).
     Check: `curl -sI https://app.tutio.online/account` shows `X-Robots-Tag: noindex` and a
     `Content-Security-Policy` whose `connect-src` names the Supabase origin;
     `curl -s https://app.tutio.online/robots.txt` disallows all; signing in with a real
     account works and the browser console shows no CSP error.
  2. **Then the site:** `node site/build.mjs`, then `pnpm wrangler deploy`. Check:
     `curl -sI https://tutio.online/account -H "Accept-Language: en"` answers 302 to
     `https://app.tutio.online/account?lang=en`, `/conta` to `?lang=pt-BR`, and
     `https://tutio.online/llms.txt` is there. The site goes after the app host: its menu and
     help link to `/conta`, which must land on a live page.
  3. Only then merge `dev` into `main` (the apps' "Manage on tutio.online" opens
     `https://tutio.online/account`).
- **Phase 4 site deployed 2026-12-19** (version `1eee79df`): the daily feed count is live
  (Analytics Engine dataset `tutio_feeds`), invocation logs are off, and the site shows
  contact@tutio.online. Baseline query, a day or more later: `SELECT blob1 AS platform, count()
  AS checks FROM tutio_feeds WHERE timestamp > NOW() - INTERVAL '1' DAY GROUP BY platform` in the
  Analytics Engine SQL API. Delete this item once the baseline is in the phase 4 results doc.
- **GitHub repository description**: still says "for Windows"; the product spec's promise covers
  Windows and Android (spec requirement P-1).

- **Optional: an Environment for the signing secrets.** The keys only reach the `*-sign` jobs
  now; a GitHub Environment limited to `main` holding `TAURI_SIGNING_*` and `ANDROID_KEY*`
  would also keep them from a workflow edited on another branch. GitHub settings: yours.
- **Dependabot now opens Gradle PRs** (Media3, the FFmpeg decoder): each one needs
  `node scripts/third-party-notices.mjs` run on it before CI passes.

The desktop updater signer (`scripts/sign-minisign.mjs`, used by `windows-sign`) was checked
with the real key on 2026-12-19: CI's `updater-signer` job signs a throwaway file with it on
every push that touches the release tooling and only passes when the signature verifies
against the pinned key. The first real release through `windows-sign` is still the first run of
that job; a dry run beforehand (`gh workflow run release.yml --ref main -f desktop=true -f
android=true -f dry-run=true`) costs nothing.

Supabase production is at migration `20261219040000` with the `tutio-signup` function of
2026-12-19: the first item above is waiting.
- **Decide on Android developer verification before its 2027 global rollout.** Since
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

## The two branches

| Branch | What it is | What GitHub does on every push |
|---|---|---|
| `dev` | Work in progress: every round of changes lands here | CI (tests, lint, builds). The Android jobs leave a **signed APK** under the run's *Artifacts* (`tutio-android-<version>`), installable over the public app. Pull requests get only `tutio-android-<version>-unsigned`, which phones won't install |
| `main` | What people have | CI, then **Release** (below) |

Day to day:

```bash
git switch dev
# …work, commit, push as often as you like…
git push
```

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
   bigger libmpv). The APK's limit (25 MB) is checked on every push.
2. **`[skip release]`** in the merge/commit message's subject line (its first line) or on a line
   of its own in it, anywhere in the merged PR's title, or the PR label **`sem-release`**:
   nothing. Quoted inside a sentence of a commit body it doesn't count: a squash merge of `dev`
   carries every commit's body, and those may talk about the token. The workflow doesn't read
   the PR's description apart from the commit message.
3. PR labels **`release:desktop`**, **`release:android`**, **`release:tv`**: exactly those.
4. Otherwise **the files changed since each app's last release** (the release its feed points
   at, so a release that shipped only Android doesn't hide earlier Windows changes):

| Changed | Ships |
|---|---|
| `apps/desktop/`, `crates/tutio-player/`, `scripts/fetch-libmpv.ps1` | Windows |
| `apps/android/` | Android |
| `apps/tv/` | TV (once it has a release job; until then it is listed as skipped) |
| `packages/ui/`, `crates/tutio-core/`, `crates/tutio-shell/`, `crates/tutio-stream/`, `assets/app-icons/`, `Cargo.toml`, `Cargo.lock`, `package.json`, `pnpm-lock.yaml`, `pnpm-workspace.yaml`, `.node-version`, `rust-toolchain.toml` | every app |
| anything else (any `.md`, even inside an app's folder; `site/`, `.github/`, `scripts/`, `supabase/`) | nothing |

The rules are tested in `scripts/release-plan.test.mjs` (`node --test scripts/release-plan.test.mjs`).

## How the Release workflow works

`.github/workflows/release.yml`, on every push to `main` (manual runs too, and only from `main`):

1. **plan**: waits for CI on the same commit (a red or cancelled CI ships nothing; on `main` CI
   runs every job, not only those for what changed; there the live TMDB check alone may fail
   without failing the run, so a TMDB outage can't hold back a release), checks the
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
   when it crashes or hangs in its first 45 s (the first check), or, on Windows, when it never
   closes cleanly (the update installs as Tutio closes).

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
same for the phone test builds. `scripts/workflow-secrets.test.mjs` fails if a job that sees
`TAURI_SIGNING_*` or `ANDROID_KEY*` also installs packages, runs cargo, Gradle or `tauri build`,
directly or through one of `.github/actions`.

## Secrets the workflows use

| Secret | For |
|---|---|
| `TAURI_SIGNING_PRIVATE_KEY`, `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | Windows updater signature (public key in `apps/desktop/src-tauri/tauri.conf.json`). Only `release.yml`'s `windows-sign` job sees them |
| `ANDROID_KEYSTORE_B64`, `ANDROID_KEYSTORE_PASSWORD`, `ANDROID_KEY_ALIAS` | APK signature. Phones only accept updates signed with the same key. Only the `android-sign` jobs (CI and Release) see them |
| `TUTIO_SUPABASE_URL`, `TUTIO_SUPABASE_KEY` | Official sync backend baked into the apps |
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
