# Bug hunt, December 2026

A six-part review (shell, sync, desktop/CI, torrents and add-on core, UI, Android) ran on
2026-12-15. Most of what it found was fixed in the release that followed (the merge of `dev`
into `main` after `ea628d1`). This page tracks the rest, which was fixed on `dev` on 2026-12-16
and ships with the next release. Two server-side pieces are ready but **not deployed yet**
(see the end).

## Sync and accounts

| Finding | Fix |
|---|---|
| The add-on owner was "lowest local id", not the same profile on every device | One main profile for the whole account, a synced setting (`account.owner`); it can't be deleted, and only it imports account settings from a backup (`8f519e3`) |
| A failed push skipped the steps after the pull, losing add-ons installed elsewhere | A pull lands whole in one transaction; add-ons from other devices wait in a per-account list until installed (`cc7bb62`) |
| Rows breaking a server limit blocked a table for good | Fields are fitted to the server's limits before sending; rows whose key is too long stay on the device (`72b64ae`) |
| The 8-profile cap dropped a profile on first sync | The account's profiles always arrive; the device's own extras wait until there is room (`b4f1a34`) |
| Clock skew: a device whose clock runs behind lost with newer changes | Writes are stamped `max(now, previous + 1)`, deletions too (`b514f62`) |
| Offset paging skipped rows while other devices wrote | Keyset paging; a live test with 5 devices writing 3000 rows misses none (it missed 40 before) (`598e9d7`) |
| A toggle in the same second as a push was marked as sent | Covered by the stamps above: a later change always carries a newer stamp than what was sent |
| Ties resolved differently on the server and the client | Both take the server's copy, and a deletion wins a tie (`598e9d7`, migration below) |
| Tombstones were never purged | Purged after 180 days on devices and on the server (`598e9d7`, migration below) |
| Joining an empty account repeated on every sync and could drop the device's profile | Joining is recorded once it succeeds (`7b10b1a`) |
| Sign-out, account deletion and a server switch could race a sign-in saving its session | Sign-out and deletion already waited for the running sync; now a sign-in's last step and the server switch take the same lock, and a sign-in whose server changed meanwhile is refused |
| A remote delete of a device's only profile was ignored | New profiles from the same pull land first; with none, the profile stays and goes back to the account newer than the deletion (`7b10b1a`) |
| One sender could use up the day's global sign-ups | Limits per network (IPv4 /24, IPv6 /64) on top of per address; the global cap stays at 500 a day (`598e9d7`, `7b10b1a`, function below) |
| Sign-up answered 409 for a taken email (anyone could check which emails use Tutio) | Sign-up emails a code and answers the same for a taken address, after the same minimum time, sending it nothing; the account exists only once the code is typed (`e2c13c1`). The app's code screen tells people who already have an account to sign in or reset instead. The first password is set by the sign-up function, so a new account gets no "password changed" email; that quiet path only works within minutes of the code, and a trigger closes it for good once any password is set (a reset, for example). Live test on the local stack (`signing_up_never_tells_whether_an_address_is_taken`) |

## Desktop, release and security

| Finding | Fix |
|---|---|
| `player_command` passed any mpv command from the page | Only the commands and properties the UI uses (`be620c7`) |
| `\\server\share` and `file:` URLs from add-ons (NTLM leak) | Streams and subtitles must be http(s) (`be620c7`) |
| Release: change detection, stale re-runs, signing identity, waiting for CI, `gh` errors, pipefail, dry-run concurrency, dispatch on `main`, squash merges and `[skip release]`, renames | All in `ae72841`: per-app base from each app's feed; only the tip of `main` releases and an older version is never published over a newer one; the installer's minisign signature and the APK certificate are checked against pinned keys; the release waits for CI; `gh` failures stop the run; bash with pipefail; dry runs queue apart; `--no-renames`. See docs/releasing.md |
| Pushes to `dev` cancelled each other's CI, so a cancelled push was never checked | Pushes never cancel each other (`b937fe1`) |
| Installing an update skipped the exit cleanup (torrent cache left behind) | Playback stops and the torrent engine shuts down before the installer runs (`3ced91d`) |
| Site Worker: no try/catch, 404s cached, `/download/` | Fixed, and downloads only redirect to this project's release files (`1e57afd`, not deployed) |

## Player, torrents and add-ons

| Finding | Fix |
|---|---|
| Wrong file in season packs | The stream's file name, then the episode (S01E02, 1x02, …), then the largest video; a magnet's `so=` is honoured (`8abee63`) |
| Two attempts on the same torrent closed each other's | Reference count per torrent (`8abee63`) |
| A failed `open()` left the torrent behind, or deleted one in use | Only what this call added is removed, and only if nothing else holds it (`8abee63`) |
| Multi-range and unknown units got 416 | They get the whole file (200) (`8abee63`) |
| Eight live readers could starve librqbit's writes (reproduced: reads hung) | At most 4 streams; a new one closes the oldest. A real libmpv playback with 8 seeks back and forth resumed in 3.5 to 10 s each, with no early end |
| Re-opening a torrent already in the session waited for metadata again | Skipped (`8abee63`) |
| A scalar or `null` where a list is expected dropped the whole item | Read leniently (`59db388`) |
| Add-on errors carried personal keys into logs and the UI | Addresses are shown as scheme and host only (`59db388`, `e2710e0`) |
| Subtitles could land on the previous file, and the "loaded" check read its duration | Added once mpv reports the new file (`c37386c`) |
| A failed stop leaked the torrent | Released either way (`c37386c`) |
| A stop arriving between a play's last check and its load left the video playing behind the person | The check and the load happen under one lock that stop also takes; a newer play still replaces the older one normally |
| Cinemeta never installed if only it failed on first launch; removing every add-on brought them back | Each stock add-on is offered until it installs once; one the person removed stays removed (`c37386c`) |
| An add-on URL with `?key=` got `/manifest.json` after the query | Added to the path (`c37386c`) |
| Re-adding a switched-off add-on showed it on but saved it off | Switched on everywhere (`c37386c`) |

## Android and interface

| Finding | Fix |
|---|---|
| Audio could start in the background | Nothing starts playing while the app is in the background (`a14551b`) |
| The screen stayed on while paused | Only while playing (`a14551b`) |
| `configChanges` lacked density, font scale, … | Added (`a14551b`) |
| Left/right and keyboard insets | Passed to the page (`--safe-left/right`), and the page shrinks for the keyboard (`a14551b`) |
| HLS without `.m3u8`, DASH | Hints in the address, a retry as HLS, and the DASH module (`a14551b`) |
| `target="_blank"` links did nothing on Android | Opened in the system browser (opener plugin, https only) (`a14551b`) |

## Ready, not deployed

- **Supabase migrations:** both applied to production on 2026-12-16
  (`20261216000000_ties_purge_signup.sql`, `20261216010000_signup_pending.sql`).
- **Sign-up by emailed code:** production is ready for it. The migration is applied and email
  goes out through Resend on tutio.online. SMTP, templates and auth config were pushed on
  2026-12-16 (`remotes.production` in `supabase/config.jsonc`, key from `RESEND_API_KEY`). What's
  left is the new `tutio-signup` function, which ships after the next app release:
  `npx supabase functions deploy tutio-signup --no-verify-jwt`. App versions from before this
  change can't finish a sign-up against the new function, but installed apps update themselves
  first.
- **Site:** deployed on 2026-12-16 at tutio.online (www redirects to it; workers.dev is off).

## Second round (2026-12-16, on `dev`)

A second five-part review (player, other screens, shell and desktop, core and sync,
torrents/Android/site/CI) after the flow improvements of `79a9b1a`. Everything below is fixed
on `dev` and ships with the next release.

| Area | Finding | Fix |
|---|---|---|
| UI | The copy-link button shared the `copy` class with the title page's top block: title, description and buttons hidden (regression from `79a9b1a`) | Renamed (`baea04f`) |
| UI | Back to Explore after "See all" restored the link's filters; search kept the last profile's query; Esc anywhere put the update off; a failed add-on list showed "install an add-on"; seen marks looked saved when saving failed; a finished series opened on an extra | `baea04f` |
| Core | Add-ons installed with `?key=` sent requests to `…/manifest.json?key=1/stream/…` and got empty answers without an error | Query at the end of every request (`d67e868`) |
| Core | Add-on dates were always "now" (`strftime()` is text, and text beats numbers in SQLite's `MAX`): a quick off/on lost the second change, a device behind another's clock lost to it | Integer stamps, test (`d67e868`) |
| Core | Settings ties kept the local copy; Nuvio import put every Kitsu episode under one title and broke emoji names; "4K Remastered 1080p" read as 4K; `.ts` files counted as telesyncs; "Avoid torrents" could still put a torrent first | `d67e868` |
| Torrents | `S01E02E03` files never matched E03 | `4ae7b93` |
| Shell | Installing the default add-ons could ask for the app state before setup handed it over: a panic, and with `panic = "abort"` a closed app | Waits for the state (`2df3f7f`) |
| Shell | The starting volume never applied (the page creates the player first); the video add-on's headers (debrid keys) went with other add-ons' subtitle requests; import renamed a profile with a history; backups moved subtitle choices to other people; a failed update install lost the update | `2df3f7f` |
| Android | The position was reported while buffering, so a resumed dead link looked like playback (no spinner, no fallback, add-on credited); `absolute-percent` was a relative seek; checking for updates deleted the APK the installer had open | `e044fdc` |
| Player | A failed attempt kept connecting and could play behind the error; volume and mute reset to 100%/on in the page from the second title; next episode closed and refetched the season pack's torrent; Back by the system didn't queue the next episode, and queueing could reset an episode already started; double click on a control toggled full screen; stale tracks between sources | `899a09d` |
| CI | The same commit pushed to `dev` after a release cancelled its CI run on `main` (same concurrency group), and Release could take the `dev` run | Branch in the group; Release waits for `main`'s run (`f6694c4`) |

Left as they are, on purpose or for later (re-triaged in the third round, below):

- ~~The desktop updater's minisign key is read from the commit being released~~: closed, the key
  is pinned in `scripts/verify-minisign.mjs` (full key, not only its id) and checked twice.
- ~~After a failed installer start on Windows the torrent engine is already shut down~~: closed
  by `eeece61` (a later torrent starts a new engine) and `e388c1e` (the engine's torrent and a
  play still connecting are let go too).
- A torrent opened by one play while another's failed `open` cleans it up, or reopened while
  `close` is still deleting it, can be removed under it: closed for hex and (since `411c797`)
  base32 magnets, which are held before they are added; still open for `btmh`-only magnets.
- Any profile can rename or change the main profile's avatar; the family lock covers add-ons.
  (`cb172ef` closed it for `profile_update`; a restored backup can still do it, see below.)
- `dubbed_hint` treats words like "French" in a title as a dub marker.
- Not verified: `configChanges` lacks `fontWeightAdjust`/`grammaticalGender` (newer Android
  settings would recreate the activity); a synced add-on row saved before URLs were normalised
  may be installed under a second key.

## Third round (2026-12-19, on `dev`)

Seven read-only reviews ran in parallel (Android updater, TMDB localization, Supabase and the
sync contract, interface, torrents/player/desktop, shell and core, CI/scripts/site), aimed at
what landed after the earlier rounds. Every finding was treated as a hypothesis: a fix went in
only after a test reproduced it (red), and each fix is its own commit. Severity is the impact
if it happens; probability is how likely it is in normal use.

| Area | Finding (root cause) | Sev. / prob. | Fix and test |
|---|---|---|---|
| Supabase | The sign-up throttle counted, then inserted, with no lock: 60 parallel calls from one connection let 9-12 new addresses through where the limit is 3, enough to use up the hourly email allowance (sign-up and recovery for everyone) | medium / low | New migration `20261219010000` (advisory lock), `d7fbb5a`; `live_sync` › `a_burst_of_sign_ups_cannot_outrun_the_throttle` |
| Sync | Deletions travelled behind a table's new rows; once the table was over its cap the new rows were refused and the deletions meant to make room never left: stuck for good | medium / low | Deletions go first, in their own batches, `cb5e2e2`; `sync_offline` › `deletions_reach_a_full_table_ahead_of_new_rows` |
| Sign-up | `finish` answered "code invalid" to any `getUser` failure (GoTrue 5xx, network); the app gives up on that answer, leaving a confirmed account with no password | medium / low | 503 "try again" unless GoTrue refused the session, `467c64d`; `signup-function.test.mjs` |
| Core | A backup's profile position or dates at i64::MAX overflowed the next "+1" into a REAL that `profiles()` can't read: the app never started again (dates: exports and "continue watching" failed) | high / very low | Positions kept to 0..=1000, imported dates to year 9999, `4167aa9`; two store tests |
| Shell | Restoring a family on a fresh install asked "is this a fresh install?" per person: a first person with no history was renamed away by the second | medium / low | The empty profile is adopted once; only the profile limit or a blank name merges into the active profile, `d6bb77f` and the follow-up commit; two tests on `merge_people` |
| Shell | The player slot was held while building the player, which waits for the main thread, which runs the sync player commands that take the slot: a frozen window when libmpv failed to load | medium / low | Builds stay serialized under the slot; the sync commands never wait for a build elsewhere (`player_busy`), `070f1fe` (a first attempt, `e388c1e`, built outside the slot and could build twice; caught in review); `the_player_is_built_once_even_when_asked_twice_at_once`, `the_main_thread_never_waits_for_a_build_elsewhere` |
| Shell | After a failed update start the stopped engine's torrent stayed "active": the next play of the same torrent deleted the stream it had just opened | low / very low | `stop_engine` forgets it, `wind_down` stops playback like `player_stop`, `e388c1e` |
| Shell | Swallowed errors: a synced add-on that failed to save left the waiting list for good; a failed save of the refreshed session was silent; an invalid imported add-on address was logged in full, key included | low / low | `1388b78` (logged, kept for the next sync, redacted) |
| Settings | One tap on a Home screen row before the saved rows were read saved `{hidden:[that one]}`, dropping every row hidden before on every device (the setting is synced) | medium / low | Home rows go through the settled store, `6a68e50`; `homePrefs.test.ts` |
| Home | The hero looked for wide artwork in the first three rows only and couldn't tell "still looking" from "nothing": an endless 80vh placeholder for add-ons without backgrounds (the e2e mock showed it too) | medium-low / medium | Up to eight rows, no hero when none has artwork, `83f2d90`; `featured.test.ts`, e2e |
| Title page | The page is reused across titles and never reset `inLibrary`: the Library button showed the previous title's state (for good if the list failed) and a click sent the opposite action; a failed seen-mark save restored the previous title's marks | low / medium | Per-title state, unknown until read, late answers can't win, `db11791`; `libraryButton.test.ts`, `marks.test.ts` |
| Search | "Popular" was kept for the whole run, untouched by cache resets: switched-off or removed add-ons' titles stayed | low / medium | In the shared cache, `f0cb5cc`; `trending.test.ts` |
| TMDB | Four failures in a row (one network blip with six requests out) switched localized titles off until the app restarted: the only reset was a success, and no request was made once given up | medium / medium (phones) | A five-minute rest, then one probe, `c13bc68`; `giving_up_on_tmdb_lasts_a_rest_not_the_whole_run` |
| TMDB | The page stored "couldn't ask" like "nothing official" and never asked again that run | medium / medium | Asked again after a minute, `f3702f8`; `localize.test.ts` |
| TMDB | `moviedb_id: 0` was taken as id 0 (all such titles shared one empty answer for a month); "TMDB doesn't know it" was believed for a month; one odd field (`vote_average: null`) failed the whole answer and counted as TMDB down | low / low | `c13bc68`, `aecfd20`; three tests |
| Android | A remembered APK refusal always came back as "not the announced version", whatever Kotlin had said (too old a phone, another key) | low / low | The reason is kept, `ee0185b`; `a_refused_apk_keeps_its_reason` |
| Android | `session.commit()` throwing left `committedAt` behind: two minutes in which "Install now" and quiet installs silently did nothing | low / very low | Marker removed and session abandoned, `fb02eb9` (glue: compiled, no JVM seam) |
| Torrents | Base32 magnets (and `urn:BTIH:`) weren't held before being added, reopening last round's close/open race for them | low / low | Decoded, `411c797`; `magnets_and_hashes_name_their_torrent_and_file` |
| Release | `[skip release]` counted anywhere in the merge message; two unreleased commits on `dev` quote it, so a squash merge of this round would have shipped nothing | medium / medium | Subject line, a line of its own or the PR title, `d79ad5e`; `release-plan.test.mjs` with those commits' bodies |
| CI | The live TMDB check could fail CI on `main`, and Release ships only after green CI: a TMDB outage would block every release, fix-forward ones too | medium / low | `continue-on-error` on `main` only, `0cefb3a` |
| Scripts | `tidy-target.ps1` stamped an empty toolchain when `rustc -vV` failed, then threw on every later run before the size check: the 40 GB cap silently dead | medium / low | Fails before writing; an empty stamp counts as missing, `4e4df8e`; `tidy-target.test.mjs` |

### Deployed (2026-12-19, with the maintainer's OK)

Supabase production is at migration `20261219040000`: `010000` (the throttle lock), `020000`
(the database ceiling and sign-ups under the email quota), `030000` (its follow-up) and
`040000` (the storage check off the API). The `tutio-signup` function went out with `finish`'s
503 and IPv6 by /48. Every one is backward compatible with installed apps; the whole
`live_sync` suite and `tests/live_limits.rs` pass against the local stack with them.

Limits chosen in the process (the maintainer may tune them):
- **Database ceiling:** past 400 MB (`tutio_limits.db_bytes`, service role only) nothing new
  grows the database: live rows are refused (`sync_server_full`, its own message in the app),
  deletions and edits that don't grow a row still land. Production was at 12 MB.
- **Sign-ups:** at most 20 requests an hour and 70 a day for everyone together (Resend sends
  100 a day, recovery emails included), each network 6 an hour and 20 a day, an address 5 an
  hour and 10 a day per network (20 a day from everywhere).

### Remaining risks of this round, resolved

All fourteen were resolved after the first pass, each with a test that failed first:

| # | Risk | Fix |
|---|---|---|
| 1 | Signing keys exposed to third-party build code | Builds unsigned, `windows-sign`/`android-sign` jobs run only Node and the SDK signer, `6e4a845`; `workflow-secrets.test.mjs` |
| 2 | No ceiling on the whole database | 400 MB ceiling in the cap triggers, `25906e6`; new deletion markers no way around it, `50631f3`; the check off the API, `0a61d18`; `tests/live_limits.rs` |
| 3 | Daily sign-up ceilings above the email quota, IPv6 by /64 | 20 an hour / 70 a day for everyone, /48, `25906e6`; per-network share, `50631f3`; `live_limits`, `signup-function.test.mjs` |
| 4 | A restored backup could move the main profile (and the family lock with it) | The main profile is put back first after a restore on a device in use, `9567fcc`; `a_restore_never_changes_the_main_profile` |
| 5 | "Install now" wound the app down before a dialog that can be cancelled | Winds down only before a silent install, `670b3fb`; `install_now_winds_down_only_before_a_silent_install` |
| 6 | Android install statuses mapped broadly | Android's detailed result decides what is final, `670b3fb`; `RulesTest` |
| 7 | Holds and `committedAt` across a reboot | Each value keeps its boot, `670b3fb`; `RulesTest` |
| 8 | Taken addresses told apart by GoTrue's 429; one connection blocking a stranger | Sign-ups stop below GoTrue's limit; per-address limits count per network, `25906e6`; `live_limits` |
| 9 | A dry run and a release on the same tag | `v<version>-dry-run`, `6e4a845`; `release-plan.test.mjs` |
| 10 | No Dependabot for Gradle | Added, `6e4a845` |
| 11 | Autopick: *Cam* (2018) as a recording, `1,234` as 1 | `8d2ccac`; two autopick tests |
| 12 | Hero Library button, late seen marks, unhandled rejections in one-tap actions | `a443d5f`; vitest and e2e (clearing "Continue watching" also counted failed removals and reported 1000 cleared) |
| 13 | Phone hero stopped rotating after a tap | Touch never pauses it, `a443d5f`; `heroPause.test.ts`, e2e on a Pixel 7 profile |
| 14 | Deleting a profile with ~20,000 rows vs. the statement timeout | Measured: ~0.6 s on the local stack, `live_limits` › `deleting_a_full_profile_fits_the_statement_timeout` |

A security review of the ceiling migration found the deletion-marker bypass and the cheap global
lockout; both fixed in `50631f3`, and the storage check left the API in `0a61d18`.

### Closed afterwards

- **The desktop signer with the real key:** CI's `updater-signer` job signs a throwaway file
  with `tutio.key` on tooling pushes; it passed on 2026-12-19 (`ci: check the updater signer…`).
- **Android on a device:** on the API 24 emulator (minSdk) `BOOT_COUNT` exists and goes up on a
  reboot, and install failures carry the `INSTALL_FAILED_*` name the rules read (another key,
  no matching ABI); those messages are now `RulesTest` cases.
- **Interface leftovers:** a Settings change carried by a later save stays; the language is
  saved only once the screen switched; a failed seen mark goes back to what a later read says;
  the hero reads the library once; a failed Library save reads the same everywhere
  (`fix(ui): the last interface leftovers of the round`).

### Still open (decisions, not defects)

- **A whole sign-up lockout by someone with many networks** (four /24s use up a day) stays
  possible: the ceiling protects the email quota, whose loss would also stop password recovery.
  A proof of work or CAPTCHA in the app would close it; a product decision.
- **A GitHub Environment limited to `main`** for the signing secrets: they already reach only
  the `*-sign` and `updater-signer` jobs; an Environment would also keep them from a workflow
  edited on another branch. Creating it means moving the secrets' values: GitHub settings, the
  maintainer's.
- **Dependabot PRs need `THIRD_PARTY_NOTICES.md` regenerated**, Gradle ones now too, as the
  Cargo and pnpm ones always have (CLAUDE.md); Media3 and the FFmpeg decoder move together.
- **A silent session that still asks** (Android's 30 s limit on silent self-updates, another
  installer owning updates): the app has wound down, as before this round. Only a real phone
  on Android 12+ with those conditions shows it.
