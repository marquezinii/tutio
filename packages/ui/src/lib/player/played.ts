import type { Played } from "../commands.ts";

// A position that moved this little is the film playing; more is a jump, or a page the browser
// let sleep.
const STEP = 3;
// What a position that went back a little may count, when it is a live channel's window moving on
// under the picture (Android).
const SLIP = 1.5;

/**
 * How long the person has really been watching: the clock's time while the picture moves, without
 * pauses, stalls or what a jump skipped, and at 2x half of what the film did (R-LIB-11). It is
 * told every position the player reports, so it needs no timer of its own.
 */
export class PlayedTime {
  /** Watched and not taken yet, in seconds. */
  secs = 0;
  private last: { pos: number; at: number } | null = null;
  // Time that went by without the position saying so yet: a busy page hears several at once.
  private spare = 0;

  /** The film is at `pos` seconds; `running`: neither paused nor waiting for data. */
  moved(pos: number, running: boolean, speed = 1, now = performance.now()): void {
    const last = this.last;
    this.last = { pos, at: now };
    if (!running || !last) {
      this.spare = 0;
      return;
    }
    const went = Math.max(0, (now - last.at) / 1000);
    const step = (pos - last.pos) / speed;
    let watched: number;
    if (step < 0) watched = Math.min(went, SLIP);
    else if (step <= STEP) watched = Math.min(went + this.spare, step);
    else watched = Math.min(went, step);
    this.secs += watched;
    this.spare = Math.min(STEP, Math.max(0, this.spare + went - watched));
  }

  /** It paused, waits for data, or another source opens: nothing counts until it moves again. */
  rest(): void {
    this.last = null;
    this.spare = 0;
  }

  /** The whole seconds watched since the last time, as the backend takes them. */
  take(): Played {
    const secs = Math.floor(this.secs);
    this.secs -= secs;
    return { secs, utcOffset: -new Date().getTimezoneOffset() };
  }

  /** They couldn't be saved: they go with the next ones. */
  giveBack({ secs }: Played): void {
    this.secs += secs;
  }

  /** What played wasn't the title (a "downloading…" clip). */
  drop(): void {
    this.secs = 0;
    this.rest();
  }
}
