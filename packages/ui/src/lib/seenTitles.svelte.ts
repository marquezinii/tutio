// Which titles the profile in use has seen (R-LIB-11): their posters carry a small check, and
// "Hide what I've seen" leaves them out of the rows (R-LIB-12). The rule is the core's
// (`tutio_core::seen`), from this device's own data: no add-on is asked.
//
// The layout asks as each page opens, and after a sync; the title page after a mark.
import { api } from "./api";
import { cacheRevision } from "./cache";
import { hasNewEpisode } from "./newEpisodes.svelte";
import { viewer } from "./session.svelte";
import type { SeenMark } from "./types";
import { ui } from "./ui.svelte";

/** The ids, and the profile they are for: another profile's never show. */
let seen = $state.raw<{ who: string; ids: ReadonlySet<string> } | null>(null);
/** The ask that is out, and what it is for. */
let out: { who: string; revision: number; answer: Promise<void> } | null = null;

const known = () => (seen?.who === viewer() ? seen.ids : null);

/** The title was seen whole, as far as it goes. A series with a new episode wasn't: its own
 * badge says so, in the check's place. */
export function showsSeen(id: string): boolean {
  return !!known()?.has(id) && !hasNewEpisode(id);
}

/** Asks again. What was there stays when it fails, or when the answer comes after a switch to
 * another profile or a sync. `changed`: a mark was just saved, which an ask already out may
 * have missed. */
export function refreshSeen(changed = false): Promise<void> {
  const who = viewer();
  const revision = cacheRevision();
  if (!changed && out?.who === who && out.revision === revision) return out.answer;
  const mine = { who, revision, answer: Promise.resolve() };
  mine.answer = api
    .seenTitles()
    .then((ids) => {
      if (out === mine && viewer() === who && cacheRevision() === revision) seen = { who, ids: new Set(ids) };
    })
    .catch(() => {})
    .finally(() => {
      if (out === mine) out = null;
    });
  out = mine;
  return mine.answer;
}

/** Marks made or taken off on screen, before they are saved: a film is its mark, and a series
 * without one of its episodes isn't seen. Whether an episode completes it, the answer says. */
export function noteSeen(items: SeenMark[], on: boolean) {
  // An answer on its way knows nothing of them.
  out = null;
  const ids = new Set(known());
  for (const { itemId, metaId } of items) {
    if (!on) ids.delete(metaId);
    else if (itemId === metaId) ids.add(metaId);
  }
  seen = { who: viewer(), ids };
}

/** How long a list waits for the first answer. Later than that it shows whole, and stays so:
 * cards never leave under the eyes. */
export const SEEN_WAIT_MS = 300;

/**
 * What to leave out of a list about to be shown; `null`: nothing. It keeps to what was seen by
 * now, so a title finished while the list is on screen leaves the next time the page opens.
 */
export async function seenFilter(): Promise<((id: string) => boolean) | null> {
  if (!ui.hideSeen) return null;
  // The page just opened, and asked: a title finished a moment ago is in the answer to come.
  const ask = out?.who === viewer() ? out.answer : known() ? null : refreshSeen();
  if (ask) await Promise.race([ask, new Promise((r) => setTimeout(r, SEEN_WAIT_MS))]);
  const ids = known();
  return ids && ((id) => ids.has(id) && !hasNewEpisode(id));
}
