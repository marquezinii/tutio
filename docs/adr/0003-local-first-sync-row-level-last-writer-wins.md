# Local-first sync, the newest row wins, and sources never leave the device

Every device keeps its full data in its own SQLite database and works with no account at all;
the optional sync (Supabase, free tier) pulls rows newer than its cursor, keeps whichever copy of
each row was written last (`updated_at`), then pushes what changed locally. Deletions travel as
markers kept 180 days. A media center is used offline, on bad Wi-Fi and on devices whose clocks
drift, and the project must cost nothing to run: a server-first design would need the server up
for the app to work, and a merge engine (per-field clocks, CRDTs) is more than progress, seen
marks and a library need. A local change is always dated after the version it replaces, so a
device whose clock runs behind still wins with its newer change.

Source addresses are never synced: they often carry personal tokens (debrid keys) and change
with every play, and nothing on another device needs them. Add-on addresses, which can carry a
personal key too, do sync: without them the family setup (ADR 0002) couldn't reach other devices.
They sit behind the account's row-level security.

## Considered Options

- **Last-writer-wins per field**, as the first desktop design planned. Dropped in the code: every
  synced row is small and changes as a whole (a position, a mark, a profile's look), so per-field
  clocks add cost without changing an outcome a person would notice.
- **Server as the source of truth** (Stremio's account model). Simpler conflicts, but the app
  stops being useful offline and the server becomes a running cost and a single point of failure.

## Consequences

- Two devices editing the same row at the same time keep only one edit; the rules that matter
  for people (the episode played last is the one "Continue watching" shows, watching again brings
  a seen episode back) are enforced when rows are written, not when they meet.
- A device that stays offline for more than 180 days can bring back something deleted elsewhere.
