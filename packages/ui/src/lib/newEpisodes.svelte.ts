// Which followed series have a new episode (R-DESC-2): their cards carry a small mark. The rule
// is the core's (`episodes::has_new_episode`); the answer comes with the calendar, which reads
// the title pages from the cache (asking the add-ons again only past 12 hours).
//
// Home and the library ask once when they load; asks while one is out share it.
import { api } from "./api";
import type { Calendar } from "./types";

const state = $state<{ ids: Set<string> }>({ ids: new Set() });
let out: Promise<Calendar> | null = null;

/** The series `metaId` has a new episode, as of the last answer. */
export function hasNewEpisode(metaId: string): boolean {
  return state.ids.has(metaId);
}

/** Takes the marks from a calendar answer (the calendar page has one anyway). */
export function noteCalendar(c: Calendar) {
  state.ids = new Set(c.newEpisodes);
}

/** Asks again; the marks stay as they are when it fails. */
export function refreshNewEpisodes(): Promise<Calendar> {
  out ??= api
    .calendar()
    .then((c) => {
      noteCalendar(c);
      return c;
    })
    .finally(() => (out = null));
  return out;
}
