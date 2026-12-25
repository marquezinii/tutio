import type { SkipSegment } from "#lib/types.ts";

/**
 * Skipping openings and recaps without asking (a preference, off by default). Each part goes by
 * itself once, and not at all when the video is already past it: somebody who seeks back into it
 * wants to see it. Only the ones Tutio is sure of: a time a single person sent to the community gets
 * its button and nothing else. Credits never do: the next episode, or a scene after them, is the
 * person's to choose.
 */
export function autoSkipper() {
  let done = new Set<number>();
  return {
    /** Another source: its parts are others. */
    reset() {
      done = new Set();
    },
    /** The part to jump over now, when `time` is inside one that hasn't gone by itself yet. */
    next(segments: SkipSegment[], time: number): SkipSegment | null {
      const goes = (s: SkipSegment) => s.sure && (s.kind === "intro" || s.kind === "recap");
      const part = segments.find((s) => goes(s) && !done.has(s.start) && time >= s.start && time < s.end - 1);
      for (const s of segments) if (s === part || time >= s.end - 1) done.add(s.start);
      return part ?? null;
    },
  };
}
