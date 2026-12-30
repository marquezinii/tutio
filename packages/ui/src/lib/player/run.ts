import type { Watched } from "../types";
import { PlayedTime } from "./played";

// A source that opens and a jump always wait for data, whatever the connection: a wait that begins
// this soon after either is theirs.
const JUMP_MS = 5000;
// A position that moved more than this between two reports jumped: Android's small window and the
// media keys do it without asking the page.
const LEAP = 5;

/**
 * How a source goes on once it plays: how long it was watched and how often the film stopped to
 * wait for data. Automatic mode learns from it which films this network and the source's server
 * keep up with (`tutio_core::sources::SourceCache::ran`). A wait while the film is paused or the device has no
 * network says nothing of them.
 */
export class RunWatch {
  private played = new PlayedTime();
  private waits = 0;
  private waited = 0;
  private showing = false;
  private empty = false;
  private held = new Set<"paused" | "offline">();
  // Since when the film stands still for want of data, and whether this wait was counted already
  // (a pause in the middle of one doesn't make it two).
  private since: number | null = null;
  private counted = false;
  private jumpedAt = -Infinity;
  private pos: number | null = null;
  private speed = 1;
  // It stopped at 2x: the film itself, at its own pace, might not have.
  private rushed = false;

  /** Its picture came. */
  shown(now = performance.now()): void {
    this.showing = true;
    this.jumpedAt = now;
  }

  /** The film is at `pos` seconds; `running`: neither paused nor waiting for data. */
  moved(pos: number, running: boolean, speed = 1, now = performance.now()): void {
    this.speed = speed;
    if (this.pos !== null && Math.abs(pos - this.pos) > LEAP) this.jumped(now);
    this.pos = pos;
    this.played.moved(pos, running, speed, now);
  }

  /** Somebody jumps to another place: what it waits for now is the jump's. */
  jumped(now = performance.now()): void {
    this.jumpedAt = now;
    this.stop(now);
    this.count(now);
  }

  /** The player waits for data, or has it again. */
  buffering(on: boolean, now = performance.now()): void {
    this.empty = on;
    if (!on) this.counted = false;
    this.played.rest();
    this.count(now);
  }

  hold(why: "paused" | "offline", on: boolean, now = performance.now()): void {
    if (on) this.held.add(why);
    else this.held.delete(why);
    if (why === "paused") this.played.rest();
    this.count(now);
  }

  /** The source is over with: how it went, once. Null when it never played, or when it stopped
   * while watched faster than it was made. */
  take(now = performance.now()): Pick<Watched, "secs" | "waits" | "waited"> | null {
    this.stop(now);
    const { waits, waited, rushed } = this;
    const { secs } = this.played;
    this.played.drop();
    this.waits = this.waited = 0;
    this.showing = this.empty = this.counted = this.rushed = false;
    this.jumpedAt = -Infinity;
    this.pos = null;
    return secs > 0 && !rushed ? { secs, waits, waited } : null;
  }

  private count(now = performance.now()): void {
    const waiting = this.showing && this.empty && !this.held.size;
    if (!waiting) return this.stop(now);
    if (this.since !== null || now - this.jumpedAt < JUMP_MS) return;
    this.since = now;
    if (!this.counted) this.waits++;
    this.counted = true;
    if (this.speed > 1) this.rushed = true;
  }

  private stop(now: number): void {
    if (this.since !== null) this.waited += (now - this.since) / 1000;
    this.since = null;
  }
}
