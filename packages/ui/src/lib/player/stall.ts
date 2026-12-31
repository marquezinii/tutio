// When the source playing is in trouble, told early enough to do something about it: that is what
// lets another one take over before the picture has stood still for long (failover.ts).

/** The film has stood still for this long: time to look for a source that could take over... */
export const PREPARE_AFTER_MS = 2_500;
/** ...this long: one that is ready takes over... */
export const SWITCH_AFTER_MS = 8_000;
/** ...and this long: the source is over, ready or not. No player ever ends a wait by itself. */
export const STALL_AFTER_MS = 30_000;
/** Between the last two, how often whoever listens is told: another source may be ready only now. */
const TELL_EVERY_MS = 2_000;

const after = (ms: number) =>
  ms < PREPARE_AFTER_MS ? PREPARE_AFTER_MS : ms < SWITCH_AFTER_MS ? SWITCH_AFTER_MS : Math.min(ms + TELL_EVERY_MS, STALL_AFTER_MS);

/**
 * Why a wait says nothing about the source: there is no picture yet (another clock runs then), the
 * person paused, or this device has no network. The wait is counted from the start once it's over.
 */
type Hold = "opening" | "paused" | "offline";

/** Counts how long the film has stood still for want of data, and tells how long that is. */
export class StallWatch {
  private timer: ReturnType<typeof setTimeout> | undefined;
  private waiting = false;
  private held = new Set<Hold>(["opening"]);

  constructor(private onWait: (ms: number) => void) {}

  /** The player waits for data, or has it again. It says so once, not for as long as it lasts. */
  buffering(on: boolean): void {
    if (on === this.waiting) return;
    this.waiting = on;
    this.count();
  }

  hold(why: Hold, on: boolean): void {
    if (on === this.held.has(why)) return;
    if (on) this.held.add(why);
    else this.held.delete(why);
    this.count();
  }

  /** Something came (the position moved), or was asked for (a seek): the wait starts over. */
  moved(): void {
    this.count();
  }

  /** The source is gone: another one opens, or the player is left. */
  reset(): void {
    this.waiting = false;
    this.held.add("opening");
    this.count();
  }

  private count(): void {
    clearTimeout(this.timer);
    if (this.waiting && !this.held.size) this.tellAfter(0);
  }

  private tellAfter(ms: number): void {
    const at = after(ms);
    this.timer = setTimeout(() => {
      // First: whoever is told may end the wait.
      if (at < STALL_AFTER_MS) this.tellAfter(at);
      this.onWait(at);
    }, at - ms);
  }
}

/** Less than this left to play, in seconds, with nothing more coming, and the film is about to stop.
 * Below what any of the players keeps loaded, so one that merely stopped at its own limit isn't. */
const LOW_SECS = 15;
/** For how long nothing may come before that counts. */
const DRY_MS = 5_000;

/** Whether the film is about to stop: what is loaded runs out and nothing comes after it. */
export class Runway {
  private end = -1;
  private since = 0;

  /** The film is at `pos`, loaded up to `loaded`, of `length` (seconds; 0: unknown, or a channel). */
  low(pos: number, loaded: number, length: number, now = performance.now()): boolean {
    if (loaded !== this.end) {
      this.end = loaded;
      this.since = now;
    }
    return length > 0 && loaded < length - 1 && loaded - pos < LOW_SECS && now - this.since >= DRY_MS;
  }

  /** Another source opens. */
  reset(): void {
    this.end = -1;
  }
}
