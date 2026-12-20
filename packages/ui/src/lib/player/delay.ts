// Subtitle and audio delay (sync), in seconds, as mpv counts them: a positive subtitle delay
// shows each line later, a positive audio delay plays the sound later (the picture comes first).
//
// The delay belongs to the file being played, not to a title or a preference: another source
// is another file, cut and timed its own way. So it starts at 0 with every source the player
// opens (the player page sets it back on each attempt, and when it leaves), and it is never
// saved. Desktop (mpv) shifts every subtitle track and the audio; Android shifts every
// subtitle track (PlayerPlugin.kt, `ShiftedRenderer`) but has no audio delay at all (Media3 keeps
// time by the audio itself), so the page offers only the subtitle one there.

/** One tap, or one Z / X. */
export const DELAY_STEP = 0.1;
/** Furthest either way. A file further off than this is the wrong file, not a sync problem. */
export const DELAY_LIMIT = 30;

/** Kept to tenths: ten steps of 0.1 make exactly 1, and -0 reads as 0. */
export function clampDelay(secs: number): number {
  if (!Number.isFinite(secs)) return 0;
  const tenths = Math.round(Math.min(DELAY_LIMIT, Math.max(-DELAY_LIMIT, secs)) * 10);
  return tenths === 0 ? 0 : tenths / 10;
}

/** One step earlier (-1) or later (+1) from `current`. */
export function stepDelay(current: number, dir: 1 | -1): number {
  return clampDelay(current + dir * DELAY_STEP);
}

/** "+0.3 s", "−1.2 s", "0.0 s", in the interface's language (pt-BR: "+0,3 s"). */
export function formatDelay(secs: number, locale: string): string {
  const n = new Intl.NumberFormat(locale, {
    minimumFractionDigits: 1,
    maximumFractionDigits: 1,
    signDisplay: "exceptZero",
  }).format(clampDelay(secs));
  return `${n} s`;
}
