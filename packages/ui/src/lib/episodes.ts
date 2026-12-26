import { isDayOnly } from "./i18n/index.svelte";
import type { Progress, Video } from "./types";

/** A video counts as watched past this share of its length (same as the backend's). */
export const FINISHED = 0.92;

/**
 * How a video that stopped by itself ended. Well before the credits (under 90% with more than
 * two minutes left) the link dropped: a failure, and the next source picks up there. Anything
 * else is the real end and counts as watched to the end, whatever share the player last
 * reported, so an end at 91% marks the episode seen and queues the next one like 99% does.
 */
export function endOf(time: number, duration: number): "cutShort" | "finished" {
  return duration > 0 && time < duration * 0.9 && duration - time > 120 ? "cutShort" : "finished";
}

const main = (v: Video) => (v.season ?? 0) > 0;

/** Where a season sorts: 1, 2…, then the extras (season 0, or none) last. */
const seasonRank = (season: number) => (season > 0 ? season : Number.MAX_SAFE_INTEGER);

/** Watching order: seasons 1, 2…, then extras (season 0 or none), each by episode. */
export function sortEpisodes(videos: Video[]): Video[] {
  const rank = (v: Video) => seasonRank(v.season ?? 0);
  return [...videos].sort((a, b) => rank(a) - rank(b) || (a.episode ?? 0) - (b.episode ?? 0));
}

/**
 * Whether the add-on numbers seasons. Some (anime, kitsu ids) give none at all: their videos
 * are the episodes themselves, not extras.
 */
export function hasSeasons(videos: Video[]): boolean {
  return videos.some(main);
}

/** One season's videos in episode order (add-ons may list the newest first). */
export function seasonEpisodes(videos: Video[], season: number | null): Video[] {
  return sortEpisodes(videos).filter((v) => (v.season ?? 0) === season);
}

/**
 * The series' own episodes in order, extras left out. Some add-ons (anime, kitsu ids) give no
 * seasons at all: then every video is an episode.
 */
export function seriesEpisodes(videos: Video[]): Video[] {
  const sorted = sortEpisodes(videos);
  const own = sorted.filter(main);
  return own.length ? own : sorted;
}

/**
 * What the player offers after `currentId`: the episode right after it in the series; extras
 * never come next. Seen marks don't matter here (someone rewatching keeps going in order).
 */
export function nextEpisode(videos: Video[], currentId: string): Video | undefined {
  const ordered = seriesEpisodes(videos);
  const i = ordered.findIndex((v) => v.id === currentId);
  return i >= 0 ? ordered[i + 1] : undefined;
}

const atItsEnd = (p: Progress | null) => !!p && p.durationSecs > 0 && p.positionSecs / p.durationSecs >= FINISHED;

/** The title as it was when its player opened, before anything of this showing was saved. */
export interface Before {
  /** The episodes marked as seen. */
  seen: Set<string>;
  /** The one "Continue watching" had, if the title was there. */
  waiting: string | null;
}

/**
 * What "Continue watching" moves on to once `currentId` was watched to its end (R-LIB-5), and the
 * place saved in it (null: its start). `picked`: the episode the person went to instead of the next.
 *
 * The first episode after this one that is waiting or was never seen; with all of them seen, the
 * series is being watched again and goes on in order. An extra has none after it: the series goes
 * back to where it was. `place` answers the position saved for an episode.
 */
export async function episodeToQueue(
  videos: Video[],
  currentId: string,
  { seen, waiting }: Before,
  place: (id: string) => Promise<Progress | null>,
  picked?: Video,
  now = Date.now(),
): Promise<{ video: Video; at: Progress | null } | null> {
  const own = seriesEpisodes(videos);
  const i = own.findIndex((v) => v.id === currentId);
  const later = i < 0 ? [] : own.slice(i + 1);
  let choices = later.filter(
    // Watched again, a series isn't over because a new season was announced.
    (v) => v.id === waiting || (!seen.has(v.id) && (v === later[0] || !seen.has(currentId) || !upcoming(v, now))),
  );
  if (i < 0 && videos.some((v) => v.id === currentId)) {
    const left = videos.find((v) => v.id === waiting && v.id !== currentId);
    const next = own.some((v) => seen.has(v.id)) ? resumeEpisode(videos, seen) : undefined;
    choices = left ? [left] : next && !seen.has(next.id) ? [next] : [];
  }
  if (picked) choices.unshift(picked);
  for (const video of choices) {
    const at = await place(video.id);
    const started = !!at && at.positionSecs > 0;
    if (atItsEnd(at) || (seen.has(video.id) && video.id !== waiting && !started)) continue;
    return { video, at: started ? at : null };
  }
  return later.length ? { video: later[0], at: null } : null;
}

/**
 * The next episode as something to play: what the player offers, gathers sources for and starts
 * by itself. One only announced is none of that (no add-on has it yet); it still waits in
 * "Continue watching".
 */
export function nextToPlay(next: Video | null | undefined, now = Date.now()): Video | null {
  return next && !upcoming(next, now) ? next : null;
}

/**
 * Where the title page's Watch starts: the episode Home's "Continue watching" has of the series
 * (`continuing`), whatever is marked around it, so that both name the same one. Without it, the
 * first unseen episode after the last seen one (someone who marked season 3 doesn't start over at
 * S1 E1 because an early episode was never marked), else the first unseen one; a finished series
 * starts over at S1 E1 rather than at an unwatched extra.
 */
export function resumeEpisode(videos: Video[], seen: Set<string>, continuing?: string | null): Video | undefined {
  const left = continuing ? videos.find((v) => v.id === continuing) : undefined;
  if (left) return left;
  const all = sortEpisodes(videos);
  const own = seriesEpisodes(videos);
  const unseen = (v: Video) => !seen.has(v.id);
  let last = -1;
  own.forEach((v, i) => {
    if (seen.has(v.id)) last = i;
  });
  return own.slice(last + 1).find(unseen) ?? own.find(unseen) ?? own[0] ?? all.find(unseen) ?? all[0];
}

/**
 * The seasons to pick from, in watching order: 1, 2…, then the extras (season 0, or none). An
 * add-on that numbers no seasons (anime) gives just one, 0: its episodes.
 */
export function seasonList(videos: Video[]): number[] {
  return [...new Set(videos.map((v) => v.season ?? 0))].sort((a, b) => seasonRank(a) - seasonRank(b));
}

export interface SeasonSummary {
  /** 0: the extras, or every episode when the add-on numbers no seasons. */
  season: number;
  /** How many episodes it has. */
  total: number;
  /** How many of them are seen. */
  seen: number;
  /** The dates of its first and last episodes, when the add-on says any. */
  from?: string;
  to?: string;
  /** Announced, with nothing out yet: `from` is the day it comes. */
  soon?: boolean;
}

/** What the season picker says of each season, in watching order. */
export function seasonSummaries(videos: Video[], seen: Set<string>, now = Date.now()): SeasonSummary[] {
  return seasonList(videos).map((season) => {
    const own = videos.filter((v) => (v.season ?? 0) === season);
    const dates = own.flatMap((v) => (v.released && !Number.isNaN(Date.parse(v.released)) ? [v.released] : []));
    dates.sort((a, b) => Date.parse(a) - Date.parse(b));
    const count = { season, total: own.length, seen: own.filter((v) => seen.has(v.id)).length };
    // An announced season often has a date for its first episode only: the others come after it.
    return dates.length ? { ...count, from: dates[0], to: dates.at(-1), soon: outAt(dates[0]) > now } : count;
  });
}

/** Up to here a season shows whole on the title page (about three screens of a phone). */
export const LONG_SEASON = 16;
/** How many episodes of a longer one show at first. */
const LONG_SEASON_SHOWS = 10;
/** Fewer than this left out at either end are shown too: a button would save nothing. */
const WORTH_HIDING = 5;

/**
 * The part of a season the title page draws before "Show all": `episodes.slice(from, to)`.
 * A long season (a soap opera, One Piece) starts at the episode before `openedAt`, where the
 * person was as the page opened, or at its first when that is in another season. It stretches
 * as far as it takes to have every episode of `inSight` too (the one to watch next by now, the
 * one selected).
 */
export function episodeWindow(
  episodes: Video[],
  openedAt: string | null | undefined,
  inSight: (string | null | undefined)[] = [],
): { from: number; to: number } {
  const n = episodes.length;
  if (n <= LONG_SEASON) return { from: 0, to: n };
  const index = (id: string | null | undefined) => episodes.findIndex((v) => v.id === id);
  // Near the end of the season there is less than a list's worth left: it starts earlier.
  const start = Math.max(0, Math.min(index(openedAt) - 1, n - LONG_SEASON_SHOWS));
  const also = inSight.map(index).filter((i) => i >= 0);
  let from = Math.min(start, ...also);
  let to = Math.max(start + LONG_SEASON_SHOWS, ...also.map((i) => i + 1));
  if (from < WORTH_HIDING) from = 0;
  if (n - to < WORTH_HIDING) to = n;
  return { from, to };
}

/** The season an episode list opens on: the one of the episode playing, else the first. */
export function seasonOf(videos: Video[], currentId: string): number | null {
  const at = videos.find((v) => v.id === currentId);
  return at ? (at.season ?? 0) : (seasonList(videos)[0] ?? null);
}

/**
 * The ids of the episodes that are out, for marking many as seen at once. An add-on often dates
 * only the next one of a season: those after it, with no date, aren't out either. Without any
 * date everything counts as out, and an extra is judged by its own alone.
 */
export function airedEpisodes(videos: Video[], now = Date.now()): Set<string> {
  let ahead = false;
  const aired = new Set<string>();
  const main = seriesEpisodes(videos);
  for (const v of main) {
    if (upcoming(v, now)) ahead = true;
    else if (!ahead || (v.released && !Number.isNaN(Date.parse(v.released)))) aired.add(v.id);
  }
  const own = new Set(main.map((v) => v.id));
  for (const v of videos) if (!own.has(v.id) && !upcoming(v, now)) aired.add(v.id);
  return aired;
}

/**
 * When something dated `released` comes out. A day without an hour is written as midnight UTC,
 * still the evening before in the Americas: there it comes with this device's day, the one its
 * date is shown as.
 */
function outAt(released: string): number {
  const at = Date.parse(released);
  if (!isDayOnly(released)) return at;
  const [year, month, day] = released.slice(0, 10).split("-").map(Number);
  return Math.max(at, new Date(year, month - 1, day).getTime());
}

/** An episode announced but not out yet (no add-on has it to play). */
export function upcoming(v: Video, now = Date.now()): boolean {
  return !!v.released && outAt(v.released) > now;
}
