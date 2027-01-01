// Seamless Failover: when the source playing fails, another one goes on from the same moment of
// the film, by itself and as soon as it can (docs/seamless-failover.md). Here is the line of sources
// and who comes next; stall.ts and run.ts notice the trouble, and routes/player opens the sources.
import { isTorrentStream, streamKey } from "../playback.svelte";
import type { Candidate, Stream, TooHeavy } from "../types";
import { PREPARE_AFTER_MS, STALL_AFTER_MS, SWITCH_AFTER_MS } from "./stall";

/** How many sources automatic mode tries before it says that none works. */
export const MAX_TRIES = 24;
/** How long a new search may take while there still are sources from the last one. */
const REASK_MS = 2_000;
/** A source found ahead is ready for this long: what was seen of its file holds no longer
 * (`HOLDS` in the core's `autopick/looks.rs`). */
export const READY_FOR_MS = 3 * 60_000;
/** Nobody was found: how long until it is worth asking again. */
const ASK_AGAIN_MS = 30_000;
/** A source that played this long works: what ends it is more likely the connection. */
const PROVEN_MS = 2 * 60_000;
/** How often a film may change sources only because they are slow: a network that keeps up with
 * none of them is no source's fault. */
const SLOW_CHANGES = 2;

/** What to do about a film that waits for data. */
type Remedy = "wait" | "prepare" | "switch" | "fail";

/**
 * What a wait of `ms` asks for. `ready`: another source can take over. `jump`: somebody jumped to
 * another place, which every source would have to fetch first. `slow`: it stopped often lately.
 */
export function onWait(ms: number, { ready, jump, slow }: { ready: boolean; jump: boolean; slow: boolean }): Remedy {
  if (ms >= STALL_AFTER_MS) return "fail";
  if (jump) return ms >= SWITCH_AFTER_MS ? "prepare" : "wait";
  if (ready && ms >= (slow ? PREPARE_AFTER_MS : SWITCH_AFTER_MS)) return "switch";
  return ms >= PREPARE_AFTER_MS ? "prepare" : "wait";
}

/** The best sources but those in `left` (by `streamKey`). `beside`: the one the player still has
 * open meanwhile. `ahead`: chosen for later, nothing opens yet. `tooHeavy`: only lighter ones than this. */
type Ask = (left: string[], beside: Stream | null, ahead: boolean, tooHeavy: TooHeavy | null) => Promise<Candidate[]>;

/** The source to open now. `back`: it played well before, and none of the others did. */
export interface Step {
  source: Candidate;
  back: boolean;
}

export class SeamlessFailover {
  /** The sources opened so far, by `streamKey`. */
  readonly tried: string[] = [];
  /** The torrent engine couldn't start: torrents are passed over, web sources still tried. */
  engineDown = false;
  /** Why the last search failed; null when it went well. */
  searchError: unknown = null;
  /** Counts the searches: whoever waits for something knows by it that another one began. */
  searches = 0;
  /** Torrents passed over for want of their engine: not tried, and not offered again. */
  private readonly passed: string[] = [];
  private queue: Candidate[] = [];
  /** Until when nobody else is looked for to take over from the source playing, and when somebody
   * was found. */
  private restsUntil = 0;
  private foundAt: number | null = null;
  /** The source opened again after a drop, or gone back to: not again right after. */
  private reopened = "";
  private best: { source: Candidate; ms: number } | null = null;
  private wentBack = "";
  /** The first that only plays from its start, and whether nothing better is left. */
  private fromStart: Candidate | null = null;
  private anyPlace = false;
  /** What this device didn't keep up with of this title: lighter ones come first from then on. */
  private tooHeavy: TooHeavy | null = null;
  /** How often the film left a source only for being slow. */
  slowChanges = 0;

  constructor(private readonly ask: Ask) {}

  /** The title from the beginning, nothing tried: `first` before any other. */
  restart(first: Candidate[]): void {
    this.tried.length = this.passed.length = 0;
    this.queue = [...first];
    this.engineDown = this.anyPlace = false;
    this.searchError = this.foundAt = this.best = this.fromStart = this.tooHeavy = null;
    this.reopened = this.wentBack = "";
    this.slowChanges = this.restsUntil = 0;
  }

  /** What was found is worth nothing now (no internet, no player). */
  forget(): void {
    this.queue = [];
    this.foundAt = null;
  }

  /** Whether there is a source to try without asking anybody. */
  get lined(): boolean {
    return this.queue.length > 0;
  }

  /** Whether another source was found to take over, lately enough to count on. */
  get ready(): boolean {
    return this.lined && this.tried.length < MAX_TRIES && this.foundAt !== null && Date.now() - this.foundAt < READY_FOR_MS;
  }

  /**
   * The next source to open; null when none is left, undefined when another search overtook this one.
   * Automatic mode asks for the best ones left after every failure, instead of going down the first
   * list: what failed (its add-on, its server) changes the order, and more add-ons have answered by
   * then. The backend keeps what was gathered. `held`: the source the player still has open, for its
   * last picture.
   */
  async next(automatic: boolean, held: Stream | null = null): Promise<Step | null | undefined> {
    const search = ++this.searches;
    for (;;) {
      if (automatic) await this.refill(search, held);
      if (search !== this.searches) return undefined;
      this.restsUntil = 0;
      this.foundAt = null;
      const passed = this.passTorrents();
      const source = this.queue.shift();
      if (source) {
        this.tried.push(streamKey(source.stream));
        return { source, back: false };
      }
      // Only torrents in this answer: the web sources may come after them.
      if (!passed || !automatic || this.searchError !== null) return automatic ? this.lastResort() : null;
    }
  }

  private async refill(search: number, held: Stream | null): Promise<void> {
    if (this.tried.length >= MAX_TRIES) this.queue = [];
    // The source the title was opened with goes first.
    if (this.tried.length >= MAX_TRIES || (this.queue.length && !this.tried.length)) return;
    this.searchError = null;
    const asked = this.find(held, false).catch((e) => {
      if (search === this.searches) this.searchError = e;
      return [];
    });
    const found = await (this.queue.length ? Promise.race([asked, new Promise<Candidate[]>((r) => setTimeout(() => r([]), REASK_MS))]) : asked);
    // No answer, or none in time (long into a film the add-ons are asked anew, and may be down by
    // then): what was left of the last one is still worth trying.
    if (search === this.searches && found.length) this.queue = found;
  }

  private known(): string[] {
    return [...this.tried, ...this.passed];
  }

  /** Any other will do where no lighter one is left: a film that loses frames is better than none. */
  private async find(beside: Stream | null, ahead: boolean): Promise<Candidate[]> {
    const found = await this.ask(this.known(), beside, ahead, this.tooHeavy);
    return found.length || !this.tooHeavy ? found : this.ask(this.known(), beside, ahead, null);
  }

  /** Without their engine, torrents leave the front of the line. Answers whether any did. */
  private passTorrents(): boolean {
    const web = this.engineDown ? this.queue.findIndex((c) => !isTorrentStream(c.stream)) : 0;
    const out = this.queue.splice(0, web < 0 ? this.queue.length : web);
    this.passed.push(...out.map((c) => streamKey(c.stream)));
    return out.length > 0;
  }

  /** Nobody is left: the source that played the longest, once more, or else one that only plays from
   * its start. Better than an error in the middle of a film. */
  private lastResort(): Step | null {
    const key = this.best && streamKey(this.best.source.stream);
    if (this.best && key && key !== this.wentBack) {
      this.wentBack = this.reopened = key;
      return { source: this.best.source, back: true };
    }
    if (!this.fromStart || this.anyPlace) return null;
    this.anyPlace = true;
    return { source: this.fromStart, back: false };
  }

  /**
   * Finds who would take over from `playing`, which is in trouble but not over: chosen now, and its
   * file looked at, the change takes a moment instead of a search. Asked at every sign of trouble,
   * it asks the add-ons once, or a little later again when nobody came. `tooHeavy`: this device doesn't
   * keep up with its picture, so only a lighter one is worth the change.
   */
  async prepare(playing: Candidate, tooHeavy: TooHeavy | null = null): Promise<void> {
    if (this.tried.length >= MAX_TRIES || (!tooHeavy && Date.now() < this.restsUntil)) return;
    this.restsUntil = Date.now() + READY_FOR_MS;
    const search = this.searches;
    if (tooHeavy) {
      this.tooHeavy = tooHeavy;
      // Who was ready for another trouble may be as heavy.
      this.foundAt = null;
    }
    const asked = tooHeavy ? this.ask(this.known(), playing.stream, true, tooHeavy) : this.find(playing.stream, true);
    const found = await asked.catch(() => []);
    const plays = this.engineDown ? found.filter((c) => !isTorrentStream(c.stream)) : found;
    if (search !== this.searches) return;
    if (!plays.length) {
      this.restsUntil = Date.now() + ASK_AGAIN_MS;
      return;
    }
    this.queue = plays;
    this.foundAt = Date.now();
  }

  /** `source` is over with, `shownMs` after its picture came (null: it never did). */
  left(source: Candidate, shownMs: number | null): void {
    if (shownMs === null || shownMs < PROVEN_MS) return;
    if (!this.best || shownMs >= this.best.ms) this.best = { source, ms: shownMs };
    // It holds: should it fail again, it may be gone back to again.
    if (this.wentBack === streamKey(source.stream)) this.wentBack = "";
  }

  /** Whether a source that ended early or broke is opened again, once, before another takes its
   * place: it played well for a while, so the connection dropped, not the source. */
  reopens(source: Candidate, shownMs: number | null): boolean {
    const key = streamKey(source.stream);
    if (shownMs === null || shownMs < PROVEN_MS || this.reopened === key) return false;
    this.reopened = key;
    return true;
  }

  /** `source` started over instead of at the place asked for. Whether to look for another one: not
   * once every other was tried. */
  losesPlace(source: Candidate): boolean {
    this.fromStart ??= source;
    return !this.anyPlace;
  }

  /** Whether the film may leave another source only for being slow. */
  get leavesSlow(): boolean {
    return this.slowChanges < SLOW_CHANGES;
  }
}
