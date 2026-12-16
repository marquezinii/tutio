# Phase 1 — Foundations Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Remove the silent failures that lose state, close the CI and supply-chain gaps, and make the sync server hold large accounts, without changing what the person sees.

**Architecture:** Eleven small tasks, each with its own test and commit on `dev`. Run them in order, one at a time: tasks 1, 2 and 9 all edit `ci.yml`, and tasks 4 and 5 both edit `commands.rs`, so parallel workers would collide. Client fixes live where the bug is (`tutio-shell`, `tutio-core`, `apps/desktop`, `apps/android`, `packages/ui`); server fixes are one new Supabase migration; CI and release changes stay in `.github/` and `scripts/`. No refactors: module splits are phase 2.

**Tech Stack:** Rust 2024 (serde, reqwest 0.13, wiremock 0.6), Tauri 2 (tauri-plugin-updater), Svelte 5 + Vite 8 (vitest added here), Postgres/Supabase, GitHub Actions, Node 22 `node:test`.

**Spec:** `docs/superpowers/specs/2026-12-16-diagnostico-proxima-fase-design.md` (sections 4 and 7). Read the finding a task cites before starting it.

## Global Constraints

- Work and push on `dev`. Never merge into `main`, create `v*` tags, run `scripts/set-version.mjs` or edit version numbers (CI stamps them; merging into `main` publishes a release).
- Before every commit: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `pnpm check`, `node --test scripts/`. `clippy --workspace` needs `pwsh scripts/fetch-libmpv.ps1` once and `pnpm --filter @tutio/ui build` (the desktop app embeds `packages/ui/build`).
- Any text the person sees goes through `t("…")` in all five languages (en, pt-BR, es, fr, de) with the same keys and placeholders (`node --test scripts/i18n.test.mjs`).
- Code, comments and commit messages in English. Commit trailer: `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.
- **Needs Felipe, never done by an agent alone:** applying migrations to production (`npx supabase db push`), deploying the site (`npx wrangler deploy`) or edge functions, changing GitHub repository settings, rulesets or secrets, anything touching signing keys (`%USERPROFILE%\.tauri\tutio.key`, `tutio-android.jks`). Tasks that end in one of these stop at "ready" and list the command for him.
- Never commit add-on URLs with personal keys, `.env` files or `keystore.properties`.
- Run Java/Gradle/Android tooling from PowerShell after `. C:\Tools\env.ps1`.
- Installed apps must keep updating: nothing here may change the updater public key, the APK certificate, the app identifiers or the update feed format.

## Review Focus

1. **Saved player prefs from an older or newer app version** (a field added, removed, or with another type): every other field keeps its value; nothing resets to defaults. → Task 4 tests `a_wrong_field_keeps_the_other_player_prefs` and `unknown_fields_are_ignored`.
2. **Update download that fails halfway** (Wi-Fi drops) and the person presses "Update" again: the second attempt downloads, it never says "no pending update". → Task 6 test `a_failed_install_keeps_the_update_pending`.
3. **First sync of a big account after `mark_all_dirty`** (5,000 progress rows in 500-row batches): every batch lands in well under the statement timeout and the cap is still enforced at 20,000 live rows. → Task 8 live tests.
4. **A profile deleted on one device while another device is offline**: when the offline one syncs, the profile and its library, progress and watched rows end up deleted on the server, not orphaned. → Task 8 test `deleting_a_profile_deletes_its_rows_on_the_server`.
5. **A CI change that silently skips a job** (path filter missing a shared file): the release gate must not pass an app whose build never ran. → Task 1 test `ci_filters_cover_every_shared_path`.

---

### Task 1: CI runs every check CLAUDE.md requires

Spec 4.4: i18n test and site build not in CI; Android job without fmt/clippy; workflow token not limited; path filters out of step with `SHARED`.

**Files:**
- Modify: `.github/workflows/ci.yml`, `scripts/release-plan.mjs` (export `SHARED`), `scripts/release-plan.test.mjs`

**Interfaces:**
- Produces: `export const SHARED: readonly string[]` from `scripts/release-plan.mjs` (already the list at lines 29-40, path prefixes: a trailing `/` means a folder; only exported).

- [ ] **Step 1: Write the failing test** in `scripts/release-plan.test.mjs`:
  `test("ci_filters_cover_every_shared_path")` reads `.github/workflows/ci.yml` as text, takes the `desktop:` and `android:` filter blocks of the `dorny/paths-filter` step, and asserts each `SHARED` entry appears in both blocks, as `<prefix>**` for a folder and as the exact name for a file.
- [ ] **Step 2: Run it.** `node --test scripts/release-plan.test.mjs` → FAIL naming `assets/app-icons/**`, `package.json`, `pnpm-workspace.yaml` (or whichever are missing).
- [ ] **Step 3: Edit `ci.yml`:**
  - top level: `permissions: { contents: read }`; keep the `changes` job's own `pull-requests: read`.
  - add the missing `SHARED` globs to the `desktop` and `android` filters.
  - `ui` job: add `node --test scripts/i18n.test.mjs`.
  - `tooling` job: add `node site/build.mjs` and an actionlint step (download the release binary at a fixed version and check its SHA-256 before running it; no third-party action).
  - `android` job: add `cargo fmt --all --check` and `cargo clippy --target aarch64-linux-android -p tutio-android -p tutio-shell --all-targets -- -D warnings` before the APK build (the NDK is already set up there).
- [ ] **Step 4: Run** `node --test scripts/` → PASS. Run actionlint locally if available (see Task 2 for installing it); otherwise the CI step is the check.
- [ ] **Step 5: Commit** `CI: i18n, site and actionlint checks; Android fmt and clippy; read-only token`. Push to `dev` and confirm every job is green in the run (`gh run watch`). If the Android clippy finds warnings, fix them in this task.

### Task 2: Supply chain — actions pinned, credentials not persisted, update bot

Spec 4.4: third-party actions pinned by tag next to signing secrets.

**Files:**
- Modify: `.github/workflows/ci.yml`, `.github/workflows/release.yml`, `.github/actions/android-apk/action.yml`
- Create: `.github/dependabot.yml`
- Modify (other repo, `C:\Tools`): `toolbox.json` + `scripts\install-tools.ps1`, then `scripts\rebuild-bin.ps1`, to add actionlint as a portable tool.

- [ ] **Step 1:** Replace every `uses: owner/action@tag` (and `dtolnay/rust-toolchain@stable`) with `@<40-char SHA> # <tag>`; take each SHA with `gh api repos/<owner>/<action>/commits/<tag> --jq .sha`. For `dtolnay/rust-toolchain`, pin a SHA and pass `toolchain: stable`.
- [ ] **Step 2:** Every `actions/checkout` in `release.yml` gets `persist-credentials: false`, except a step that later pushes with the token (none today; check).
- [ ] **Step 3:** `dependabot.yml`: ecosystems `github-actions` (/), `cargo` (/), `npm` (/), weekly, grouped minor+patch, target branch `dev`.
- [ ] **Step 4: Verify** with `rg -n "uses: [^.]" .github | rg -v "@[0-9a-f]{40}"` → no output. Run `actionlint` (installed in `C:\Tools`) → no findings.
- [ ] **Step 5: Commit** `CI: actions pinned by commit, checkout without stored token, Dependabot on dev`. Commit `C:\Tools` separately in its own repo. Push and confirm CI green.

### Task 3: The release pins the desktop updater key

Spec 4.4 / bug-hunt "Left as they are": the minisign key is read from the commit being released.

**Files:**
- Modify: `scripts/verify-minisign.mjs`, `scripts/verify-minisign.test.mjs`, `.github/workflows/release.yml`

**Interfaces:**
- Produces: `export function keyBytes(publicKey: string): Buffer` (the 32 raw Ed25519 bytes of a minisign public key, base64-wrapped or not). `tutioPublicKey()` throws `"updater key changed"` when `process.env.TUTIO_MINISIGN_PUBKEY` is set and its `keyBytes` differ from those of the key in `tauri.conf.json`. Pin the full key, not the 8-byte key ID: the ID is chosen at key generation, so anyone can make a new key with the same ID.

- [ ] **Step 1: Write the failing tests** (the file already builds throwaway keys):
  - `test("tutio_key_matches_its_pin")`: with `TUTIO_MINISIGN_PUBKEY` set to the key from `tauri.conf.json`, `tutioPublicKey()` returns it.
  - `test("a_key_with_the_same_id_is_refused")`: build a throwaway key whose key-ID bytes are forced to Tutio's (`F6CF605BD0B80A4E`); point the check at a conf holding it (inject the conf path or text so the test doesn't edit the real file) with the pin set to Tutio's real key; `assert.throws(..., /updater key changed/)`. Restore the env after each test.
- [ ] **Step 2:** `node --test scripts/verify-minisign.test.mjs` → FAIL (`keyBytes` not exported).
- [ ] **Step 3:** Implement both in `scripts/verify-minisign.mjs`. Add `TUTIO_MINISIGN_PUBKEY: <the pubkey string from tauri.conf.json>` to the top-level `env` of `release.yml`, next to `APK_CERT_SHA256`, with the same comment style.
- [ ] **Step 4:** `node --test scripts/` → PASS.
- [ ] **Step 5: Commit** `Release: the updater key is pinned in the workflow like the APK certificate`.

### Task 4: One bad player pref no longer resets all of them

Spec 4.2 (high): `player_prefs` falls back to defaults when any field has another type.

**Files:**
- Modify: `crates/tutio-shell/src/commands.rs` (struct `PlayerPrefs` ~912, `player_prefs` ~945, test module `subtitle_tests` ~1994)

**Interfaces:**
- Produces: `fn parse_player_prefs(json: &str) -> PlayerPrefs` — never fails; a field that doesn't deserialize becomes `None`; invalid JSON gives `PlayerPrefs::default()` and logs once with `log::warn!`. `player_prefs(state)` calls it.

- [ ] **Step 1: Write the failing tests** in `subtitle_tests`:
  - `a_wrong_field_keeps_the_other_player_prefs`: `parse_player_prefs(r#"{"volume":"loud","subScale":1.5,"quality":"8k","subsOff":true}"#)` → `volume == None`, `sub_scale == Some(1.5)`, `quality == None`, `subs_off == Some(true)`.
  - `unknown_fields_are_ignored`: `{"newThing":1,"hwdec":false}` → `hwdec == Some(false)`.
  - `broken_json_gives_defaults`: `parse_player_prefs("{")` → every field `None`.
- [ ] **Step 2:** `cargo test -p tutio-shell a_wrong_field` → FAIL (function missing).
- [ ] **Step 3:** Implement with a field-level lenient deserializer (`#[serde(deserialize_with = "lenient")]` on each `Option` field, where `lenient` deserializes `serde_json::Value` then tries `T`, returning `None` on error). Keep `#[serde(default)]`.
- [ ] **Step 4:** `cargo test -p tutio-shell` → PASS; clippy clean.
- [ ] **Step 5: Commit** `Shell: a player setting saved with another type no longer resets the others`.

### Task 5: The page can't read or write device secrets through settings

Spec 4.2: `setting_get`/`setting_set` accept `sync.session`, `sync.url`, `sync.key`, `active_profile`.

**Files:**
- Modify: `crates/tutio-shell/src/commands.rs` (`setting_get`/`setting_set` ~595-611 and tests)

**Interfaces:**
- Consumes: `tutio_core::store::is_device_secret(key: &str) -> bool` (store.rs:168).
- Produces: `fn page_may_use_setting(key: &str) -> bool` = `!is_device_secret(key)`; both commands return `Err("not_allowed")` when it is false. Check `packages/ui/src` with `rg "setting(Get|Set)|setting_(get|set)"` first: if the UI reads any of these keys, stop and report instead of breaking it.

- [ ] **Step 1: Write the failing test** `the_page_cannot_touch_device_secrets`: `assert!(!page_may_use_setting("sync.session"))`, same for `"sync.url"`, `"sync.key"`, `"active_profile"`; `assert!(page_may_use_setting("player"))`, `assert!(page_may_use_setting("account.owner"))`.
- [ ] **Step 2:** `cargo test -p tutio-shell device_secrets` → FAIL.
- [ ] **Step 3:** Implement and guard both commands (keep the existing owner rule in `setting_set`).
- [ ] **Step 4:** `cargo test -p tutio-shell` → PASS. `pnpm ui:dev` is not enough to check this; start the desktop app (`pnpm dev`), sign in to the local stack or not, and confirm Settings, profiles and sync still work.
- [ ] **Step 5: Commit** `Shell: settings commands refuse device secrets (session, server, active profile)`.

### Task 6: A failed update download can be retried

Spec 4.2: `update_install` takes the pending update before downloading.

**Files:**
- Modify: `apps/desktop/src-tauri/src/updater.rs`

**Interfaces:**
- Produces: `struct Pending(Mutex<Option<Update>>)` gains `fn peek(&self) -> Option<Update>` (clone) and `fn clear(&self)`; `update_install` uses `peek()` before the download and `clear()` only after a successful download. A helper generic over `T: Clone` (`PendingSlot<T>`) holds the logic so it can be tested without Tauri. (Check that `tauri_plugin_updater::Update: Clone`; if it is not, keep `take()` and put the update back on the error path instead.)

- [ ] **Step 1: Write the failing test** `a_failed_install_keeps_the_update_pending`: `PendingSlot::<String>` set to `"1.2"`; run the install flow with a download closure returning `Err`; assert the slot still holds `"1.2"`; with a closure returning `Ok`, assert the slot is empty.
- [ ] **Step 2:** `cargo test -p tutio-desktop failed_install` → FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** `cargo test -p tutio-desktop` → PASS.
- [ ] **Step 5: Commit** `Desktop: a failed update download keeps the update ready to retry`.

### Task 7: Add-on answers have a size limit

Spec 4.1: `addon.rs:171` reads the whole body; with `panic = "abort"` a huge allocation closes the app.

**Files:**
- Modify: `crates/tutio-core/src/addon.rs` (`get_json` ~158), `crates/tutio-core/src/error.rs`
- Test: `crates/tutio-core/tests/client.rs`

**Interfaces:**
- Produces: `pub const MAX_ADDON_BODY: usize = 16 * 1024 * 1024;` in `addon.rs`; `Error::TooLarge(String)` (URL redacted like the other variants, message `"{} answered with more than 16 MB"`). `get_json` refuses a `Content-Length` above the limit before reading and stops reading a chunked body once it passes the limit (read with `res.chunk()` in a loop).

- [ ] **Step 1: Write the failing tests** in `tests/client.rs`:
  - `an_oversized_answer_is_refused`: wiremock serves `/catalog/movie/top.json` with a 17 MiB body; the catalog call returns `Err(Error::TooLarge(_))`.
  - `a_normal_answer_still_loads`: a 1 MiB valid catalog loads.
- [ ] **Step 2:** `cargo test -p tutio-core --test client oversized` → FAIL.
- [ ] **Step 3:** Implement; map `TooLarge` in the UI error text only if `errorText` shows raw variants (check `packages/ui/src/lib/i18n/index.svelte.ts:63`); otherwise nothing to add.
- [ ] **Step 4:** `cargo test -p tutio-core` → PASS.
- [ ] **Step 5: Commit** `Core: add-on answers over 16 MB are refused instead of read whole`.

### Task 8: Sync server — deleted profiles take their rows; the row cap runs once per batch

Spec 4.1 (high + medium): `tutio_row_cap` runs a purge and a full count per inserted row; child rows of a deleted profile stay alive on the server.

**Files:**
- Create: `supabase/migrations/20261217000000_cap_per_batch_profile_cascade.sql`
- Test: `crates/tutio-core/tests/live_sync.rs` (`#[ignore = "talks to a live backend"]`, like the others)

**Interfaces:**
- Produces (SQL):
  - `tutio_row_cap()` rewritten as a statement-level trigger function: `after insert ... referencing new table as added for each statement`, counting once per `user_id` present in `added`. Same limits as today (profiles 8/200, addons 200/2000, settings 100/200, library/progress/watched 20000/60000), same error (`P0001`, `row limit reached for <table>`). The old per-row triggers are dropped.
  - The 180-day tombstone purge runs once per statement inside the same trigger (one `delete` per `user_id` in `added`), not once per row. No `pg_cron`, no new extension in production.
  - `tutio_profile_cascade()`: `after insert or update of deleted on public.profiles for each row when (new.deleted)`: marks `library`, `progress` and `watched` rows of `(new.user_id, new.uid)` as `deleted = true` with `updated_at = new.updated_at` where their `updated_at` is older.
- [ ] **Step 1: Write the failing live tests** (run against the local stack: `npx supabase start`, then `TUTIO_LIVE_URL`/`TUTIO_LIVE_KEY` from `npx supabase status`):
  - `deleting_a_profile_deletes_its_rows_on_the_server`: device A creates a profile with 3 library items and progress, syncs; deletes the profile, syncs; a fresh device B signing in to the same account pulls no live rows for that `profile_uid`.
  - `a_push_near_the_cap_lands_quickly`: seed the account with 19,000 live progress rows (the per-row count only hurts on a big account); time one more 500-row batch: under 2 s on the local stack after the change (record the time before the change in the commit message); then push past 20,000 live rows and assert the error `row limit reached for progress`.
- [ ] **Step 2:** `cargo test -p tutio-core --test live_sync -- --ignored deleting_a_profile a_push_near_the_cap` → FAIL (rows alive; the batch over 2 s).
- [ ] **Step 3:** Write the migration; `npx supabase db reset` on the local stack.
- [ ] **Step 4:** Run all live tests: `cargo test -p tutio-core --test live_sync -- --ignored` → PASS.
- [ ] **Step 5: Commit** `Supabase: row cap once per batch; a deleted profile takes its rows with it`.
- [ ] **Step 6: Stop — needs Felipe.** Production gets it with `npx supabase db push` (linked project). Write the command and what it changes in the hand-off; do not run it.

### Task 9: The interface gets unit tests

Spec 4.3 (high): `packages/ui` has no tests.

**Files:**
- Modify: `pnpm-lock.yaml` (CI installs with `--frozen-lockfile`; it is in `SHARED`, so this push rebuilds every app), `packages/ui/package.json` (dev dependency `vitest`, script `"test": "vitest run"`), `packages/ui/vite.config.js` (`test: { include: ["src/**/*.test.ts"] }`), root `package.json` (`"test:ui": "pnpm --filter @tutio/ui test"`), `.github/workflows/ci.yml` (`ui` job runs it), `CONTRIBUTING.md` + `CONTRIBUTING.pt-BR.md` (table: "Check it with" for `packages/ui` adds `pnpm test:ui`)
- Create: `packages/ui/src/lib/playback.test.ts`, `packages/ui/src/lib/i18n/i18n.test.ts`

- [ ] **Step 1: Write the tests** (they describe today's behaviour; they should pass once vitest runs, except the two marked):
  - `streamKey`: `{infoHash:"ABC"}` → `"abc:4294967295"`; `{infoHash:"abc", fileIdx:2}` → `"abc:2"`; `{url:"https://x/y"}` → `"https://x/y"`.
  - `episodeOf`: `"tt0944947:2:5"` → `{season:2, episode:5}`; `"tt1"` → `undefined`; `"kitsu:12345:5"` → `undefined`; **`"kitsu:42:5"` → `undefined`** (fails today: spec 4.3 low; fix by treating a known non-season prefix like `kitsu:` as no season).
  - `formatTime`: `null` → `"0:00"`, `59.9` → `"0:59"`, `3725` → `"1:02:05"`, `-1` → `"0:00"`.
  - `matchLocale`: `["pt-BR"]` → `"pt-BR"`, `["pt-PT"]` → `"pt-BR"`, `["de-AT"]` → `"de"`, `["ja", "fr-CA"]` → `"fr"`, `["ja"]` → `"en"`.
  - every locale file has the same keys as `en.ts` (mirrors `scripts/i18n.test.mjs`; skip if importing the locale modules pulls in Svelte runes vitest can't run).
- [ ] **Step 2:** `pnpm --filter @tutio/ui add -D vitest` (updates the lockfile, which goes in this task's commit), then `pnpm test:ui` → all pass except `kitsu:42:5`. If `$app/navigation` can't resolve, add the `sveltekit()` plugin to the test config or `vi.mock("$app/navigation")`.
- [ ] **Step 3:** Fix `episodeOf` for `kitsu:` ids.
- [ ] **Step 4:** `pnpm test:ui` and `pnpm check` → PASS.
- [ ] **Step 5: Commit** `UI: unit tests with vitest, in CI; kitsu episode ids are not seasons`.

### Task 10: Android — no sync token moves to a new phone

Spec 4.2: `allowBackup="false"` doesn't cover device-to-device transfer on Android 12+.

**Files:**
- Create: `apps/android/src-tauri/gen/android/app/src/main/res/xml/data_extraction_rules.xml` (exclude every domain from `cloud-backup` and `device-transfer`)
- Modify: `apps/android/src-tauri/gen/android/app/src/main/AndroidManifest.xml` (`android:dataExtractionRules="@xml/data_extraction_rules"`; keep `allowBackup="false"`)

- [ ] **Step 1:** Build the emulator APK (`pnpm tauri android build --apk --debug --target x86_64` in `apps/android`, PowerShell after `. C:\Tools\env.ps1`).
- [ ] **Step 2: Verify:** `aapt2 dump xmltree --file AndroidManifest.xml <apk>` shows the attribute; install on the `tutio_phone` AVD, open the app, reach the home screen.
- [ ] **Step 3: Commit** `Android: device transfer and cloud backup exclude the app's data`. Push; the `dev` CI leaves an APK to try on a phone.

### Task 11: Site serves `/download/` with a trailing slash

Spec 4.4 (low, verified in production on 2026-12-16): `/download/` and `/download/android/` return 404.

**Files:**
- Modify: `site/wrangler.jsonc` (`run_worker_first` adds `"/download/"` and `"/download/android/"`)

- [ ] **Step 1:** `node site/build.mjs`; `npx wrangler dev` in `site/`; `curl -sI http://localhost:8787/download/` → `302` to a GitHub release asset; same for `/download/android/`.
- [ ] **Step 2: Commit** `Site: downloads also answer with a trailing slash`.
- [ ] **Step 3: Stop — needs Felipe** for `npx wrangler deploy` in `site/`; afterwards `curl -sI https://tutio.online/download/` → `302`.

---

## After the last task

- Update `docs/superpowers/specs/2026-12-16-diagnostico-proxima-fase-design.md` section 4: mark each fixed finding with its commit.
- Hand Felipe the list of steps waiting for him: production migration (Task 8), site deploy (Task 11), GitHub settings (spec section 6, item 5).
- Write the phase 2 plan from spec section 7.
