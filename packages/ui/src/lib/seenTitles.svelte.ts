// Which titles the profile in use has seen (R-LIB-11): their posters carry a small check, and
// "Hide what I've seen" leaves them out of the rows (R-LIB-12). The rule is the core's
// (`tutio_core::seen`), from this device's own data: no add-on is asked.
//
// The layout asks as each page opens, and after a sync; the title page after a mark.
import { api } from "./api";
import { cacheRevision } from "./cache";
import { hasNewEpisode } from "./newEpisodes.svelte";
import { isKids, viewer } from "./session.svelte";
import { pageIdOf } from "./titleIds";
import type { SeenMark } from "./types";
import { ui } from "./ui.svelte";

/** The ids, and the profile they are for: another profile's never show. */
let seen = $state.raw<{ who: string; ids: ReadonlySet<string> } | null>(null);
/** The ask that is out, what it is for and since when. */
let out: { who: string; revision: number; asked: number; answer: Promise<void> } | null = null;

const known = () => (seen?.who === viewer() ? seen.ids : null);
/** By the id of the title's card, or the one its page goes by. */
const has = (ids: ReadonlySet<string>, id: string) => ids.has(id) || ids.has(pageIdOf(id) ?? id);

/** The title was seen whole, as far as it goes. A series with a new episode wasn't: its own
 * badge says so, in the check's place. */
export function showsSeen(id: string): boolean {
  const ids = known();
  return !!ids && has(ids, id) && !hasNewEpisode(id);
}

/** Asks again. What was there stays when it fails, or when the answer comes after a switch to
 * another profile or a sync (an old answer is only good when there is none). `changed`: a mark
 * was just saved, which an ask already out may have missed. */
export function refreshSeen(changed = false): Promise<void> {
  const who = viewer();
  const revision = cacheRevision();
  if (!changed && out?.who === who && out.revision === revision) return out.answer;
  const mine = { who, revision, asked: performance.now(), answer: Promise.resolve() };
  mine.answer = api
    .seenTitles()
    .then((ids) => {
      const latest = out === mine && cacheRevision() === revision;
      if (viewer() === who && (latest || !known())) seen = { who, ids: new Set(ids) };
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

/** How long after the ask a list still waits for the answer. Later than that it shows whole, and
 * stays so: cards never leave under the eyes. The first answer of all is worth a longer wait:
 * without it nothing at all would be left out. */
export const SEEN_WAIT_MS = 300;
export const FIRST_SEEN_WAIT_MS = 1000;

/** What to leave out of a list, by what is known now; `null`: nothing. A kids profile keeps
 * everything: children see the same film again and again, and the switch is a grown-up's. */
export function seenNow(): ((id: string) => boolean) | null {
  const ids = ui.hideSeen && !isKids() ? known() : null;
  return ids && ((id) => has(ids, id) && !hasNewEpisode(id));
}

/**
 * The same, for a list still being read. It keeps to what was seen by now, so a title finished
 * while the list is on screen leaves the next time the page opens.
 */
export async function seenFilter(list: Promise<unknown>): Promise<((id: string) => boolean) | null> {
  if (!ui.hideSeen || isKids()) return null;
  if (out?.who !== viewer() && !known()) void refreshSeen();
  // The page just opened, and asked: a title finished a moment ago is in the answer to come.
  const ask = out?.who === viewer() ? out : null;
  if (ask) {
    const left = ask.asked + (known() ? SEEN_WAIT_MS : FIRST_SEEN_WAIT_MS) - performance.now();
    // While the list itself is still on its way, waiting costs nothing.
    const late = Promise.all([list, new Promise((r) => setTimeout(r, left))]);
    await Promise.race([ask.answer, late]);
  }
  return seenNow();
}
