# A choice belongs to the person, the device or the account

Every option has one owner, and the owner decides where it is kept and where it can be changed:

- **The person** (a profile): name, portrait, Tutio's language, audio and subtitles, the next
  episode, skipping openings. It follows the profile to every device, and is changed in the app
  and on the account page alike.
- **The device**: quality, data use, volume and sound, the decoder, appearance, the home's rows.
  It never leaves the device, and is changed only in the app.
- **The account**: email, password, the devices signed in, PINs, kids marks, the add-on lock and
  deleting the account. It is changed only on the account page, after a recent password.

Decided 2026-12-23, when the maintainer asked for options, sync and account editing to work as on
Netflix. Settings in the app is grouped the same way, so each group says how far a change goes.

## Why

- That is how Netflix, Apple TV and Prime Video split it, so nobody has to learn it: a person's
  language and subtitles are the same on the phone and on the TV; the picture quality isn't.
- Until now all of it stayed on the device. Two people on one PC shared the size of the
  subtitles, and one person with two devices set them twice.
- What only a grown-up should change asks for the account's password, which children on the sofa
  don't have. A profile in the app has no such proof.

## How it is kept

One row per profile, `account.prefs.<uid>`, in the `settings` that already sync: a JSON with only
what was chosen (`store::prefs`). No new table and no new kind of row; the last change of a
profile's preferences wins as a whole, as with every row (ADR 0003).

## Considered options

- **Columns on `profiles`.** Rejected: a migration on the server for each new option, and older
  apps push the whole row without them.
- **One row per option.** Rejected: ten rows for each of eight profiles against the account's 100.
- **Everything editable in both places.** Rejected: the page can't know what a device's screen,
  speakers and connection can do.

## Consequences

- A new option names its owner first. A person's goes in `PROFILE_FIELDS` and on the account page
  (`scripts/account-page.test.mjs` fails until the lists agree).
- Two devices changing different preferences of one profile while both are offline keep only the
  later device's. Accepted: rare, and cheap to set again.
- Apps from before this keep their own language and subtitles on the device until they update.
