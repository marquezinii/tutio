# Domain model: what Tutio keeps, how it is identified, and who guarantees what

The words are in [GLOSSARY.md](../GLOSSARY.md); what the app does with them (journeys, rules
R-, states E-) in [product/jornadas-regras-estados.md](product/jornadas-regras-estados.md); the
parts and their boundaries in [architecture.md](architecture.md). This page is the bridge: for
each concept, what identifies it, which invariants hold and where each one is enforced, and the
name it has in each layer.

## The model in one picture

```mermaid
erDiagram
    ACCOUNT ||--o{ PROFILE : "has up to 8"
    ACCOUNT ||--o{ ADD_ON : "has, in order"
    ACCOUNT ||--|| ACCOUNT_SETTINGS : "has"
    ACCOUNT_SETTINGS }o--|| PROFILE : "names the main"
    PROFILE ||--o{ LIBRARY_ENTRY : "keeps"
    PROFILE ||--o{ PROGRESS : "keeps"
    PROFILE ||--o{ SEEN_MARK : "keeps"
    DEVICE ||--o{ PROFILE : "holds a copy of"
    DEVICE ||--|| DEVICE_SETTINGS : "has"
    DEVICE ||--o{ SOURCE_RECORD : "learns"
    ADD_ON ||--o{ TITLE : "names"
    TITLE ||--o{ EPISODE : "has (series)"
    LIBRARY_ENTRY }o--|| TITLE : "points at"
    PROGRESS }o--|| TITLE : "of a video of"
    SEEN_MARK }o--|| TITLE : "of a video of"
```

Without an account, the device is the household: the same entities, nothing leaves it.
"Continue watching" and "Watch history" are not stored: they are queries over progress and seen
marks (`core/store/progress.rs`, `continue_watching` and `watch_history`). Neither is "this series
was seen whole": it is worked out from the seen marks and the title pages the device keeps
(`core/seen.rs`, R-LIB-11). The history has one entry per profile and title; the card's `addedAt`
is the time of the last positive playback or seen mark, in Unix seconds, and no stream is
returned. Forgetting a title writes the usual progress and watched tombstones together, the
viewing log's too. It leaves library entries and lists intact.

Portable lists carry IMDb title IDs, names and types. The profile UID binds the import
confirmation to the viewer who saw the preview and stays out of the file.

## Identity

| Entity | Identified by | Notes |
|---|---|---|
| Profile | `uid` everywhere it travels (sync, the main profile setting); a local `id` on each device | The local id differs between devices: it may key only what never leaves the device (the active profile, `subs.choice.<id>`). Backups carry neither: they match profiles by name (`same_profile_name`) |
| Add-on | Its address, normalized to `…/manifest.json` (`addon::normalize_transport_url`) | Another address with the same `manifest.id` is the same add-on reconfigured: it replaces the old copy when there is exactly one here (R-ADD-8). A row the account holds under another spelling of the address (`…/manifest.json/`, written by another app) is the same add-on: once it is installed here, that row is retired and the add-on sent under this app's spelling, dated after it (R-SYNC-11) |
| Title, episode, movie | The add-on's id, opaque (ADR 0006) | A series' episode is `<title id>:<season>:<episode>` for most add-ons; reading the numbers is a guess per format, never stored |
| Library entry | (profile, title id) | |
| List | (profile, list uid): random, 1 to 64 of `A-Z a-z 0-9 _ -` (`is_list_uid`) | Made on any device, so never matched by name in sync; backups match by name |
| List entry | (profile, list uid, title id) | Its deletion marker's key is `<list uid>\|<title id>` (`item_key`) |
| Progress | (profile, video id) | The title id rides along to group by title |
| Seen mark | (profile, video id), where a movie's or a whole series' video id is the title id | |
| Day of a title in the viewing log | (profile, the person's local day, title id) on this device; in the account, the row of the device that wrote it: `account.viewing.<device>.<year>.<part>` | The device's name there is random (`keys::SYNC_DEVICE`), made on joining an account and forgotten on leaving it. A row holds every profile of the household, by `uid` |
| Account setting | Its key (`account.*`) | |
| Connected service | (profile, service: `trakt` or `simkl`), this device only (C-1) | Its seen marks waiting to be sent are keyed (profile, service, video id). A video goes out or comes in only with an IMDb or TMDB id (`trackers::Target`, C-5) |
| Opinion of a title (Discover) | (profile, title id), this device only | The newest one counts; a title has one opinion at a time. Backups match profiles by name, like everything else in them |
| Source record | Add-on address and kind (`autopick::addon_key`), the same on one network (`@<network>\|…`), a format (`#av1`…), a pace (`…\|^<0..6>`), and each source's own key (`autopick::source_key`) | Never leaves the device. A network goes by a hash (`sources::network_name`), never by its name or address |
| Habit | (profile, trait of a source: its picture, size, add-on…) | Learned only from sources picked by hand, never leaves the device. An account that takes a profile over takes its habits; an erased profile's go with it |

## Invariants and who enforces them

Business rules live in `tutio-core` (ADR 0004); the sync server repeats the ones a modified
client could break. `core` = `crates/tutio-core/src`.

| Invariant | Rule | Enforced by | Repeated by |
|---|---|---|---|
| At most 8 profiles | R-PROF-1 | `core/store/profiles.rs` `create_profile` (`MAX_PROFILES`) | The server's `profiles_cap` trigger; the interface (`MAX_PROFILES`); `scripts/i18n.test.mjs` and `scripts/model.test.mjs` keep the three equal |
| A profile name is trimmed, not empty, at most 48 characters | R-PROF-8 | `core/store/household.rs` `profile_name` (create and edit) | The server's `check (char_length(name) between 1 and 48)`; the interface stops typing at 24; `model.test.mjs` |
| There is always a main profile, and no command on this device deletes it | R-PROF-3 | `household.rs` `main_profile_id` (the account's choice, else the first in `position, uid`); `profiles.rs` `delete_profile` | A deletion pulled by sync is applied anyway, and `settle_main_profile` makes the first profile the main one |
| The list's first profile is the main one when the account names none | R-PROF-3 | `PROFILE_ORDER` (`position, uid`), shared by the list and the main profile | — |
| A profile with a PIN is chosen only with it; five wrong PINs in a row pause that profile | R-PROF-9 | `core/store/pin.rs` `PinTries::unlock` (the count is kept on the device under `keys::pin_tries`), called by `shell/commands/profiles.rs` `profile_switch` | The interface asks (`ui/lib/session.svelte.ts` `switchProfile`) |
| A kids profile sees only titles rated for children, in the language's country and in the US when both rated them; unknown ratings are hidden; it can't change the language or the TMDB switch, nor switch on Discord's "Watching" (which never sends from it, `shell/state.rs` `presence_allowed`) | R-PROF-10 | `core/kids.rs` `for_children`, applied by `core/tmdb_service.rs` `kids_allowed` (catalogs, search, title pages, sources, Continue watching, library); `core/store/household.rs` `may_set_setting` and `page_setting_refusal`, called by `shell/commands/settings.rs` `setting_set` | The interface hides what it can't do (`ui/lib/session.svelte.ts` `isKids`) |
| A kids profile changes no add-ons, profiles, account or device data; the main profile is never one | R-PROF-10 | `core/store/household.rs` `is_kids`, `may_manage_device`, `may_change_addons`, `may_edit_profile`, `check_profile_delete` | `shell/state.rs` `check_manage_device` |
| Leaving a kids profile asks the main profile's PIN when the profile chosen has none, and a grown-up when there is no PIN to ask | R-PROF-10 | `core/store/household.rs` `pin_guard` and `leaves_kids`, called by `core/store/pin.rs` `switch_profile` | The interface says "ask a grown-up" (`ui/lib/pin.svelte.ts`) |
| A profile keeps at most 25 lists and 2500 titles in them together; a list's name is 1 to 40 characters | R-LIB-8 | `core/store/lists.rs` `create_list`, `add_to_list`, `list_name` | The server's caps (`20261220020000_custom_lists.sql`, 8 times as many per account; `scripts/model.test.mjs`) |
| A deleted list takes its titles, on every device | R-LIB-8 | `core/store/lists.rs` `delete_list`; `core/sync/apply.rs` `apply_lists` | The server's `tutio_list_cascade`, `tutio_list_gone` |
| A PIN or kids mark is written only by the account's web page; no device sends it | R-PROF-9, R-PROF-10 | `core/sync/wire.rs` (`ProfileRow.pin` and `.kids` are never serialized); `core/sync/apply.rs` `adopt_profile_lock` | The server's `pin` format check (`20261220000000_profile_pin.sql`); row security keeps both to the account (`20261220010000_kids_profiles.sql`) |
| A person's preferences are read from the person alone and leave with the profile; a field this version doesn't know is kept | R-SET-6 | `core/store/prefs.rs` `PROFILE_FIELDS`, `player_prefs`, `save_profile_prefs` | The account's page keeps the same list (`account-page.test.mjs`); the server's `tutio_profile_cascade` deletes the row |
| Who may change add-ons, edit or delete a profile, manage the account | R-ADD-4, R-PROF-6 | `household.rs` (`may_change_addons`, `may_edit_profile`, `check_profile_delete`, `may_manage_account`) | The interface offers only what these allow |
| A video is finished from 92 % | R-LIB-3 | `core/store/model.rs` `FINISHED_AT` | `packages/ui/src/lib/episodes.ts` `FINISHED`; `model.test.mjs` |
| Only time really played enters the viewing log: at most what the clock allows since that profile's last save here, at most 30 minutes a save, on the person's local day | R-LIB-14 | `core/viewing.rs` `Played` (`believable`, `spread`); `core/store/viewing.rs` `log_viewing`, `save_playback` | What the player counts (`ui/lib/player/played.ts`: no pause, no stall, no jump) |
| A device writes only its own rows of the viewing log; erasing (all, or one title) reaches every device, also what it hasn't sent; a profile and an account take theirs along | R-LIB-14 | `core/store/viewing.rs` `pack_viewing`, `forget_viewing` (a deletion among the seen marks, of `viewing\|<title id>` or `viewing\|*`), `settle_viewing`, `erase_viewing`, `hand_over_viewing`, `count_restored_once` (a backup put back before joining); `core/store/household.rs` `page_setting_refusal` | The account's page does the same (`site/app/src/account.mjs` `forgetViewing`; `account-page.test.mjs` reads the core's own sample row) |
| The viewing log keeps the current year and the one before, in at most 60 rows an account | R-LIB-14 | `core/store/viewing.rs` `prune_viewing`, `first_day_kept`; `core/viewing.rs` `MAX_ROWS`, `MAX_ROW_CHARS` | The server's caps (100 settings, 8,000 characters each) |
| The newest row wins, as a whole | R-SYNC-3 | `core/sync/apply.rs`; `core/store/mod.rs` `stamp` | The server's triggers |
| Sources never leave the device | R-PLAY-6 | `core/sync/outbox.rs` and `sync/wire.rs` (no source column on the wire); `core/store/progress.rs` `all_progress` (backups write it empty) | — |
| A backup carries no sign-in, no local profile ids, no main profile | R-SET-3 | `core/keys.rs` `travels_in_backup` (export and restore) | — |
| A connected service's tokens never leave the device: not synced, not in a backup, never returned to the interface, gone with the profile and with the account | R-TRK-1 | `core/store/trackers.rs` (own tables, not `settings`; `TrackerAccount` has no `Debug`); `core/store/profiles.rs` `erase_profile`; `core/sync/account.rs` `forget_account` | `tokens_stay_out_of_backups_and_sync`, `connections_go_with_their_profile_and_with_the_account` |
| A service's history joins a profile's (union); a mark removed here after the date there stays removed; a position follows the newer side; nothing is ever deleted on the service | R-TRK-3, R-TRK-4 | `core/store/trackers.rs` `import_seen_mark`, `import_progress` | — |
| An import from a service leaves the account 2,000 rows under the sync caps for seen marks and positions (every profile together), newest first | R-TRK-4 | `core/trackers/mod.rs` `apply_remote`; `core/store/trackers.rs` `import_budget` | `MAX_CLOUD_SEEN_MARKS`, `MAX_CLOUD_PROGRESS` equal the server's `watched_cap`, `progress_cap` (`scripts/model.test.mjs`) |
| A kids profile connects no service and sends nothing | R-TRK-6 | `core/store/household.rs` `may_connect_services`, asked by `core/trackers/mod.rs` on connecting, each send and each import | The interface hides the section (the backend lists no service) |
| What a profile said in Discover, its taste and the titles gathered for it never sync, and go with the profile and with the account; only the opinions go into a backup | R-DESC-8, R-DESC-10 | `core/store/taste.rs` (own tables, no sync columns); `core/store/profiles.rs` `erase_profile`; `core/sync/account.rs` `forget_account` | — |
| A reason in Discover is a fact of the profile's history, and for a kids profile names only titles it may see | R-DESC-7, R-DESC-10 | `core/taste/suggest.rs` `page`; `core/for_you.rs` `Sources::read`; checked by `tests/taste_eval` | — |
| Continue watching shows at most 20 cards | R-LIB-4 | `Store::CONTINUE_WATCHING_CARDS` | — |
| Rows the server would refuse are fitted, not lost | — | `core/sync/outbox.rs` `fit_for_cloud` | The server's column checks |

## Names in each layer

Stored names never change (ADR 0005); the code uses the glossary's word. A blank cell means
the concept doesn't exist in that layer.

| Concept | Code (Rust, TypeScript) | Device database (SQLite) | Sync server (Supabase) | Backup file |
|---|---|---|---|---|
| Profile | `Profile` | `profiles` | `profiles` | `profiles[]` (no uid) |
| PIN | `Profile.locked` (never the hash), `profile_pin`, `PinTries` | `profiles.pin` (the hash); wrong tries in setting `pin_tries.<local id>` | `profiles.pin` | — (never) |
| Kids profile | `Profile.kids`, `is_kids`, `KidsStatus`, `isKids` | `profiles.kids` (0/1); ratings cached as `cache` rows `ratings|movie|<tmdb id>`, `ratings|tv|<tmdb id>` | `profiles.kids` | — (never) |
| Main profile | `keys::MAIN_PROFILE`, `main_profile_id`, `isMain` | setting `account.owner` | `settings` row `account.owner` | — (not carried) |
| Family lock | `keys::FAMILY_LOCK`, `family_locked` | setting `account.addons_locked` | `settings` row `account.addons_locked` | `settings` |
| A person's preferences (language, audio, subtitles, next episode, skipping) | `keys::profile_prefs`, `store::prefs` `PROFILE_FIELDS`, `profile_prefs`, `language` | setting `account.prefs.<uid>` (JSON, only what was chosen) | `settings` row `account.prefs.<uid>` | `profiles[].prefs` |
| Seeded profile | `SEEDED_PROFILE` | `profiles` row with local id 1 | — | — |
| Add-on | `Addon`, `AddonRow` | `addons` (`transport_url`) | `addons` | `addons[]` (`transportUrl`, `enabled`) |
| Title id, kind | `meta_id`, `meta_type` (stored), `kind` (commands), `type` (protocol) | `meta_id`, `meta_type` | `meta_id`, `meta_type` | `metaId`, `metaType` |
| Library entry | `LibraryItem` | `library` | `library` | `profiles[].library` |
| List | `CustomList`, `ListRow`, `ListData` | `lists` (`uid`), tombstone kind `list` | `lists` | `profiles[].lists` (`name`, `items`) |
| List entry | `LibraryItem` (as a list's title), `ListItemRow` | `list_items` (`list_uid`, `meta_id`), tombstone kind `list_item` | `list_items` | `profiles[].lists[].items` |
| Progress | `Progress` | `progress` (`video_id`) | `progress` | `profiles[].progress` |
| Seen mark | `SeenMark`, `mark_seen`, `seen_marks_for` | `watched` (`item_id`, `marked_at`) | `watched` | `profiles[].watched` (`itemId`, `markedAt`) |
| Viewing log ("Time watched") | `viewing::{Played, Viewing, ViewingTotals}`, `log_viewing`, `viewing_totals`; its switch is the field `viewing` of the profile's preferences | `viewing` (`day`, `b0`…`b7`, `finished`), `viewing_titles`; erased: tombstone kind `watched`, `viewing\|…` | `settings` row `account.viewing.<device>.<year>.<part>` (JSON, `viewing::pack`) | `profiles[].viewing` (`titles`, `days`) |
| Source (last played) | `Progress.stream` | `progress.stream` | — (never) | `stream`, always empty |
| Source history | `autopick::History`, `SourceStat`, `learn::Heard`, `record_source_attempt`, `record_heard` | `source_stats` (per add-on and kind, server, network, format and pace), `link_stats` (per source) | — (never) | — |
| Habits (what is picked by hand) | `habits::{Habits, Leaning}`, `save_source_habits` | `source_habits` (per profile and trait) | — (never) | — |
| Source health | `health::{Event, What, Log, AddonHealth}`, `record_health`, `sources::health` | `source_health` (per hash of the add-on's address, hour and what happened), `source_failing` (the titles it failed on since it last answered, hashes too) | — (never) | — |
| Deletion marker | `Store::tombstone` | `tombstones` (`kind`: `profile`, `addon`, `library`, `progress`, `watched`) | the row itself with `deleted = true` | — |
| Connected service | `trackers::Service`, `TrackerAccount`, `TrackerInfo` (interface) | `tracker_accounts` (`profile_id`, `service`) | — (never) | — (never) |
| Seen mark waiting for a service | `QueuedMark`, `queue_tracker_mark` | `tracker_queue` (`profile_id`, `service`, `item_id`) | — (never) | — (never) |
| Opinion of a title | `TasteMark`, `Opinion` | `taste_marks` (`opinion`: `like`, `no`) | — (never) | `profiles[].taste` |
| Titles gathered to suggest, what is known of the history's titles | `for_you::Pool`, `taste::Facts` | `taste_pool`, `title_facts` (both emptied with the cache) | — (never) | — (never) |
| Device setting | `keys::*` without a prefix | `settings` | — | `settings` |
| Device secret | `keys::is_device_secret` (`sync.*`, `active_profile`) | `settings` | — | — (never) |

## The PIN hash (shared with the account's web page)

A profile's PIN is set, changed and removed only on the account's web page
(`https://tutio.online/account`), which writes the hash with WebCrypto; the app (Rust,
`core/store/pin.rs`) only verifies it. Both must agree on this format, one string:

```
pbkdf2-sha256$<iterations>$<salt>$<hash>
```

- PBKDF2-HMAC-SHA256 over the PIN's digits as UTF-8 bytes (`"1234"` is 4 bytes).
- `<iterations>`: decimal. New PINs use **100000** (`PIN_ITERATIONS`); the app accepts 1000 to
  1000000, so the web page may raise it without an app release.
- `<salt>`: 16 random bytes (the app accepts 8 to 64), standard base64 with `=` padding (what
  `btoa` gives).
- `<hash>`: the 32-byte derived key, standard base64 with padding.
- A PIN is 4 to 6 ASCII digits. An empty or absent `pin` is no PIN. A text the app can't read
  keeps the profile locked (it never opens it).
- The web page changes only `pin` (and `kids`) with a PATCH of those columns, leaving
  `updated_at` as it is, so a device's pending edit of the profile still lands.

Test vector (made with Python's `hashlib.pbkdf2_hmac`, asserted by `pin.rs`
`the_documented_vector_checks_out`): PIN `1234`, salt bytes `00 01 02 … 0f`, 100000 iterations:

```
pbkdf2-sha256$100000$AAECAwQFBgcICQoLDA0ODw==$hp5sg1DFvrCsw5n7qsO2DSIEM4lrJqZHc00NjxWG4fo=
```

This is a convenience lock against children and relatives, not security: a 4-6 digit PIN is
found from its hash in seconds by anyone who can read the row or this device's database.
Backups never carry it (R-SET-3).

## Sync's own words

These exist only to move data between devices; people never see them.

- **Dirty**: a row changed here since the last push (`dirty = 1`), cleared only if the row didn't
  change while the push was in flight.
- **Cursor**: where the last pull of a table stopped, per account (`sync.cursor.<user>.<table>`).
  A pull starts two minutes before it, for a row whose transaction began earlier and ended after
  the last pull. Once the newest row read is older than that by the server's own clock, the cursor
  is saved two minutes past it: the next pull starts right after that row, and what came in one
  burst isn't read again at every sync (`core/sync/rest.rs` `settled`).
- **Joined**: this device's data has already merged into that account once (`sync.joined.<user>`);
  the first sync on a used device merges same-name profiles, a pristine device adopts the
  account's.
- **Pristine device**: one profile, nothing in its library, progress or seen marks.
- **Pending add-ons**: add-ons the account has that this device still has to install.
- **In the cloud**: a profile the server already has (`profiles.in_cloud`); a device past the
  account's cap holds the rest back instead of losing them.
- **Safety copy**: the backup Tutio writes by itself before signing out
  (`backups/before-sign-out-<time>.json` in the app's own folder; on Android, where nobody can
  open that folder, only with changes that didn't reach the account). A last resort with no button
  to restore it: the newest three, for 30 days, then deleted at the next launch (R-SYNC-5).
- **Sign-in code**: GoTrue's email OTP (`/auth/v1/otp` with `create_user: false`, then
  `/auth/v1/verify` with `type: "email"`), sent with the `magic_link` template. It is a way into
  an existing **Account**, never a new identity: the device that uses it gets an ordinary session
  and joins like one signed in with the password (R-SYNC-12).

## The viewing log, and what it is for

How long each profile watched each title, day by day (R-LIB-14). It exists for the
**retrospective of 2027, planned for December 2027**: nothing can tell a year that wasn't
recorded. There is no screen, command or text about it, on purpose, and nothing in the interface
may announce one before then (the maintainer's decision, 2026-12-24: no retrospective of 2026, no
monthly version).

- **Recorded from** the first version after 2026-12-25, on each device from the day it updates.
  Before that there is nothing, and nothing is guessed from old progress. A retrospective of 2027
  counts from 2027-01-01, whatever December 2026 left there.
- **What a day of a title has**: seconds played in each of eight blocks of three hours, how many
  times a video of it reached the end (R-LIB-3; watching again counts), and, once per title, its
  name, kind, year, genres, main people and language, as far as this device already knew them.
  Not which episode, nor the hour. Live channels count as time only.
- **How it is fed**: by the position saves the players already make (`progress_save` with
  `played`); a live channel, which has no position, sends only the time (`viewing_add`).
- **Reading it**: `Store::viewing_totals(profile, from, to)`: time, titles, films and episodes
  finished, top titles, the longest day and the blocks of the day, over all the person's devices.
- **Known limits**: an app from before it carries the account's rows without reading them and
  records nothing. Two devices playing at once both count. A household past the 60 rows (several
  heavy viewers over two years, or somebody who signs in and out of the browser dozens of times:
  each time is a new device) keeps what doesn't fit only on the device that recorded it. A title's
  day restored from a backup and then watched some more here no longer counts as restored.

## Known gaps

- The title type is not part of the library key. It crosses the stored schema and the cloud: only
  with a real report.
- Two episode-id readers disagree on `anilist:12:3`. Needs real anime add-on ids.
- Undated imports count as "now". Needs a real Nuvio export.
- Long posters and names are cut only on the way to the server (rare).
