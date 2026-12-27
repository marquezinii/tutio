// Which followed series have a new episode (R-DESC-2): their cards carry a small mark. The rule
// is the core's (`episodes::has_new_episode`); the answer comes with the calendar, which reads
// the title pages from the cache (asking the add-ons again only past 12 hours).
//
// Home, the library and the calendar ask once when they load; asks while one is out share it.
import { api } from "./api";
import { cacheRevision } from "./cache";
import { viewer } from "./session.svelte";
import type { Calendar } from "./types";

/** The marks, and the profile they are for: another profile's never show. */
let marks = $state.raw<{ who: string; ids: Set<string> } | null>(null);
/** The ask that is out: whose it is, and whether it asks again for what failed a moment ago. */
let out: { who: string; revision: number; retry: boolean; answer: Promise<Calendar> } | null = null;

/** The series `metaId` has a new episode, as of the last answer for the active profile. */
export function hasNewEpisode(metaId: string): boolean {
  return marks?.who === viewer() && marks.ids.has(metaId);
}

/** Takes the marks from a calendar answer. */
export function noteCalendar(c: Calendar) {
  marks = { who: viewer(), ids: new Set(c.newEpisodes) };
}

/** Asks again; the marks stay as they are when it fails, or when the answer comes after a switch
 * to another profile. `retry`: the person asked, so also for what failed a moment ago. */
export function refreshNewEpisodes(retry = false): Promise<Calendar> {
  const who = viewer();
  const revision = cacheRevision();
  if (out?.who === who && out.revision === revision && (out.retry || !retry)) return out.answer;
  const answer = api
    .calendar(retry)
    .then((c) => {
      if (out?.answer === answer && viewer() === who && cacheRevision() === revision) noteCalendar(c);
      return c;
    })
    .finally(() => {
      if (out?.answer === answer) out = null;
    });
  out = { who, revision, retry, answer };
  return answer;
}
