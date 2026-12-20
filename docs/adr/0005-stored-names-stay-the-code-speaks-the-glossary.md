# Stored names stay; the code speaks the glossary

The words in [GLOSSARY.md](../../GLOSSARY.md) came after the data: the seen marks live in a
`watched` table, the main profile in the setting `account.owner`, a title's id in `meta_id`
columns, and the backup file says `watched`, `itemId` and `metaId`. Those texts are on every
device, on the sync server and in backup files people keep, so they stay as they are forever.
Everything that is not stored (types, functions, constants, commands, error codes, the
interface's fields) follows the glossary, and the constant that holds a stored text carries the
glossary's name (`keys::MAIN_PROFILE = "account.owner"`). The map from each concept to its
stored name in each layer is [docs/domain-model.md](../domain-model.md); tests pin the stored
texts (`keys.rs`, `sync/wire.rs`, the backup format in `store/model.rs`).

## Considered Options

- **Rename the stored names too** (a SQLite migration, a Supabase migration, a backup format 2).
  Rejected: the server migration is a manual deploy, devices on the old and the new version
  would stop understanding each other mid-rollout, and backup files would exist in two shapes
  forever. All of it to change words only a contributor reads.
- **Leave the code as it was** (`owner`, `watched`, "link" in identifiers). Rejected: the code is
  what a contributor reads first, and two names for one concept is how a rule gets enforced in
  one place and forgotten in the other (the main profile was protected in the shell, not in the
  core).

## Consequences

- A stored name never changes its text. A new stored name uses the glossary's word from the start.
- Comments written before the glossary may still say "link"; they change when their code does.
