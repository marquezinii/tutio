import type { Video } from "./types";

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

/**
 * Where the title page's Watch starts: the first unseen episode after the last seen one
 * (someone who marked season 3 doesn't start over at S1 E1 because an early episode was never
 * marked), else the first unseen one; a finished series starts over at S1 E1 rather than at an
 * unwatched extra.
 */
export function resumeEpisode(videos: Video[], seen: Set<string>): Video | undefined {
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

/** The season an episode list opens on: the one of the episode playing, else the first. */
export function seasonOf(videos: Video[], currentId: string): number | null {
  const at = videos.find((v) => v.id === currentId);
  return at ? (at.season ?? 0) : (seasonList(videos)[0] ?? null);
}

/** An episode announced but not out yet (no add-on has it to play). */
export function upcoming(v: Video, now = Date.now()): boolean {
  const at = v.released ? Date.parse(v.released) : Number.NaN;
  return at > now;
}
