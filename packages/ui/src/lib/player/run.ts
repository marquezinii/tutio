import type { Watched } from "../types";
import { PlayedTime } from "./played";

// A source that opens and a jump always wait for data, whatever the connection: a wait that begins
// this soon after either is theirs.
const JUMP_MS = 5000;
// A position that moved more than this between two reports jumped: Android's small window and the
// media keys do it without asking the page.
const LEAP = 5;
// A source that stops this many times within this long doesn't keep up with the film.
const STRUGGLES = 3;
const LATELY_MS = 5 * 60_000;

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
  private held = new Set<"paused" | "offline" | "filling">();
  // Since when the film stands still for want of data.
  private since: number | null = null;
  // Whose the wait is, until the film moves on: counted already (a pause in the middle of one
  // doesn't make it two), or a jump's or the opening's, however long it takes.
  private wait: "counted" | "jump" | "opening" | null = null;
  private jumpedAt = -Infinity;
  // Which of the two that was.
  private settling: "jump" | "opening" = "opening";
  private pos: number | null = null;
  private speed = 1;
  // It stopped at 2x: the film itself, at its own pace, might not have.
  private rushed = false;
  // When the last few waits of its own began.
  private stops: number[] = [];

  /** Its picture came. */
  shown(now = performance.now()): void {
    this.showing = true;
    this.jumpedAt = now;
    this.wait = this.settling = "opening";
  }

  /** The film is at `pos` seconds; `running`: neither paused nor waiting for data. */
  moved(pos: number, running: boolean, speed = 1, now = performance.now()): void {
    this.speed = speed;
    const step = this.pos === null ? 0 : pos - this.pos;
    if (Math.abs(step) > LEAP) this.jumped(now);
    else if (running && !this.empty && step > 0) this.wait = null;
    this.pos = pos;
    this.played.moved(pos, running, speed, now);
  }

  /** Somebody jumps to another place: what it waits for now is the jump's. */
  jumped(now = performance.now()): void {
    this.jumpedAt = now;
    this.stop(now);
    this.wait = this.settling = "jump";
  }

  /** The player waits for data, or has it again. */
  buffering(on: boolean, now = performance.now()): void {
    this.empty = on;
    // Android says so as well when somebody pauses in the middle of a wait.
    if (!on && !this.held.has("paused")) this.wait = null;
    this.played.rest();
    this.count(now);
  }

  /** `filling`: there is enough to go on, and the film waits for more by Smart Buffer's choice. */
  hold(why: "paused" | "offline" | "filling", on: boolean, now = performance.now()): void {
    if (on) this.held.add(why);
    else this.held.delete(why);
    if (why === "paused") this.played.rest();
    this.count(now);
  }

  /** Whether what the film waits for now is a jump's: any source would have to fetch it. */
  get jumping(): boolean {
    return this.wait === "jump";
  }

  /** Whether what the film waits for now is the source's own doing: no jump, nor the opening. */
  get starved(): boolean {
    return this.empty && this.wait === "counted";
  }

  /** Whether it keeps stopping for data: it, or this network, can't keep up with the film. */
  struggling(now = performance.now()): boolean {
    return this.stops.length >= STRUGGLES && now - this.stops[0] < LATELY_MS;
  }

  /** The source is over with: how it went, once. Null when it never played, or when it stopped
   * while watched faster than it was made. */
  take(now = performance.now()): Pick<Watched, "secs" | "waits" | "waited"> | null {
    this.stop(now);
    const { waits, waited, rushed } = this;
    const { secs } = this.played;
    this.played.drop();
    this.waits = this.waited = 0;
    this.stops = [];
    this.showing = this.empty = this.rushed = false;
    this.held.delete("filling");
    this.wait = null;
    this.jumpedAt = -Infinity;
    this.pos = null;
    return secs > 0 && !rushed ? { secs, waits, waited } : null;
  }

  private count(now = performance.now()): void {
    const waiting = this.showing && this.empty && !this.held.size;
    if (!waiting) return this.stop(now);
    if (this.wait === null) {
      this.wait = now - this.jumpedAt < JUMP_MS ? this.settling : "counted";
      if (this.wait === "counted") {
        this.waits++;
        this.stops = [...this.stops, now].slice(-STRUGGLES);
      }
    }
    if (this.since !== null || this.wait !== "counted") return;
    this.since = now;
    if (this.speed > 1) this.rushed = true;
  }

  private stop(now: number): void {
    if (this.since !== null) this.waited += (now - this.since) / 1000;
    this.since = null;
  }
}
