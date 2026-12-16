import type { Video } from "./types";

/** A video counts as watched past this share of its length (same as the backend's). */
export const FINISHED = 0.92;

const main = (v: Video) => (v.season ?? 0) > 0;

/** Watching order: seasons 1, 2…, then extras (season 0 or none), each by episode. */
export function sortEpisodes(videos: Video[]): Video[] {
  const rank = (v: Video) => (main(v) ? (v.season as number) : Number.MAX_SAFE_INTEGER);
  return [...videos].sort((a, b) => rank(a) - rank(b) || (a.episode ?? 0) - (b.episode ?? 0));
}

/** The episode after `currentId` in the series itself; extras never come next. */
export function nextEpisode(videos: Video[], currentId: string): Video | undefined {
  const ordered = sortEpisodes(videos).filter(main);
  const i = ordered.findIndex((v) => v.id === currentId);
  return i >= 0 ? ordered[i + 1] : undefined;
}
