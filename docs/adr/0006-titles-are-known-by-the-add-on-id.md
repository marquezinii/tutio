# Titles and videos are known by the add-on's id

A title, an episode or a movie is identified by the id its add-on gives it (`tt0903747`,
`tt0903747:1:2`, `kitsu:1376`), kept as an opaque text: the library, progress, seen marks,
"Continue watching" and sync all key on it, and Tutio never maps one add-on's id to another's.
Tutio has no catalog of its own (ADR 0001), so it has no id of its own to map to; mapping between
IMDb, TMDB, Kitsu and the rest would need a service or a database the project can't run for free,
and a wrong match would mix two people's histories in a way nobody can undo.

## Considered Options

- **A Tutio id per title, mapped from every add-on's id** (as a metadata service would). Rejected:
  needs a mapping source (a paid API or a large offline table), and every miss or wrong match
  shows up as lost progress.
- **Key by id and type together** (a movie and a series from an add-on that reuses numbers would
  stay apart). Postponed: it changes the stored keys locally and on the sync server (ADR 0005),
  and no such collision has been reported; the common add-ons put the type in the id.

## Consequences

- The same film from two catalog add-ons with different ids is two titles: two progress rows, two
  seen marks, two cards. The default catalog add-on uses IMDb ids, as most source add-ons do.
- When a title's own page names its IMDb id (as its id, or as the video a film plays:
  `behaviorHints.defaultVideoId`), Tutio goes by that one (`AddonClient::meta`): it is the add-on's
  word, not a mapping of ours. Nothing kept under the card's id is rewritten; the title's page
  reads both. The device remembers the pairs it met (`ui/lib/titleIds.ts`), so that the card shows what
  its page keeps: the seen mark, and the library button of Home's highlight.
- Reading a season and an episode out of an id is a guess per format (`autopick::episode_of`,
  `import::meta_id_of`, the player's file hint), made where it is needed; nothing stores them.
