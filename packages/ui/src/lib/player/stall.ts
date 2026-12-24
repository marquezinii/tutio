// A source that showed its picture but then waits for data forever needs the same fallback as
// one that never opened. Only the player's own buffering reports count: a pause, a hidden page
// or an old attempt never turns into a failure. One timer per uninterrupted buffering period;
// a recovery and a later stall is a new period, not a loop within one period.
export const STALL_AFTER_MS = 30_000;

export class StallWatch {
  private timer: ReturnType<typeof setTimeout> | undefined;
  private waiting = false;
  private disposed = false;

  constructor(private onStall: (attempt: number) => void) {}

  buffering(attempt: number): void {
    if (this.disposed || this.waiting) return;
    this.waiting = true;
    this.timer = setTimeout(() => {
      this.timer = undefined;
      if (!this.disposed && this.waiting) this.onStall(attempt);
    }, STALL_AFTER_MS);
  }

  recovered(): void {
    this.waiting = false;
    clearTimeout(this.timer);
    this.timer = undefined;
  }

  pause(): void {
    this.recovered();
  }

  visible(on: boolean): void {
    if (!on) this.recovered();
  }

  dispose(): void {
    this.disposed = true;
    this.recovered();
  }
}
