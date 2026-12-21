# Characterization round, December 2026

A pass over the whole project on 2026-12-18 that pins **current behaviour** with tests where it
was load-bearing and untested: public contracts (sync rows, the backup file, the commands the
UI sends, the updater feeds, tutio.online's routes), business rules (library, deletions,
catalog selection, profiles), integrations (add-on HTTP, TMDB ids, GitHub feeds) and their
error paths. Behaviour that looked wrong was **not** pinned: it was first written as a skipped
test asserting the correct behaviour, then fixed in a commit of its own (*Bugs found*).

Production code changed only for those two fixes and three behaviour-preserving extractions
that let a test reach a rule: `restorable_setting` (out of the `backup_import` command), the
Android updater's record and refusal rules (out of `updater.rs`, which only compiles for Android,
into `update.rs`), and the Kotlin plugins' Android-free rules (into `Rules.kt`). Tests reach code that can't run on its own
through seams that stay out of production: `AppState::for_tests` (`#[cfg(test)]`), wiremock
backends, a copied tree for the release scripts, a resolve hook plus a fake `Deno` for the
sign-up function, and Media3's language normalizer passed to `baseLang` (it needs Android).

## Suites, before and after

Counts as they were when this round closed; the suites have grown since (on 2026-12-20: 36
Vitest files and 20 Playwright flows). Run them for today's numbers.

| Suite | Before | After |
|---|---|---|
| `cargo test --workspace` | 203 passed, 10 ignored | 273 passed, 10 ignored |
| `pnpm test:ui` (Vitest) | 62 passed (15 files) | 104 passed (20 files) |
| `node --test "scripts/*.test.mjs"` | 37 passed | 64 passed |
| `pnpm --filter @tutio/ui e2e` (Playwright) | 3 passed | 3 passed |
| `pnpm check` | 0 errors | 0 errors |
| `gradlew :app:testUniversalDebugUnitTest` (Kotlin, JVM) | no tests | 9 passed |
| `apps/android/maestro/smoke.yaml` on the `tutio_phone` emulator | failed (no welcome screen step) | passed, fresh install and returning |
| `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` | clean | clean |

Also run once against the local Supabase stack (`pnpm supabase start`):
`cargo test -p tutio-core --test live_sync -- --ignored` → **9 passed**. (Its edge runtime
container had stopped on its own the day before; `docker start supabase_edge_runtime_Tutio`
brought the sign-up function back.) The tenth ignored test,
`tmdb::live_home_alone_in_brazilian_portuguese`, asks the real TMDB and needs
`TUTIO_TMDB_TOKEN`, which only exists as a GitHub secret: CI's core job now runs it with that
secret (skipped where it is empty, as on forks' pull requests).

The Maestro flow had gone stale: a fresh install now opens on a welcome screen, which the flow
didn't know. It now taps "Get started" when that screen shows, and passed both from cleared data
and with the app already set up, on a debug APK built from this round's code (launch, home,
search, a title, Watch, the player screen; no crash in logcat).

## What is now pinned

| Area | File | Behaviour |
|---|---|---|
| Account flows | `crates/tutio-core/tests/auth_flows.rs` (fake GoTrue) | The request each step sends (token grants, the sign-up function, verify, user, recover, logout, account deletion); a weak or too-long password refused before anything is sent; sign-up waits for the emailed code, older servers sign in at once; the function sets the first password, is tried twice, then the user endpoint; a refused code is neither retried nor worked around; resetting to the same password succeeds; sign-out is `scope=local`; which answer becomes which `err.*` code, and a dead refresh counts as an auth failure |
| Sync over REST | `crates/tutio-core/tests/sync_offline.rs` (fake PostgREST) | Every request carries the project key and the person's token; pushes are upserts in batches of 500; stream links never leave the device; a quiet sync sends nothing; a removal travels as a deleted row; a push refused for another reason than the row cap reports its status and keeps the rows; a refused pull (dead sign-in) lands nothing and moves no cursor; an unreadable cloud row is skipped; pulls re-read 2 minutes before the cursor, in key order, 1000 at a time |
| Sync wire | `crates/tutio-core/src/sync/wire.rs` | Row field names are the server's columns; the saved sign-in reads back (camelCase); a token is refreshed with ≤ 2 min left; the outbox counts every table |
| Backup file | `crates/tutio-core/src/store/model.rs` | camelCase shape, missing optional parts tolerated, a file without `addons` or `profiles` refused; "finished" from 92 %, never with an unknown duration |
| Local library | `crates/tutio-core/src/store/library.rs` | Newest first; imported dates kept, `0` = now; re-adding updates the name, keeps poster, first date and type; removal leaves a tombstone and re-adding clears it; lists are per profile; removing an absent title still records a deletion |
| Deletions and clocks | `crates/tutio-core/src/store/mod.rs` | A change and a deletion are dated after what they replace even when another device's clock runs ahead; which settings are device secrets |
| Catalogs | `crates/tutio-core/src/aggregate.rs` | Home board: catalogs that need nothing, in add-on order; Explore: also those needing only a genre it can offer; the `AddonResult` JSON the UI reads; the add-on's address taken out of errors |
| Add-on protocol | `crates/tutio-core/src/addon.rs`, `tests/client.rs` | Manifest fallbacks for types and id prefixes; ids can't escape their path; repeated episodes listed once; catalog pages keep repeats (paging); the `?key=` goes with every request and never shows in errors; non-JSON answers are parse errors, `{}` is no streams; installing a non-manifest fails; a slow search catalog gives up after its limit |
| Errors | `crates/tutio-core/src/error.rs` | Only scheme, host and port of an address are ever shown; every known dead-session code |
| TMDB | `crates/tutio-core/src/tmdb_service/tests.rs` (moved from the shell's `localize.rs` in 2026-12) | Where TMDB's id comes from without the network, in order; answers keyed by TMDB id and language; only the service failing counts towards giving up (404/422 don't), a success starts the count again |
| Sync status, main profile | `crates/tutio-shell/src/state.rs` | Failure keeps the last good date, a refused sign-in asks for a new one, success clears both; the main profile is the account's choice, else the first; only it changes add-ons once the family lock is on |
| Backup restore | `crates/tutio-shell/src/commands/backup.rs` | A backup never restores the sign-in, the active profile or another device's per-profile choices; account-wide settings only for the main profile; imports name add-ons by host only |
| Torrent streaming | `crates/tutio-stream/src/lib.rs` | The video type each file is served with; a cut stream ends at once and a player that hangs up frees its place; magnets' file selection (`so=`) and hash forms |
| Sign-up function | `supabase/functions/tutio-signup/index.ts` → `scripts/signup-function.test.mjs` | Code emailed in the account's language and the account marked pending; a taken address gets the same answer and no email; method, JSON, password (8 chars, 72 bytes) and email checked before anything else; throttled, failing and rate-limited cases; the older throttle still used; the client address is the one the proxy saw, limited per IPv4 /24 and IPv6 /64 (IPv4 inside IPv6 counts as IPv4); `finish` sets the first password only for a pending account with a fresh session and confirmation |
| tutio.online | `site/worker.js` → `scripts/site-worker.test.mjs` | Feeds relayed with CORS and a 5-minute cache; 404/5xx/HTML/unreachable feeds give 502 and are never cached; `/download[/android]` (with trailing slashes) redirect only to this project's release files, else to the releases page; everything else is a static page |
| Release scripts | `scripts/release-scripts.test.mjs` | `set-version.mjs` stamps every file (and the Android versionCode), refuses anything but `1.<build>.<year>` and writes nothing then; `android-feed.mjs` and `desktop-feed.mjs` write the feeds, refuse unsigned or wrongly signed installers. Each runs from a copy in a temporary tree: the repository's files are never touched |
| UI ↔ backend | `packages/ui/src/lib/api.test.ts` | Arguments each command gets (mpv yes/no, whole non-negative ms, nulls for missing values, the app's language on sign-in), updates held before opening a link, unset preferences read as `{}`, cached pages forgotten after add-on changes and imports |
| Profiles | `packages/ui/src/lib/session.test.ts` | Avatars drawn for profiles without one, a lone profile counts as chosen, a failed switch reloads, rethrows and keeps the current profile |
| Player prefs | `packages/ui/src/lib/playerPrefs.test.ts` | Defaults the backend assumes, saved values over defaults, nothing saved while unreadable by the app, bad JSON may be replaced |
| libmpv | `crates/tutio-player/tests/real_mpv.rs` (the shipped libmpv, null outputs, Windows) | A file loads and reports its length, ends with keep-open, pause and seek arrive as property changes, resuming only past one second, a file that can't open ends with an error, mpv errors name the command, the last handle shuts mpv down |
| Android updater | `apps/android/src-tauri/src/update.rs` | Failed downloads counted per APK (another APK's record counts as none), a refused APK known by its hash, only Kotlin's verdicts on the file are refusals, the installed build from Android then the version name |
| Android plugins | `Rules.kt` → `app/src/test/.../RulesTest.kt` (JVM) | Languages compared by their base (`pob`/`pb` are Portuguese), stream types named in a segment or query, subtitle types by ending (SubRip by default), language lists; quiet installs: holds of at most 30 min where the later end counts, three failures rest a day, a tap waited for a day, Android's final answers, a commit still installing for 2 min |
| Avatars, tracks, genres, texts | `avatars.test.ts`, `langs.test.ts`, `i18n/i18n.test.ts` | The uid → avatar draw (same on every device), the shipped set, the small-picture boundary; track language names and labels; genre labels; backend error codes as sentences; "just now"/minute/hour/day boundaries; dates with a real time follow the local zone |

## Regression proof

Each line is a deliberate bug put into production code; the named test must fail on an
assertion (a compile error doesn't count), then the file is restored. The driver (a
throwaway script, not in the repository) applied each one, ran only the tests named, and
restored the file; `git status` was clean afterwards.

**72 of 72 mutations caught** (M64–M72 in Kotlin, by a separate driver that runs Gradle).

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
| M39 | `ui langs.ts` | Fix reverted: a blank title gives an empty label | `a_blank_title_falls_back_to_the_given_text` |
| M40 | `site/worker.js` | Fix reverted: dot segments lead out of this project's releases | `a_feed_url_cannot_climb_out_of_this_projects_releases` |
| M41 | `sync/rest.rs` | Pushes in batches of 1000 | `pushes_are_authenticated_batched_upserts_without_stream_links` |
| M42 | `sync/rest.rs` | Pull overlap 1 minute instead of 2 | `pulls_reread_two_minutes_before_the_cursor` |
| M43 | `sync/rest.rs` | Pushes no longer upserts | `pushes_are_authenticated_batched_upserts_without_stream_links` |
| M44 | `sync/rest.rs` | One unreadable row fails the whole sync | `an_unreadable_cloud_row_is_skipped` |
| M45 | `state.rs (shell)` | The family lock blocks the main profile too | `only_the_main_profile_changes_locked_addons` |
| M46 | `localize.rs (shell)` | A 422 counts towards giving up | `only_service_failures_count_towards_giving_up` |
| M47 | `backup.rs (shell)` | Any profile restores account settings | `a_backup_restores_only_what_belongs_to_whoever_restores_it` |
| M48 | `tutio-stream` | Wrong type for mkv | `files_are_served_with_their_video_type` |
| M49 | `tutio-stream` | A player that hangs up keeps its place | `a_cut_stream_ends_and_a_dropped_one_frees_its_place` |
| M50 | `tutio-signup` | The client-chosen X-Forwarded-For entry trusted | `the_client_address_is_the_one_the_proxy_saw` |
| M51 | `tutio-signup` | Passwords over 72 bytes accepted | `requests_are_checked_before_any_email_or_throttle` |
| M52 | `tutio-signup` | A taken address told apart | `a_taken_address_gets_the_same_answer_and_no_email` |
| M53 | `tutio-signup` | `finish` accepts old sessions | `finish_refuses_everything_else` |
| M54 | `tutio-stream` | A cut stream keeps serving (both `token.cancelled()` branches removed) | `a_cut_stream_ends_and_a_dropped_one_frees_its_place` |
| M55 | `tutio-player` | Resumes from under a second | `a_resume_point_starts_playback_there_and_a_short_one_starts_at_zero` |
| M56 | `tutio-player` | Dropping the player leaves mpv running | `dropping_the_last_handle_shuts_mpv_down` |
| M57 | `tutio-player` (`ffi.rs`) | A failed file carries no error text | `a_file_that_cannot_open_ends_with_an_error` |
| M58 | `tutio-player` | The last frame isn't kept at the end (`keep-open=no`) | `a_file_loads_reports_its_length_and_ends` |
| M59 | `tutio-player` | Pause observed as text | `pausing_and_seeking_are_reported_as_property_changes` |
| M60 | android `update.rs` | Another APK's failures counted | `failed_downloads_are_counted_per_apk` |
| M61 | android `update.rs` | The refused hash compared exactly (case, newline) | `a_refused_apk_is_known_by_its_hash` |
| M62 | android `update.rs` | A refusal wrapped by the plugin call goes unread | `only_kotlins_verdicts_on_the_file_are_refusals` |
| M63 | android `update.rs` | No fallback to the version name | `the_installed_build_comes_from_android_then_the_version_name` |
| M64 | `Rules.kt` | `pob`/`pb` not Portuguese | `languages_are_compared_by_their_base` |
| M65 | `Rules.kt` | `pt_BR` not reduced | `languages_are_compared_by_their_base` |
| M66 | `Rules.kt` | Folder names taken as stream types | `a_link_names_its_stream_type_in_a_segment_or_a_query` |
| M67 | `Rules.kt` | `.xml` subtitles read as SubRip | `subtitles_are_typed_by_their_ending_and_default_to_subrip` |
| M68 | `Rules.kt` | A stale hold (after a restart) still holds | `a_hold_lasts_at_most_half_an_hour_and_the_later_end_counts` |
| M69 | `Rules.kt` | A second reason cuts the first hold short | `a_hold_lasts_at_most_half_an_hour_and_the_later_end_counts` |
| M70 | `Rules.kt` | Rest only after four failures | `three_quiet_failures_rest_for_a_day` |
| M71 | `Rules.kt` | A tap waited for forever | `a_tap_asked_for_is_waited_for_a_day` |
| M72 | `Rules.kt` | An install from before a restart still blocks | `a_commit_is_still_installing_for_two_minutes` |

The first version of `a_cut_stream_ends_and_a_dropped_one_frees_its_place` also capped how
much arrives after the cut; it passed on Windows and failed on Linux CI (7 chunks instead of at
most 5). The cap was a guess of the test, not a promise of the code: the serving task's
`select!` picks among ready branches at random, so a player that keeps reading may get a few more
chunks. The test now asserts only what the code promises, that the body ends.

The first `real_mpv.rs` pinned the first length mpv reported; for a generated clip that is an
estimate refined while it is read (1.6, 2.4, 2.9 s), so it failed on a second run. The test now
waits for the reported length to reach the clip's, and passed 8 runs in a row.

## Bugs found (fixed)

Each was first a skipped test asserting the correct behaviour, then fixed on its own commit
with the test turned on (red before the fix, green after).

1. **A blank subtitle or audio track title gave an empty label** (`f22e08d`). `trackLabel` in
   `packages/ui/src/lib/langs.ts` trimmed the title to `""` and `name ?? title ?? fallback` kept
   it, so a track with no language and a title of spaces showed no text instead of "Track N".
   Test: `langs.test.ts` › `a_blank_title_falls_back_to_the_given_text`.
2. **`/download` could be steered to another repository's release file** (`1b17fab`).
   `site/worker.js` checked the feed's URL with `startsWith(OURS)` on the raw string, and
   `Response.redirect` then resolved dot segments, so
   `…/tutio/releases/download/../../../../other/repo/releases/download/v1/x.exe` passed the check
   and redirected to `github.com/other/repo/…`. Low severity: it needed a tampered feed on this
   project's own release. The URL is now resolved before the check. Test:
   `site-worker.test.mjs` › `a_feed_url_cannot_climb_out_of_this_projects_releases`. Deployed
   with the maintainer's OK on 2026-12-18 (Worker version `33036d06`); `/download`,
   `/download/` and `/download/android` checked live afterwards (302 to this project's release
   files).

## Observations (not pinned, not bugs today)

- `errorText` translates the **first** snake_case word in an error; a message whose first such
  word has no translation is shown raw even if a later one has one. Backend errors carry one code
  today.
- `aggregate::redact` strips the add-on's base from error messages by string match; for a
  transport URL with a query (`…/manifest.json?key=…`) the match never happens. No leak today:
  every error variant that carries a URL shows only scheme and host (`error::redact`), and the
  three `Error::Invalid(format!(…))` sites in the code interpolate a redacted host
  (`addon.rs`), a local Nuvio folder and a Stremio method name (`import.rs`), never an address.
- ~~`known_id` in `localize.rs` takes a `tmdb_id` of `"0"` from an add-on as TMDB id 0~~ (fixed
  in `c13bc68`, third bug-hunt round: it shared one cached empty answer for a month) (one
  wasted request per language, then cached), while a cached `0` means "TMDB doesn't know it".

## Not covered, and why

What is left is glue that only runs inside a real app, and it is exercised end to end rather
than by unit tests:

- `apps/android/src-tauri/src/updater.rs`, `files.rs`, `player.rs` and the Kotlin plugins' calls
  into Android (preferences, the package installer, Media3, the system bars): their rules moved
  to `update.rs` and `Rules.kt` and are tested; the glue runs in the Maestro flow on the
  emulator (local, not in CI). The self-update install itself needs two signed builds; its recipe
  is in the maintainer's Android notes.
- The Tauri commands themselves (`commands/sync.rs`, `backup_import`, …) need a running Tauri app;
  the rules inside them are tested through `AppState::for_tests`, `restorable_setting` and the
  core functions they call.
- Supabase SQL (migrations, row caps, the throttle function): `tests/live_sync.rs` against the
  local stack, run in this round; not in CI (it needs Docker).
- Svelte pages and components: covered by the Playwright smoke flows; their logic sits in the
  `lib` modules tested above.

## Also changed

- CI runs the Node tests when `supabase/functions/**` changes (`.github/workflows/ci.yml`,
  `tooling` filter), so `signup-function.test.mjs` runs when the function does.
- CI's Android job runs the Kotlin unit tests; CI's Windows job already runs `real_mpv.rs` (it
  fetches libmpv).
- `CONTRIBUTING.md` (both languages) and `CLAUDE.md` list the new checks.
