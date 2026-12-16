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

- **Supabase:** migration `supabase/migrations/20261216000000_ties_purge_signup.sql` (ties,
  180-day purge, per-network sign-up limits) and the `tutio-signup` function. Tested on the local
  stack. Deploy the migration first (`npx supabase db push`), then the function
  (`npx supabase functions deploy tutio-signup`), which calls the migration's new limit check.
  The apps don't depend on either.
- **Sign-up by emailed code:** the new `tutio-signup`, the `invite` email template
  (`supabase/templates/invite.html`, in `config.jsonc`) and the migration
  `20261216010000_signup_pending.sql` (goes with `db push`, before the function). It needs a real SMTP provider in
  production first (Resend on tutio.online): Supabase's built-in mailer only reaches the
  project's team. Order: release the apps (they understand both the old and the new answer),
  turn on SMTP, push the auth config (`npx supabase config push`), then deploy the function.
  App versions from before this change can't finish a sign-up against the new function, but
  installed apps update themselves first.
- **Site:** deployed on 2026-12-16 at tutio.online (www redirects to it; workers.dev is off).
