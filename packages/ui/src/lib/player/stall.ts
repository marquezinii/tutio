// A source can show its picture and then stop sending, with the player waiting for data for as
// long as it takes: no error ever comes. After this long with nothing new, the player screen is
// told, as it is when a source never opens.
export const STALL_AFTER_MS = 30_000;

/**
 * Why a wait says nothing about the source: there is no picture yet (another clock runs then), the
 * person paused, or this device has no network. The wait is counted from the start once it's over.
 */
type Hold = "opening" | "paused" | "offline";

export class StallWatch {
  private timer: ReturnType<typeof setTimeout> | undefined;
  private waiting = false;
  private held = new Set<Hold>(["opening"]);

  constructor(private onStall: () => void) {}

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
    if (this.waiting && !this.held.size) this.timer = setTimeout(this.onStall, STALL_AFTER_MS);
  }
}
