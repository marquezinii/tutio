// What the player offers while the credits run: the next episode, without a countdown (that is
// the real end's), and the way to a scene after them. Credits and scenes never go by themselves.
import type { SkipSegment, Video } from "#lib/types.ts";

/** What may come after the last credits and still be part of them: a studio's logo (seconds). */
const LOGOS = 15;
/** Credits and a scene this close were timed by different people: nothing is between them. */
const NEXT_TO = 2;
/** How long the credits' button stays over them by itself, in seconds. */
const SAID = 10;

/** The credits the film is in now, up to the end of the file when only a logo comes after them. */
export function creditsAt(segments: SkipSegment[], time: number, duration: number): SkipSegment | null {
  const now = segments.find((s) => s.kind === "credits" && time >= s.start && time < s.end);
  if (now) return now;
  const last = segments.filter((s) => s.kind === "credits").at(-1);
  if (!last || time < last.end || duration - last.end > LOGOS) return null;
  return segments.some((s) => s.start >= last.end) ? null : last;
}

/** The scene still to come when the film is in `credits`, or null. */
export function sceneAfter(segments: SkipSegment[], credits: SkipSegment): SkipSegment | null {
  return segments.find((s) => s.kind === "scene" && s.start >= credits.end) ?? null;
}

/**
 * Where skipping `part` leads: its end, or the scene right after it when it is the credits. With
 * something nobody timed in between, it stops there instead: it may well be another scene.
 */
export function skipTarget(segments: SkipSegment[], part: SkipSegment): { to: number; scene: boolean } {
  const scene = part.kind === "credits" ? sceneAfter(segments, part) : null;
  return scene && scene.start - part.end <= NEXT_TO ? { to: scene.start, scene: true } : { to: part.end, scene: false };
}

/**
 * Whether the button of `part` stays over the picture without the controls. The credits', which
 * may roll for ten minutes, only as they start, and not for who chose to watch them; from then on
 * it comes and goes with the controls.
 */
export function staysOver(part: SkipSegment, time: number, creditsChosen: boolean): boolean {
  return part.kind !== "credits" || (!creditsChosen && time < part.start + SAID);
}

/** Whether the next episode is offered now: in the credits, to whoever lets episodes follow each other. */
export function offerNext(now: {
  segments: SkipSegment[];
  time: number;
  duration: number;
  /** The episode after this one, when it can be played. */
  following: Video | null;
  autoNext: boolean;
  /** The person chose the credits of this episode. */
  dismissed: boolean;
}): boolean {
  return now.autoNext && !now.dismissed && !!now.following && !!creditsAt(now.segments, now.time, now.duration);
}
