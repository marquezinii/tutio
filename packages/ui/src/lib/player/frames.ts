// Decoder AutoTune (docs/decoder-autotune.md), the page's part. On Windows the player finds out by itself
// who decodes each film best (crates/tutio-player/src/tune.rs). A browser decodes as it likes: what is
// left to find out is whether it keeps up. Either way the page hears of a picture too heavy for this
// device, and automatic mode goes on with a lighter one (what that is: the core's `autopick/heavy.rs`).

/** The player's word that nothing here keeps up with the picture (`decoder-overwhelmed`): about how many
 * lines it has, its codec where that is known, and whether the film before it was too heavy too. */
export interface Overwhelmed {
  lines: number;
  codec: string;
  sure: boolean;
}

/** What a picture counts as, by its area: a wide film has fewer lines than its name says. */
export function linesOf(width: number, height: number): number {
  const pixels = width * height;
  return pixels < 1_200_000 ? 720 : pixels < 2_800_000 ? 1080 : pixels < 5_000_000 ? 1440 : 2160;
}

/** What a film does at a look: it goes by at its own pace, where somebody can see it; it waits for data;
 * it stands still with plenty loaded, which is how a browser waits for its own decoder; or none of that
 * (paused, in a jump, out of sight). */
export type Going = "runs" | "waits" | "stuck" | "off";

/** How a film is going, as a `<video>` counts it. */
export interface Frames {
  /** All there were so far, and those never shown. */
  total: number;
  dropped: number;
  going: Going;
}

/** This many seconds loaded are plenty: what the film stands still for isn't data. */
export const PLENTY_SECS = 5;

// A film that loses less than this goes on better where it is: all there is to do here is to leave its
// source (on Windows, `TOO_MUCH` in tune.rs).
const BEARABLE = 0.1;
// This many seconds of film lost beyond that: there is no other way to try first, so it takes more than
// one way takes on Windows. One frame in three lost: thirteen seconds.
const TOO_MUCH = 3;
// What opens, or lands somewhere else, loses a few whatever the device.
const SETTLE_LOOKS = 2;
/** How often to look. */
export const LOOK_MS = 1000;

/** Finds out whether a browser keeps up with a film. Looked at every `LOOK_MS`. */
export class FrameWatch {
  private last: Frames | null = null;
  private settling = SETTLE_LOOKS;
  private lost = 0;
  private told = false;

  /** Whether it is now known that it doesn't: said once. */
  look(now: Frames): boolean {
    if (this.told) return false;
    const last = this.last;
    const counts = now.going === "runs" || now.going === "stuck";
    this.last = counts ? now : null;
    if (!counts) {
      this.settling = now.going === "off" ? SETTLE_LOOKS : Math.max(this.settling, 1);
      return false;
    }
    if (this.settling > 0 || !last) {
      this.settling--;
      return false;
    }
    this.lost = Math.max(0, this.lost + this.share(now, last) - BEARABLE);
    return (this.told = this.lost >= TOO_MUCH);
  }

  /** How much of the film was lost since the last look. Standing still is a loss only in one that loses
   * frames too: how much is loaded is now and then the browser's guess. */
  private share(now: Frames, last: Frames): number {
    if (now.going === "stuck") return this.lost > 0 ? 1 : 0;
    const total = now.total - last.total;
    return total > 0 ? Math.min(1, Math.max(0, (now.dropped - last.dropped) / total)) : 0;
  }
}
