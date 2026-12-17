import type { Stream } from "./types";

/**
 * Where a title's trailer opens: the first YouTube id as a YouTube page, else the first https
 * link. Anything else (magnets, plain http, odd ids) is skipped, since it opens outside Tutio.
 */
export function trailerLink(streams: Stream[] | undefined): string | null {
  for (const s of streams ?? []) {
    if (s.ytId && /^[\w-]{6,20}$/.test(s.ytId)) return `https://www.youtube.com/watch?v=${s.ytId}`;
    const link = s.externalUrl ?? s.url;
    if (link && /^https:\/\//i.test(link)) return link;
  }
  return null;
}
