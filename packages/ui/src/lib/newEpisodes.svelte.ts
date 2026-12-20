// Which followed series have a new episode (R-DESC-2): their cards carry a small mark. The rule
// is the core's (`episodes::has_new_episode`); the answer comes with the calendar, which reads
// the title pages from the cache (asking the add-ons again only past 12 hours).
//
// Home and the library ask once when they load; asks while one is out share it.
import { api } from "./api";
import { session } from "./session.svelte";
import type { Calendar } from "./types";

/** The marks, and the profile they are for: another profile's never show. */
const state = $state<{ ids: Set<string>; profile: number }>({ ids: new Set(), profile: 0 });
let out: Promise<Calendar> | null = null;

/** The series `metaId` has a new episode, as of the last answer for the active profile. */
export function hasNewEpisode(metaId: string): boolean {
  return state.profile === session.active && state.ids.has(metaId);
}

/** Takes the marks from a calendar answer (the calendar page has one anyway). */
export function noteCalendar(c: Calendar, profile = session.active) {
  state.ids = new Set(c.newEpisodes);
  state.profile = profile;
}

/** Asks again; the marks stay as they are when it fails. */
export function refreshNewEpisodes(): Promise<Calendar> {
  const profile = session.active;
  out ??= api
    .calendar()
    .then((c) => {
      noteCalendar(c, profile);
      return c;
    })
    .finally(() => (out = null));
  return out;
}
