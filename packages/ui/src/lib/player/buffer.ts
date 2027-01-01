// Smart Buffer (docs/smart-buffer.md): how much of the film the player keeps loaded follows how steady
// the connection is. One that keeps up costs no more memory than it has to; one that stops, or is
// about to, gets a longer way ahead, and after a stop the film waits for enough not to stop again.
import { STALL_AFTER_MS, SWITCH_AFTER_MS } from "./stall";

/** What a player is asked for (`playerSet("buffer")`); each makes its own numbers of `ahead`. */
export interface BufferAsk {
  /** How far ahead it loads. */
  ahead: "normal" | "more" | "most";
  /** With how many seconds loaded a film that stopped for data goes on. */
  wait: number;
}

/** From a connection that keeps up to one that keeps stopping. */
const LEVELS: readonly BufferAsk[] = [
  { ahead: "normal", wait: 1 },
  { ahead: "more", wait: 4 },
  { ahead: "most", wait: 10 },
];

// Less than this loaded, in seconds, and less than half of what there was: it runs thin, and the film
// may stop. Below what a browser lets it fall to by itself before it loads more (Firefox: 30 s).
const THIN_SECS = 20;
// Nothing can be told from less: a source that just opened, a browser that never loads more.
const ENOUGH_TO_JUDGE = 8;
/** After this long playing without trouble, a step back. */
const CALM_MS = 10 * 60_000;
// After a jump the player takes a moment to say how far it is loaded there.
const JUMP_MS = 5000;
const LEAP = 5;

/** The longest a stop waits for more than the film needs to go on: over before another source would
 * take its place... */
const PATIENCE_MS = SWITCH_AFTER_MS - 2000;
/** ...or, when none is coming, long before the source counts as dead. */
const LONG_PATIENCE_MS = STALL_AFTER_MS / 2;

export class SmartBuffer {
  private level = 0;
  /** For how long it has played without trouble, in ms. */
  private calm = 0;
  /** The most that was loaded ahead since the last trouble or jump, in seconds. */
  private peak = 0;
  /** It ran thin and hasn't filled up again: the same trouble, however far down it goes. */
  private sinking = false;
  private pos = 0;
  private at = 0;
  private jumpedAt = -Infinity;
  private dry = false;
  private patience: ReturnType<typeof setTimeout> | undefined;

  /** `little`: this device has little memory to give. */
  constructor(
    private ask: (ask: BufferAsk) => void,
    private little = false,
  ) {}

  /** A source opened. What was learned stays: it is mostly of the connection. */
  opened(now = performance.now()): void {
    this.left();
    this.jumped(now);
    this.tell();
  }

  /** The source is over with, or the player is left. */
  left(): void {
    clearTimeout(this.patience);
    this.dry = false;
  }

  /** The film is at `pos`, loaded up to `loaded`, of `length` (seconds; 0: unknown, or a channel);
   * `running`: neither paused nor waiting for data; `full`: the player holds all it may. */
  moved(pos: number, loaded: number, length: number, running: boolean, full = false, now = performance.now()): void {
    const passed = now - this.at;
    if (Math.abs(pos - this.pos) > LEAP) this.jumped(now);
    this.pos = pos;
    this.at = now;
    if (!running) return;
    // A pause isn't time that went well.
    if (this.level && (this.calm += Math.min(passed, 1000)) >= CALM_MS) this.to(this.level - 1);
    const ahead = loaded - pos;
    if (length <= 0 || loaded >= length - 1 || ahead < 0 || now - this.jumpedAt < JUMP_MS) return;
    if (this.sinking && ahead > this.peak + 1) this.sinking = false;
    // Full, there is less only because the film takes more there, or because less is asked for now.
    if (full || this.sinking) this.peak = full ? ahead : Math.min(this.peak, ahead);
    else if (this.peak < ENOUGH_TO_JUDGE || ahead >= THIN_SECS || ahead >= this.peak / 2) this.peak = Math.max(this.peak, ahead);
    else {
      this.trouble(ahead);
      this.sinking = true;
    }
  }

  /** Somebody has the film fetched anew: a jump, or another track where it is. Nobody waits longer
   * for that than it takes. */
  jumped(now = performance.now()): void {
    this.jumpedAt = now;
    this.peak = 0;
    this.sinking = false;
    if (this.dry && this.level) this.hurry();
  }

  /** The film stopped for want of data, or goes on. `own`: no jump and no opening, which always wait
   * (`RunWatch.starved`) and go on as soon as they can; `alone`: no other source is coming to take
   * its place. */
  waiting(on: boolean, own: boolean, alone = false): void {
    if (on === this.dry) return;
    this.dry = on;
    clearTimeout(this.patience);
    this.patience = undefined;
    if (!on) return this.level ? this.tell() : undefined;
    if (own) this.trouble(0);
    if (!this.level) return;
    if (own) this.patience = setTimeout(() => this.hurry(), alone ? LONG_PATIENCE_MS : PATIENCE_MS);
    else this.hurry();
  }

  /** This wait is over as soon as the film can go on; the next one is as long as ever. */
  private hurry(): void {
    clearTimeout(this.patience);
    this.ask({ ...this.wants, wait: LEVELS[0].wait });
  }

  private get wants(): BufferAsk {
    const { ahead, wait } = LEVELS[this.level];
    return { ahead: this.little && ahead === "most" ? "more" : ahead, wait };
  }

  private trouble(ahead: number): void {
    this.peak = ahead;
    this.sinking = false;
    this.calm = 0;
    if (this.level < LEVELS.length - 1) this.to(this.level + 1);
  }

  private to(level: number): void {
    this.level = level;
    this.calm = 0;
    this.tell();
  }

  private tell(): void {
    this.ask(this.wants);
  }
}
