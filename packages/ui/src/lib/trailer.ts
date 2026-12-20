import type { Stream, Trailers } from "./types";

/** One trailer: a YouTube video, or a plain https link to a video file. */
export type Trailer = { youtube: string } | { link: string };

/** A YouTube video id as YouTube writes them: it goes into an address, nothing else may. */
const isYoutubeId = (id: string | null | undefined): id is string => !!id && /^[\w-]{6,20}$/.test(id);

const watchPage = (id: string) => `https://www.youtube.com/watch?v=${id}`;

/** A trailer's plain https link to a video file, if it has one. */
function httpsLink(s: Stream): string | null {
  const link = s.externalUrl ?? s.url;
  return link && /^https:\/\//i.test(link) ? link : null;
}

/**
 * Where a title's trailer opens: the first YouTube id as a YouTube page, else the first https
 * link. Anything else (magnets, plain http, odd ids) is skipped, since it opens outside Tutio.
 */
export function trailerLink(streams: Stream[] | undefined): string | null {
  for (const s of streams ?? []) {
    if (isYoutubeId(s.ytId)) return watchPage(s.ytId);
    const link = httpsLink(s);
    if (link) return link;
  }
  return null;
}

/**
 * Every trailer of a title, best first: TMDB's in the app's language (dubbed or subtitled),
 * the add-on's own, then TMDB's English ones (for titles whose add-on sends none). Each once.
 * The player moves down the list when YouTube refuses one.
 */
export function trailerList(fromTmdb: Trailers | null | undefined, streams: Stream[] | undefined): Trailer[] {
  const list: Trailer[] = [];
  const seen = new Set<string>();
  const add = (t: Trailer) => {
    const key = "youtube" in t ? t.youtube : t.link;
    if (seen.has(key)) return;
    seen.add(key);
    list.push(t);
  };
  for (const id of fromTmdb?.local ?? []) if (isYoutubeId(id)) add({ youtube: id });
  for (const s of streams ?? []) {
    if (isYoutubeId(s.ytId)) {
      add({ youtube: s.ytId });
      continue;
    }
    const link = httpsLink(s);
    if (link) add({ link });
  }
  for (const id of fromTmdb?.other ?? []) if (isYoutubeId(id)) add({ youtube: id });
  return list;
}

/** The trailer's own page, to open outside Tutio (YouTube's app on a phone). */
export function trailerHref(t: Trailer): string {
  return "youtube" in t ? watchPage(t.youtube) : t.link;
}

export const YOUTUBE_EMBED = "https://www.youtube-nocookie.com";

/**
 * The player for a YouTube trailer: YouTube's no-cookie address (no tracking cookies until it
 * plays), starting at once, its captions and menus in the app's language, no other channels'
 * videos at the end. `origin` lets the page hear the player say it can't play the video.
 */
export function embedUrl(id: string, origin: string, locale: string): string {
  const q = new URLSearchParams({
    autoplay: "1",
    playsinline: "1",
    rel: "0",
    enablejsapi: "1",
    origin,
    hl: locale,
  });
  return `${YOUTUBE_EMBED}/embed/${id}?${q}`;
}

/**
 * What the YouTube player told the page (it posts JSON strings once asked to listen): a refusal
 * (embedding switched off, removed, region-locked: the next trailer is tried), the end of the
 * video, or nothing of interest. Only its own frame's origin counts.
 */
export function playerEvent(origin: string, data: unknown): { error: number } | { ended: true } | null {
  if (origin !== YOUTUBE_EMBED || typeof data !== "string") return null;
  let msg: { event?: unknown; info?: unknown };
  try {
    msg = JSON.parse(data);
  } catch {
    return null;
  }
  if (msg.event === "onError" && typeof msg.info === "number") return { error: msg.info };
  if (msg.event === "onStateChange" && msg.info === 0) return { ended: true };
  if (msg.event === "infoDelivery" && (msg.info as { playerState?: unknown } | null)?.playerState === 0) return { ended: true };
  return null;
}
