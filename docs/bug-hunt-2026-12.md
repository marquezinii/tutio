# Bug hunt, December 2026: what is still open

A six-part review (shell, sync, desktop/CI, torrents and add-on core, UI, Android) ran on
2026-12-15. The findings below were **not** fixed in the release that followed; everything else
it found was fixed and tested there (see the merge of `dev` into `main` after `ea628d1`).
Severity is the reviewer's; "uncertain" means it was read in the code, not reproduced.

## Sync and accounts

- **Add-on owner differs per device (high).** The family's add-on owner is "the profile with the
  lowest local id", which is not the same profile on every device. Give the owner a synced
  marker (the account's first profile uid) instead. `profile_delete` and `backup_import` should
  check the owner too.
- **Pending add-on installs can be lost.** A failed push skips the steps after the pull; an add-on
  installed on another device then only survives through the 120 s pull overlap.
- **Server limits can block a table for good.** Rows that break a server `CHECK` (long names,
  for example) fail every push; clamp fields before sending.
- **The 8-profile cap on first sync drops a profile** when the device and the account together
  have more than 8.
- **Clock skew.** Stamp writes with `max(now, existing + 1)` so a device whose clock runs behind
  can still win with a newer change.
- **Offset paging can skip rows** while other devices write; use keyset paging.
- Lower: a toggle made in the same second as a push is marked as sent; a remote delete of the
  last profile is ignored; ties resolve differently on the server and the client; tombstones
  are never purged; sign-up answers 409 for a taken email (reveals which emails exist); the
  global sign-up cap can be used up by one sender.

## Desktop, release and security

- **Player command allowlist (security).** `player_command` passes any mpv command from the page,
  including `run`/`subprocess`. Allow only the commands the UI uses.
- **Stream and subtitle URL schemes (security).** A `\\server\share` or `file:` URL from an add-on
  makes Windows try SMB (NTLM hash leak). Accept only http(s)/magnet/the local torrent server.
- **Release hardening.** Change detection should compare against each app's own last release;
  re-running an old release run can publish an older Latest; pin the signing identity (APK
  certificate SHA, minisign verify of the exe) in the workflow; make the release wait for CI;
  treat `gh` API errors as errors; `set -o pipefail` in the plan step; a dry run's concurrency
  group can cancel a real release; restrict `workflow_dispatch` to `main`; squash merges lose
  `[skip release]`; use `--no-renames`.
- **Site Worker.** No try/catch around the GitHub fetch; `cacheTtl` also caches 404s;
  `/download/` with a trailing slash.

## Torrents and add-ons

- **Wrong file in season packs.** Without `fileIdx` the largest video plays; use
  `behaviorHints.filename` / `fileMustInclude`, and respect a magnet's `so=`.
- **Two attempts on the same torrent can close each other's** (refcount per hash).
- **A failed `open()` leaves the torrent in the session**, and the no-space path deletes a
  torrent another attempt may be using (delete only what this call added).
- **Range requests:** multi-range and unknown units get 416 instead of a full 200.
- **Lenient parsing:** a scalar where a list is expected, or an explicit `null`, still drops the
  whole item.
- **Add-on errors can carry personal keys** (debrid tokens in URLs) into logs and the UI; redact.
- Uncertain: eight live HTTP readers can starve librqbit's write semaphore; re-opening a torrent
  already in the session waits for metadata again.

## Android

- **Audio can start in the background** when `open` arrives after `onPause` (switching apps while
  a source resolves).
- **The screen stays on while paused** (tie `FLAG_KEEP_SCREEN_ON` to playing).
- Uncertain: `configChanges` lacks `density|fontScale|...` (changing the font size recreates the
  activity and stops playback); left/right and keyboard insets aren't passed to the page; HLS
  without `.m3u8` and DASH don't play.

## Interface

- External links (`target="_blank"`) may open inside the app's WebView on Android.
