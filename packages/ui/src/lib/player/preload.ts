// Predictive Preloading: near the end of an episode the next one is made ready, a step at a time, so
// that it starts as soon as it is wanted (docs/predictive-preloading.md). Here is what is done when;
// the backends look for the sources and open them, and routes/player says where the film is.
import type { Candidate } from "../types";

/** The next episode's links are gathered this long before the end (they stay usable ten minutes), or
 * this long before credits that start earlier, over which it is offered. */
const GATHER_SECS = 300;
const GATHER_BEFORE_CREDITS = 60;
/** This close to the credits or the end, a film still loading is no reason to wait for it to be over
 * with: the source is chosen, and opened as soon as the film has all it takes for now. */
const NEAR_SECS = 45;
/** What was chosen holds for as long as what was seen of its file (`HOLDS` in the core's
 * `autopick/looks.rs`). */
const CHOSEN_FOR_MS = 3 * 60_000;
/** What was opened is played for as long as the links it was chosen from: an older one may be dead,
 * with the person looking at it. */
const OPEN_FOR_MS = 10 * 60_000;
/** Nobody had a source: how long until it is worth asking again, and how often. */
const ASK_AGAIN_MS = 30_000;
const ASKS = 3;
/** How many sources are tried ahead: a list of dead ones is no reason to open them all. */
const TRIES = 3;

/** Where the episode playing is, in seconds. */
export interface Playing {
  time: number;
  duration: number;
  /** Where its credits start, when that is known. */
  credits?: number;
  /** It needs the network no more: all that is left of it is here. */
  loaded: boolean;
  /** The player holds all it takes for now, and the connection keeps up with the film. A browser never
   * takes more than some seconds of it (Chromium: ten). */
  full: boolean;
  /** It stopped for data. */
  waiting: boolean;
}

/** What is done for the next episode, each by the backend. */
export interface Steps {
  /** Has every add-on asked for its links; over once all of them answered. */
  gather: () => Promise<unknown>;
  /** The best sources for it, best first, away from the server of the one playing. */
  choose: () => Promise<Candidate[]>;
  /** Opens one behind the film. `beside`: the film still needs its server. False: this one has to
   * wait, for that film to be loaded or for its turn. Fails when it won't play. */
  open: (source: Candidate, beside: boolean) => Promise<boolean>;
  /** Lets go of what was opened, or is being opened. */
  drop: () => Promise<unknown>;
  /** One wouldn't open. Answers whether another may. */
  broke: (source: Candidate, error: unknown) => Promise<boolean>;
}

export class PredictivePreload {
  private gathering: Promise<unknown> | null = null;
  private chosen: { sources: Candidate[]; at: number } | null = null;
  private opened: Candidate | null = null;
  private openedAt = 0;
  private busy = false;
  private over = false;
  /** The best source may only be opened once the film is loaded. */
  private patient = false;
  private restsUntil = 0;
  /** How often nobody had a source. */
  private empty = 0;
  /** Bumped when what was opened is gone: whatever is under way is for nothing. */
  private turn = 0;

  constructor(private readonly steps: Steps) {}

  /** The source opened ahead, or being opened: the next episode plays from it. */
  get source(): Candidate | null {
    return this.stale ? null : this.opened;
  }

  private get stale(): boolean {
    return Date.now() - this.openedAt >= OPEN_FOR_MS;
  }

  /**
   * Told where the episode is as it plays; does what is due. `all`: the next one starts by itself, so
   * it is also chosen and opened. Otherwise only its links are gathered.
   */
  follow({ time, duration, credits = duration, loaded, full, waiting }: Playing, all: boolean): void {
    if (duration <= 0) return;
    // Always past the episode's middle: a short one is all "near the end".
    const due = time / duration >= 0.5 && time >= Math.min(duration - GATHER_SECS, credits - GATHER_BEFORE_CREDITS);
    // The film went back to where there is a lot of it still to come, or has to have the connection
    // for itself again.
    if (this.opened && (!due || (waiting && !loaded) || this.stale)) return this.letGo();
    if (!due) return;
    this.gathering ??= this.steps.gather().catch(() => {});
    if (!all || this.busy || this.over || Date.now() < this.restsUntil) return;
    const near = time >= Math.min(credits, duration) - NEAR_SECS;
    // Never beside a film that is taking all the connection gives: it would be the one to stop.
    if (loaded || (near && full && !waiting && !this.patient)) void this.run(() => this.open(loaded));
    else if (near && !this.choice()) void this.run(() => this.choose());
  }

  /** The player opened something else in the film's place (another source, the same one again): what
   * it had opened ahead went with that. */
  reset(): void {
    this.turn++;
    this.opened = null;
    this.busy = this.over = this.patient = false;
  }

  private letGo(): void {
    this.reset();
    void this.run(() => this.steps.drop().catch(() => {}));
  }

  private async run(step: () => Promise<unknown>): Promise<void> {
    const turn = this.turn;
    this.busy = true;
    try {
      await step();
    } finally {
      if (turn === this.turn) this.busy = false;
    }
  }

  /** What was chosen, while it holds. */
  private choice(): Candidate[] | null {
    return this.chosen && Date.now() - this.chosen.at < CHOSEN_FOR_MS ? this.chosen.sources : null;
  }

  private async choose(): Promise<Candidate[]> {
    const turn = this.turn;
    // There is time to hear every add-on, and the best source may be the slowest one's.
    await this.gathering;
    const sources = await this.steps.choose().catch(() => []);
    if (sources.length) this.chosen = { sources, at: Date.now() };
    else if (++this.empty < ASKS) this.restsUntil = Date.now() + ASK_AGAIN_MS;
    else if (turn === this.turn) this.over = true;
    return sources;
  }

  private async open(loaded: boolean): Promise<void> {
    const turn = this.turn;
    const sources = this.choice() ?? (await this.choose());
    if (!sources.length) return;
    for (const source of sources.slice(0, TRIES)) {
      if (turn !== this.turn) return;
      this.opened = source;
      this.openedAt = Date.now();
      try {
        // One that has to wait is still the best: none is opened in its place.
        if (!(await this.steps.open(source, !loaded)) && turn === this.turn) {
          this.opened = null;
          this.patient = !loaded;
          if (this.patient) return;
        }
        break;
      } catch (e) {
        if (turn !== this.turn) return;
        this.opened = null;
        if (!(await this.steps.broke(source, e).catch(() => false))) break;
      }
    }
    if (turn === this.turn) this.over = true;
  }
}
