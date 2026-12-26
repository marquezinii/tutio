// What is drawn on the player's timeline besides the position: where the film is cut into
// chapters and parts, and what the place under the pointer is called. And which position a screen
// reader hears.
import type { Chapter, SkipSegment } from "#lib/types.ts";

/** Two cuts closer than this, in pixels, are the same place. */
const APART = 6;
/** More chapters than this, or a bar narrower than this, and their cuts are only noise. */
const MOST_CHAPTERS = 60;
const NARROWEST = 320;

/**
 * Where the bar is cut, as shares of its length: at the edges of the parts, then at the chapters
 * that aren't already there.
 */
export function cuts(bar: { parts: SkipSegment[]; chapters: Chapter[]; duration: number; width: number }): number[] {
  const { parts, chapters, duration, width } = bar;
  if (!(duration > 0) || !(width > 0)) return [];
  const some = chapters.length <= MOST_CHAPTERS && width >= NARROWEST;
  const wanted = [...parts.flatMap((p) => [p.start, p.end]), ...(some ? chapters.map((c) => c.time) : [])];
  const kept: number[] = [];
  for (const share of wanted.map((secs) => secs / duration)) {
    const clear = share * width >= APART && (1 - share) * width >= APART;
    if (clear && kept.every((k) => Math.abs(k - share) * width >= APART)) kept.push(share);
  }
  return kept.sort((a, b) => a - b);
}

/** A step longer than this, in seconds, is a jump: a film played at 2× moves less between two reports. */
const JUMP = 2;

/**
 * The position a screen reader is given: `told` is what it has, `seen` the last one shown and `now`
 * the one shown now. It reads a focused slider aloud each time it changes, so with `quiet` (focused,
 * the film running) it only hears of the jumps.
 */
export function tellPlace({ told, seen, now, quiet }: { told: number; seen: number; now: number; quiet: boolean }): number {
  return quiet && Math.abs(now - seen) <= JUMP ? told : now;
}

/** The cuts as a CSS mask: the film shows through each one, whatever is drawn on the bar. */
export function cutMask(shares: number[]): string {
  if (!shares.length) return "none";
  const stops: string[] = [];
  let from = "";
  for (const share of shares) {
    const at = `${+(share * 100).toFixed(3)}%`;
    stops.push(`#000 ${from}calc(${at} - 1px)`, `#0000 calc(${at} - 1px) calc(${at} + 1px)`);
    from = `calc(${at} + 1px) `;
  }
  return `linear-gradient(to right, ${stops.join(", ")}, #000 ${from.trim()})`;
}

/**
 * What the place at `secs` is: a part (named in the person's language), or the chapter's own
 * title. Null when it has no name: some files title their chapters with their own times.
 */
export function placeAt(secs: number, parts: SkipSegment[], chapters: Chapter[]): { part: SkipSegment["kind"] } | { chapter: string } | null {
  const part = parts.find((p) => secs >= p.start && secs < p.end);
  if (part) return { part: part.kind };
  let here: Chapter | null = null;
  for (const c of chapters) if (c.time <= secs && (!here || c.time >= here.time)) here = c;
  const chapter = here?.title?.trim() ?? "";
  return /\p{L}/u.test(chapter) ? { chapter } : null;
}
