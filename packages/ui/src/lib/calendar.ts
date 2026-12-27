// The calendar page's days: the followed series' episodes grouped by the day they come out,
// coming ones first, then the ones just out. Dates without a time of their own (an air date)
// keep their day everywhere, as the title page shows them (`formatDate`).
import { isDayOnly } from "./i18n/index.svelte";
import type { CalendarEpisode } from "./types";

export interface DayGroup {
  /** `YYYY-MM-DD`. */
  key: string;
  episodes: CalendarEpisode[];
}

const pad = (n: number) => String(n).padStart(2, "0");

/** A day's key on this device's calendar. */
export function localKey(d: Date): string {
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}

/** The day an episode comes out: the air date itself, or the local day of its time. */
export function dayKey(released: string): string {
  return isDayOnly(released) ? released.slice(0, 10) : localKey(new Date(released));
}

/** The key `days` away from `key`. */
export function shiftKey(key: string, days: number): string {
  const d = new Date(`${key}T00:00:00Z`);
  d.setUTCDate(d.getUTCDate() + days);
  return d.toISOString().slice(0, 10);
}

/** "today", "tomorrow" or "yesterday" for `key`, seen from `today`; null for any other day. */
export function nearDay(key: string, today: string): "today" | "tomorrow" | "yesterday" | null {
  if (key === today) return "today";
  if (key === shiftKey(today, 1)) return "tomorrow";
  if (key === shiftKey(today, -1)) return "yesterday";
  return null;
}

/**
 * The episodes by day: `upcoming` from today on, the nearest day first; `recent` before today,
 * the newest day first. Within a day the backend's order stays (time, then series).
 */
export function groupByDay(episodes: CalendarEpisode[], today: string): { upcoming: DayGroup[]; recent: DayGroup[] } {
  const days = new Map<string, CalendarEpisode[]>();
  for (const e of episodes) {
    const key = dayKey(e.released);
    const list = days.get(key);
    if (list) list.push(e);
    else days.set(key, [e]);
  }
  const groups = [...days].map(([key, list]) => ({ key, episodes: list }));
  return {
    upcoming: groups.filter((g) => g.key >= today).sort((a, b) => a.key.localeCompare(b.key)),
    recent: groups.filter((g) => g.key < today).sort((a, b) => b.key.localeCompare(a.key)),
  };
}
