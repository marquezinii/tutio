# Branches and releases

> **Resumo (pt-BR).** Trabalhe na branch `dev`. Cada push nela roda o CI e deixa um APK de
> teste para baixar (aba Actions › execução › Artifacts). Quando estiver bom, abra um Pull
> Request de `dev` para `main` e faça o merge: o GitHub publica sozinho uma versão nova só dos
> apps que mudaram. Para escolher na mão, ponha etiquetas no PR: `release:desktop`,
> `release:android`, `release:tv` ou `sem-release` (entra na `main` sem publicar nada).
> Ninguém cria tag nem roda `set-version` à mão.

## Pending after the next release

The next release needs one manual step after the apps are published. Delete this section once it's done.

- **Deploy the sign-up by emailed code:** run `npx supabase functions deploy tutio-signup --no-verify-jwt`, ideally a day or so after the release.
  - Apps from before `e2c13c1` can't finish a sign-up against it, so it can't go before the apps.
  - Nothing in CI deploys Supabase functions.
  - Everything it needs is already in production: the migration, Resend SMTP and the templates.

Not tied to a release, also waiting for the maintainer (CI deploys none of it):

- **Supabase:** `npx supabase db push` for `20261217000000_cap_per_batch_profile_cascade.sql`
  (a deleted profile takes all its rows, the cap counts once per batch) and
  `20261218000000_cap_revives_and_races.sql` (revived rows and concurrent pushes count against
  the cap), and
  `npx supabase config push` for `otp_expiry` 900 s. Both are safe for apps already installed.
- **Supabase, with this round:** `20261219000000_byte_budget_signup_resends.sql` (a byte budget
  per account next to the row caps; deletion markers keep only their key; `profile_uid` at most
  64 characters; sign-up resends counted per address) and `otp_length` 8 in `config.jsonc`
  (same `config push`). Before pushing, check no account is already over a budget:
  `select user_id, sum(pg_column_size(t.*)) from public.library t group by 1 order by 2 desc limit 5`
  (and the same for progress, watched, addons, settings, profiles). The new `tutio-signup` works
  with or without the migration.
- **Site:** `node site/build.mjs`, then `npx wrangler deploy` in `site/` (Android in the FAQ,
  HSTS, the script hash in the CSP).

## The two branches

| Branch | What it is | What GitHub does on every push |
|---|---|---|
| `dev` | Work in progress: every round of changes lands here | CI (tests, lint, builds). The Android job leaves a **signed APK** under the run's *Artifacts*, installable over the public app |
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
   *dry run* to build and check everything without publishing (the draft is deleted at the end):
   `gh workflow run release.yml -f desktop=true -f android=true -f dry-run=true`.
   Only a release builds the Windows installer, so this is also where its size limit (45 MB)
   is checked; worth a dry run before merging a change that adds weight (a new library, a
   bigger libmpv). The APK's limit (25 MB) is checked on every push.
2. **`[skip release]`** in the merge message or in the merged PR's title, or the PR label
   **`sem-release`**: nothing.
3. PR labels **`release:desktop`**, **`release:android`**, **`release:tv`**: exactly those.
4. Otherwise **the files changed since each app's last release** (the release its feed points
   at, so a release that shipped only Android doesn't hide earlier Windows changes):

| Changed | Ships |
|---|---|
| `apps/desktop/`, `crates/tutio-player/`, `scripts/fetch-libmpv.ps1` | Windows |
| `apps/android/` | Android |
| `apps/tv/` | TV (once it has a release job; until then it is listed as skipped) |
| `packages/ui/`, `crates/tutio-core/`, `crates/tutio-shell/`, `crates/tutio-stream/`, `assets/app-icons/`, `Cargo.toml`, `Cargo.lock`, `package.json`, `pnpm-lock.yaml`, `pnpm-workspace.yaml` | every app |
| anything else (any `.md`, even inside an app's folder; `site/`, `.github/`, `scripts/`, `supabase/`) | nothing |

The rules are tested in `scripts/release-plan.test.mjs` (`node --test scripts/release-plan.test.mjs`).

## How the Release workflow works

`.github/workflows/release.yml`, on every push to `main` (manual runs too, and only from `main`):

1. **plan**: waits for CI on the same commit (a red or cancelled CI ships nothing; on `main` CI
   runs every job, not only those for what changed), checks the
   commit is still the tip of `main` (re-running an old run publishes nothing), runs the rules above, picks the version (`scripts/set-version.mjs`:
   `1.<minutes since 2025-01-01 UTC>.<year>`, always growing, so updaters can tell which is
   newer) and opens a **draft** release `v<version>` with notes for what ships.
2. **windows** (if Windows ships): stamps the version, builds and signs the installer
   (`TAURI_SIGNING_PRIVATE_KEY`), checks the signature against the app's public key
   (`scripts/verify-minisign.mjs`), writes `latest.json` (`scripts/desktop-feed.mjs`) and
   uploads the installer, its `.sig` and the feed.
3. **android** (if Android ships): `.github/actions/android-apk` stamps the version (the build
   number becomes the `versionCode`), builds and signs the arm64 APK, checks it carries the
   pinned certificate (`APK_CERT_SHA256` in the workflow), then
   `scripts/android-feed.mjs` writes `latest-android.json` (version, URL, SHA-256).
4. **publish**: every feed that didn't ship is copied from the previous release, unchanged,
   then the draft is published and marked *Latest* (refused if a newer release exists).

Why step 4 matters: installed apps poll `releases/latest/download/latest.json` (Windows) and
`latest-android.json` (Android), and tutio.online's `/download` routes read the same feeds. A release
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

## Secrets the workflows use

| Secret | For |
|---|---|
| `TAURI_SIGNING_PRIVATE_KEY`, `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | Windows updater signature (public key in `apps/desktop/src-tauri/tauri.conf.json`) |
| `ANDROID_KEYSTORE_B64`, `ANDROID_KEYSTORE_PASSWORD`, `ANDROID_KEY_ALIAS` | APK signature. Phones only accept updates signed with the same key |
| `TUTIO_SUPABASE_URL`, `TUTIO_SUPABASE_KEY` | Official sync backend baked into the apps |

The keys themselves live outside the repository (the maintainer keeps them backed up). Losing
the Windows key stops installed PCs from updating; losing the Android key means phones have to
uninstall and reinstall.

## Adding the TV app later

1. Build it in `apps/tv` like the other apps.
2. Add a `tv` job to `release.yml` that uploads its package and a feed, and add the feed's name
   to the loop in `publish`.
3. Add `"tv"` to the default `buildable` list in `scripts/release-plan.mjs` and update its test.
