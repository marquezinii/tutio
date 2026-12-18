# Characterization round, December 2026

A pass over the whole project on 2026-12-18 that pins **current behaviour** with tests where it
was load-bearing and untested: public contracts (sync rows, the backup file, the commands the
UI sends, the updater feeds, tutio.online's routes), business rules (library, deletions,
catalog selection, profiles), integrations (add-on HTTP, TMDB ids, GitHub feeds) and their
error paths. No production code changed. Behaviour that looks wrong was **not** pinned: it is
written as a skipped test asserting the correct behaviour and listed under *Suspected bugs*.

## Suites, before and after

| Suite | Before | After |
|---|---|---|
| `cargo test --workspace` | 203 passed, 10 ignored | 250 passed, 10 ignored |
| `pnpm test:ui` (Vitest) | 62 passed (15 files) | 103 passed, 1 skipped (20 files) |
| `node --test "scripts/*.test.mjs"` | 37 passed | 53 passed, 1 skipped |
| `pnpm --filter @tutio/ui e2e` (Playwright) | 3 passed | 3 passed |
| `pnpm check` | 0 errors | 0 errors |
| `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` | clean | clean |

The 10 ignored Rust tests are `tests/live_sync.rs` (needs the local Supabase stack). It was not
run: nothing in sync or `supabase/` changed.

## What is now pinned

| Area | File | Behaviour |
|---|---|---|
| Account flows | `crates/tutio-core/tests/auth_flows.rs` (fake GoTrue) | The request each step sends (token grants, the sign-up function, verify, user, recover, logout, account deletion); a weak or too-long password refused before anything is sent; sign-up waits for the emailed code, older servers sign in at once; the function sets the first password, is tried twice, then the user endpoint; a refused code is neither retried nor worked around; resetting to the same password succeeds; sign-out is `scope=local`; which answer becomes which `err.*` code, and a dead refresh counts as an auth failure |
| Sync wire | `crates/tutio-core/src/sync/wire.rs` | Row field names are the server's columns; the saved sign-in reads back (camelCase); a token is refreshed with ≤ 2 min left; the outbox counts every table |
| Backup file | `crates/tutio-core/src/store/model.rs` | camelCase shape, missing optional parts tolerated, a file without `addons` or `profiles` refused; "finished" from 92 %, never with an unknown duration |
| Local library | `crates/tutio-core/src/store/library.rs` | Newest first; imported dates kept, `0` = now; re-adding updates the name, keeps poster, first date and type; removal leaves a tombstone and re-adding clears it; lists are per profile; removing an absent title still records a deletion |
| Deletions and clocks | `crates/tutio-core/src/store/mod.rs` | A change and a deletion are dated after what they replace even when another device's clock runs ahead; which settings are device secrets |
| Catalogs | `crates/tutio-core/src/aggregate.rs` | Home board: catalogs that need nothing, in add-on order; Explore: also those needing only a genre it can offer; the `AddonResult` JSON the UI reads; the add-on's address taken out of errors |
| Add-on protocol | `crates/tutio-core/src/addon.rs`, `tests/client.rs` | Manifest fallbacks for types and id prefixes; ids can't escape their path; repeated episodes listed once; catalog pages keep repeats (paging); the `?key=` goes with every request and never shows in errors; non-JSON answers are parse errors, `{}` is no streams; installing a non-manifest fails; a slow search catalog gives up after its limit |
| Errors | `crates/tutio-core/src/error.rs` | Only scheme, host and port of an address are ever shown; every known dead-session code |
| TMDB | `crates/tutio-shell/src/commands/localize.rs` | Where TMDB's id comes from without the network, in order; answers keyed by TMDB id and language |
| Sync status | `crates/tutio-shell/src/state.rs` | Failure keeps the last good date, a refused sign-in asks for a new one, success clears both; JSON for Settings |
| tutio.online | `site/worker.js` → `scripts/site-worker.test.mjs` | Feeds relayed with CORS and a 5-minute cache; 404/5xx/HTML/unreachable feeds give 502 and are never cached; `/download[/android]` (with trailing slashes) redirect only to this project's release files, else to the releases page; everything else is a static page |
| Release scripts | `scripts/release-scripts.test.mjs` | `set-version.mjs` stamps every file (and the Android versionCode), refuses anything but `1.<build>.<year>` and writes nothing then; `android-feed.mjs` and `desktop-feed.mjs` write the feeds, refuse unsigned or wrongly signed installers. Each runs from a copy in a temporary tree: the repository's files are never touched |
| UI ↔ backend | `packages/ui/src/lib/api.test.ts` | Arguments each command gets (mpv yes/no, whole non-negative ms, nulls for missing values, the app's language on sign-in), updates held before opening a link, unset preferences read as `{}`, cached pages forgotten after add-on changes and imports |
| Profiles | `packages/ui/src/lib/session.test.ts` | Avatars drawn for profiles without one, a lone profile counts as chosen, a failed switch reloads, rethrows and keeps the current profile |
| Player prefs | `packages/ui/src/lib/playerPrefs.test.ts` | Defaults the backend assumes, saved values over defaults, nothing saved while unreadable by the app, bad JSON may be replaced |
| Avatars, tracks, genres, texts | `avatars.test.ts`, `langs.test.ts`, `i18n/i18n.test.ts` | The uid → avatar draw (same on every device), the shipped set, the small-picture boundary; track language names and labels; genre labels; backend error codes as sentences; "just now"/minute/hour/day boundaries; dates with a real time follow the local zone |

## Regression proof

Each line is a deliberate bug put into production code; the named test must fail on an
assertion (a compile error doesn't count), then the file is restored. The driver (a
throwaway script, not in the repository) applied each one, ran only the tests named, and
restored the file; `git status` was clean afterwards.

**38 of 38 mutations caught.**

| # | Where | Bug put in | Failing test |
|---|---|---|---|
| M01 | `store/model.rs` | "Finished" from 90 % instead of 92 % | `a_title_counts_as_finished_from_92_percent` |
| M02 | `sync/wire.rs` | Token refreshed with < 60 s left instead of < 120 s | `a_session_is_refreshed_within_two_minutes_of_expiring` |
| M03 | `sync/wire.rs` | Progress rows sent in camelCase | `rows_travel_with_the_server_column_names` |
| M04 | `store/library.rs` | Re-adding drops the old poster | `adding_again_updates_the_name_and_keeps_poster_date_and_type` |
| M05 | `store/library.rs` | List oldest first | `the_list_is_newest_first` |
| M06 | `store/library.rs` | Re-adding keeps the tombstone | `removing_leaves_a_tombstone_and_adding_back_clears_it` |
| M07 | `store/mod.rs` | `active_profile` no longer a device secret | `device_secrets_are_the_sign_in_and_the_active_profile` |
| M08 | `store/mod.rs` | Stamp ignores a version from a clock ahead | `a_change_is_dated_after_what_it_replaces`, `a_deletion_is_dated_after_the_row_it_removes` |
| M09 | `aggregate.rs` | Explore takes catalogs that need ids (survived the first run: a later check hid it; test strengthened) | `explore_takes_catalogs_that_need_at_most_a_genre` |
| M10 | `aggregate.rs` | Add-on address left in error messages | `addon_results_have_the_shape_the_ui_reads` |
| M11 | `addon.rs` | A resource ignores the manifest's id prefixes (survived the first run; test strengthened) | `supports_falls_back_to_the_manifest` |
| M12 | `addon.rs` | Repeated episodes kept | `repeated_episodes_are_listed_once` |
| M13 | `error.rs` | `user:password@` shown in errors | `errors_do_not_show_personal_keys`, `redact_keeps_scheme_host_and_port_only` |
| M14 | `localize.rs (shell)` | A cached `0` read as TMDB id 0 | `the_tmdb_id_is_found_without_the_network_when_possible` |
| M15 | `state.rs (shell)` | A dead sign-in not flagged | `the_sync_status_remembers_the_last_outcome` |
| M16 | `site/worker.js` | Downloads redirect to any https URL | `downloads_only_ever_redirect_to_this_projects_release_files` |
| M17 | `site/worker.js` | Non-OK feeds accepted (survived the first run: only non-JSON error bodies were tried; test strengthened) | `a_missing_broken_or_unreachable_feed_is_a_502_and_is_not_cached` |
| M18 | `site/worker.js` | Only one trailing slash dropped | `download_redirects_to_the_newest_windows_installer` |
| M19 | `scripts/set-version.mjs` | Looser version format | `set_version_refuses_anything_but_1_build_year_and_writes_nothing` |
| M20 | `scripts/android-feed.mjs` | versionCode taken from the year | `android_feed_announces_the_version_build_and_hash` |
| M21 | `scripts/desktop-feed.mjs` | `windows-x86_64-nsis` missing from the feed | `desktop_feed_lists_the_signed_installer_for_both_updater_keys` |
| M22 | `ui avatars.ts` | Avatar hash seed changed | `an_unpicked_avatar_is_the_same_for_the_same_uid_everywhere` |
| M23 | `ui avatars.ts` | Small-picture boundary `<= 64` → `< 64` | `small_tiles_load_the_small_picture` |
| M24 | `ui langs.ts` | `pob` read as plain Portuguese | `track_codes_are_shown_by_name_in_the_apps_language` |
| M25 | `ui session.svelte.ts` | A lone profile asks "who's watching?" | `a_lone_profile_counts_as_chosen` |
| M26 | `ui session.svelte.ts` | A failed switch doesn't reload the list | `a_failed_switch_reloads_the_list_rethrows_and_keeps_the_current_profile` |
| M27 | `ui api.ts` | Booleans sent to mpv as true/false | `player_switches_are_sent_as_mpv_yes_and_no` |
| M28 | `ui api.ts` | Negative milliseconds reported | `source_reports_send_whole_non_negative_milliseconds_and_never_throw` |
| M29 | `ui api.ts` | Switching an add-on off keeps cached pages | `changing_addons_or_importing_forgets_cached_pages` |
| M30 | `ui playerPrefs.svelte.ts` | A reload keeps keys the saved copy dropped | `a_reload_replaces_the_copy_and_drops_keys_it_no_longer_has` |
| M31 | `ui i18n/index.svelte.ts` | Error codes no longer translated | `backend_error_codes_become_sentences_and_the_rest_stays_as_sent` |
| M32 | `sync/auth.rs` | A wrong password reported as a server failure | `a_wrong_password_and_a_dead_refresh_are_told_apart` |
| M33 | `sync/auth.rs` | The sign-up finish step not retried | `a_failing_function_is_tried_twice_then_the_password_is_set_directly` |
| M34 | `sync/auth.rs` | Sign-out ends every device's session | `signing_out_ends_only_this_devices_session` |
| M35 | `sync/auth.rs` | Resetting to the same password refused | `resetting_to_the_same_password_still_succeeds` |
| M36 | `sync/auth.rs` | A pasted code not trimmed | `confirming_spends_the_code_then_the_function_sets_the_first_password` |
| M37 | `sync/auth.rs` | A weak password sent to the server | `a_weak_or_too_long_password_is_refused_before_anything_is_sent` |
| M38 | `ui session.svelte.ts` | A profile without uid ignores its id | `a_profile_without_uid_draws_from_its_id` |

## Suspected bugs

Written as skipped tests that assert the correct behaviour; remove the skip with the fix.

1. **A blank subtitle or audio track title gives an empty label.** `trackLabel` in
   `packages/ui/src/lib/langs.ts` trims the title to `""` and `name ?? title ?? fallback` keeps
   it, so a track with no language and a title of spaces shows no text at all instead of
   "Track N". Test: `langs.test.ts` › `a_blank_title_falls_back_to_the_given_text`. Fix:
   `const title = track.title?.trim() || undefined;`.
2. **`/download` can be steered to another repository's release file.** `site/worker.js` checks
   the feed's URL with `startsWith(OURS)` on the raw string; `Response.redirect` then normalizes
   dot segments, so `…/tutio/releases/download/../../../../other/repo/releases/download/v1/x.exe`
   passes the check and redirects to `github.com/other/repo/…`. Low severity: it needs a
   tampered feed on this project's own release. Test: `site-worker.test.mjs` ›
   `a_feed_url_cannot_climb_out_of_this_projects_releases`. Fix: compare
   `new URL(url).href.startsWith(OURS)` (or check the parsed origin and path).

## Observations (not pinned, not bugs today)

- `errorText` translates the **first** snake_case word in an error; a message whose first such
  word has no translation is shown raw even if a later one has one. Backend errors carry one code
  today.
- `aggregate::redact` strips the add-on's base from error messages by string match; for a
  transport URL with a query (`…/manifest.json?key=…`) the match never happens. No leak today:
  every error variant that carries a URL shows only scheme and host (`error::redact`), and the
  three `Error::Invalid(format!(…))` sites in the code interpolate a redacted host
  (`addon.rs`), a local Nuvio folder and a Stremio method name (`import.rs`), never an address.
- `known_id` in `localize.rs` takes a `tmdb_id` of `"0"` from an add-on as TMDB id 0 (one
  wasted request per language, then cached), while a cached `0` means "TMDB doesn't know it".

## Not covered, and why

Critical code that still has few tests and was not reached in this round (next candidates):

- `crates/tutio-core/src/sync/rest.rs` (2 tests) and the push/pull loop in `sync/mod.rs`: the
  REST side of sync is exercised end to end only by `live_sync.rs`, which needs the local
  Supabase stack and doesn't run in CI. A wiremock pass like `auth_flows.rs` would fit.
- `crates/tutio-shell/src/commands/sync.rs` (1 test) and `commands/backup.rs` (1 test): Tauri
  commands that need an `AppState`, which can't be built without a Tauri app; the core logic
  under them (`sync`, `store/backup.rs`) is tested.
- `crates/tutio-stream` (1736 lines, 19 tests): already the densest suite; not reviewed here.
- `supabase/functions/tutio-signup` (Deno) and the SQL migrations: no Deno or SQL test harness
  in the repository; the sign-up function is covered only by `live_sync.rs`.

Out of reach by design:

- `apps/android/src-tauri/src/updater.rs`, `files.rs`, `player.rs`: only compile for Android
  (`#[cfg(target_os = "android")]`), so a test there would never run on a PC or in CI. The
  decisions they rely on live in `update.rs`, which has 23 tests.
- Kotlin plugins (`PlayerPlugin`, `UpdatePlugin`, `FilesPlugin`): the repository has no JVM test
  harness; adding one is a separate decision.
- `crates/tutio-player` (libmpv FFI) and Supabase SQL/edge functions: need a real player or the
  local stack; sync is already covered by `live_sync.rs` against that stack.
- Svelte pages and components: covered by the Playwright smoke flows; their logic sits in the
  `lib` modules tested above.
