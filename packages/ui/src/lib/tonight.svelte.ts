// The Tonight page's state (R-DESC-16): the wish (a length, a mood), the three answers on
// screen and the ones waiting behind them, and what a "not this one" does at once. Which titles
// fit, in what order and why is the core's (`taste/tonight.rs`, `for_you/tonight.rs`).
import { perCache } from "./cache";
import { savedObject } from "./saved";
import { soon } from "./soon";
import type { MetaPreview, Mood, TasteMark, Tonight, TonightPick } from "./types";

/** What was asked for: a length in minutes and a mood, `null` for any. */
export interface Wish {
  minutes: number | null;
  mood: Mood | null;
}

export interface TonightBackend {
  tonight: (minutes: number | null, mood: Mood | null, evening: number, refresh: boolean) => Promise<Tonight>;
  mark: (m: MetaPreview, opinion: TasteMark["opinion"]) => Promise<unknown>;
  unmark: (metaId: string) => Promise<unknown>;
}

/** The lengths to choose from. */
export const TIMES = [45, 90, 120];
/** The answers on screen. */
export const SEATS = 3;
/** How long the page waits for more when it has less than a screenful. */
const FRESH_WAIT_MS = 2500;

/** Until this hour it is still the evening before. */
const DAWN = 5;

/** Which evening it is, as a count of days by the person's own clock. */
export const eveningOf = (now = new Date()) =>
  Math.floor((now.getTime() / 60_000 - now.getTimezoneOffset() - DAWN * 60) / 1440);

const MOODS: Mood[] = ["laugh", "light", "edge", "scared", "moved", "world", "learn"];

/** The wish kept from the last time; a link's `?time=` goes before its length. */
export function readWish(kept: string | null, link?: Pick<URLSearchParams, "get">): Wish {
  let said: Record<string, unknown> = {};
  try {
    said = savedObject(kept);
  } catch {
    // A damaged choice is no choice.
  }
  const time = link?.get("time");
  const asked = time === "any" ? null : TIMES.find((m) => String(m) === time);
  return {
    minutes: asked !== undefined ? asked : (TIMES.find((m) => m === said.minutes) ?? null),
    mood: MOODS.find((m) => m === said.mood) ?? null,
  };
}

/** Who takes the place of a title turned down: the next with the same thing to say for itself,
 * else the first one waiting (the core puts one of each kind before the rest). */
export function nextFor(place: TonightPick["place"], picks: TonightPick[], taken: ReadonlySet<string>): TonightPick | null {
  const left = picks.filter((p) => !taken.has(p.meta.id));
  return (place !== "more" && left.find((p) => p.place === place)) || (left[0] ?? null);
}

/** One at random, the best ones more often; each once before any comes again (`seen`). */
export function drawn(picks: TonightPick[], seen: Set<string>, random = Math.random): TonightPick | null {
  let left = picks.filter((p) => !seen.has(p.meta.id));
  if (!left.length) {
    // Around again: the one on screen now comes last.
    const last = [...seen].pop();
    seen.clear();
    left = picks.length > 1 ? picks.filter((p) => p.meta.id !== last) : picks;
  }
  const weight = (i: number) => 1 / (i + 3);
  let at = random() * left.reduce((sum, _, i) => sum + weight(i), 0);
  const out = left.find((_, i) => (at -= weight(i)) < 0) ?? left.at(-1) ?? null;
  if (out) seen.add(out.meta.id);
  return out;
}

/** One person's evening: kept while the app is open and until the next one, so that coming back
 * from a title finds the page as it was. */
interface Evening {
  day: number;
  /** By wish. */
  shown: Map<string, { answer: Tonight; seats: (TonightPick | null)[] }>;
  /** "Show another": not again tonight. */
  out: Set<string>;
  /** "Not interested": not until it is taken back. Where each was, to go back to. */
  refused: Map<string, { pick: TonightPick; seat: number }>;
  seen: Set<string>;
}
const evenings = perCache(() => new Map<string, Evening>());

/** For tests, and when the add-ons change: nothing remembered is good any more. */
export function forgetTonight() {
  evenings().clear();
}

type View =
  | "looking"
  | "blocked"
  | "cards"
  /** Every title that fits was turned down. */
  | "allOut"
  | "noAddons"
  /** Nobody answered, and nothing was kept. */
  | "unreachable"
  /** Nothing fits the wish. */
  | "nothing";

const keyOf = (w: Wish) => `${w.minutes ?? ""}|${w.mood ?? ""}`;

/** One visit to the page, for the profile that was active when it opened (`close` ends it: an
 * answer that comes later is dropped). */
export class TonightVisit {
  wish = $state.raw<Wish>({ minutes: null, mood: null });
  answer = $state.raw<Tonight | null>(null);
  /** The titles on screen; `null`: a place still being looked for. */
  seats = $state.raw<(TonightPick | null)[]>([]);
  /** The moods this profile can ask for, as the core says. */
  moods = $state.raw<Mood[]>([]);
  /** Nothing to show for this wish yet. */
  #waiting = $state(true);
  /** Titles are being asked for. */
  searching = $state(false);
  failed = $state(false);
  #turn = 0;
  readonly #evening: Evening;

  constructor(
    private backend: TonightBackend,
    profile: number,
    kids: boolean,
    wish: Wish,
    private waitMs = FRESH_WAIT_MS,
  ) {
    const who = `${profile}${kids ? "|kids" : ""}`;
    const all = evenings();
    const day = eveningOf();
    if (all.get(who)?.day !== day) all.set(who, { day, shown: new Map(), out: new Set(), refused: new Map(), seen: new Set() });
    this.#evening = all.get(who)!;
    this.wish = wish;
    this.#recall();
  }

  readonly view = $derived.by((): View => {
    if (this.answer?.blocked) return "blocked";
    if (this.failed) return "unreachable";
    if (this.#waiting || !this.answer) return "looking";
    if (this.seats.some((s) => s)) return "cards";
    if (this.answer.picks.length) return "allOut";
    if (this.searching) return "looking";
    if (this.answer.noCatalogs) return "noAddons";
    return this.answer.offline ? "unreachable" : "nothing";
  });

  /** Asks for another length or mood. */
  ask(wish: Wish): Promise<void> {
    this.wish = wish;
    this.#recall();
    return this.open();
  }

  /** Answers the wish: from this device at once, and from the add-ons what is missing. */
  async open(): Promise<void> {
    const turn = ++this.#turn;
    const late = () => turn !== this.#turn;
    this.failed = false;
    this.searching = false;
    const { minutes, mood } = this.wish;
    const { day } = this.#evening;
    try {
      const kept = await this.backend.tonight(minutes, mood, day, false);
      if (late()) return;
      this.moods = kept.moods;
      // Allowed again since the last visit, on "For you"'s own page.
      if (turn === 1) for (const p of kept.picks) this.#evening.refused.delete(p.meta.id);
      // Not one of this profile's moods (it became a kids one).
      if (mood && !kept.moods.includes(mood)) return await this.ask({ minutes, mood: null });
      // Three titles already begun aren't an answer yet: something new has to be among them.
      const left = kept.picks.filter((p) => !this.#gone(p.meta.id));
      const enough = left.length >= SEATS && kept.picks.some((p) => p.place === "safe");
      if (kept.blocked || !kept.stale || enough) this.#show(kept);
      else if (!this.seats.some((s) => s && kept.picks.some((p) => p.meta.id === s.meta.id))) this.#waiting = true;
      if (kept.blocked || !kept.stale) return;
      this.searching = true;
      // Whoever can't be reached is no error while there is something to show.
      const found = this.backend.tonight(minutes, mood, day, true).catch(() => ({ ...kept, offline: true }));
      if (!enough) {
        const now = await soon(found, this.waitMs);
        if (late()) return;
        this.#show(now ?? kept, !now);
        if (now) return;
      }
      const more = await found;
      if (!late()) this.#show(more);
    } catch {
      if (late()) return;
      if (!this.seats.some((s) => s)) this.failed = true;
      this.#waiting = false;
    } finally {
      if (!late()) this.searching = false;
    }
  }

  close() {
    ++this.#turn;
  }

  /** "Show another": another takes its place, and it isn't back tonight. */
  next(id: string) {
    this.#evening.out.add(id);
    this.#replace(id);
  }

  /** "Not interested", said for good: gone at once, and back if it couldn't be saved. */
  async refuse(id: string): Promise<void> {
    const seat = this.seats.findIndex((s) => s?.meta.id === id);
    const pick = this.seats[seat];
    if (!pick) return;
    this.#evening.refused.set(id, { pick, seat });
    this.#replace(id);
    try {
      await this.backend.mark(pick.meta, "notInterested");
    } catch (e) {
      this.#restore(id);
      throw e;
    }
  }

  async undo(id: string): Promise<void> {
    await this.backend.unmark(id);
    this.#restore(id);
  }

  /** Every title that fits, from the first again (not the ones refused for good). */
  startOver() {
    this.#evening.out.clear();
    if (this.answer) this.#lay(this.answer, []);
  }

  /** One of them at random, not the last one drawn. */
  surprise(): TonightPick | null {
    return drawn(this.left, this.#evening.seen);
  }

  /** The titles that fit and weren't turned down, best first. */
  get left(): TonightPick[] {
    return (this.answer?.picks ?? []).filter((p) => !this.#gone(p.meta.id));
  }

  #gone(id: string): boolean {
    return this.#evening.out.has(id) || this.#evening.refused.has(id);
  }

  /** What this wish had on screen before, if it was asked for already, without what was turned
   * down since under another one. */
  #recall() {
    const before = this.#evening.shown.get(keyOf(this.wish));
    if (!before) return;
    this.moods = before.answer.moods;
    this.#lay(before.answer, before.seats, before.seats.includes(null));
    this.#waiting = false;
  }

  /** An answer to the wish; the titles on screen that are in it stay where they are.
   * `more`: still looking, so only one of each kind, and the other places are kept for what
   * comes. */
  #show(answer: Tonight, more = false) {
    const mine = this.#evening.shown.get(keyOf(this.wish));
    this.#lay(answer, mine?.seats ?? [], more);
    this.#waiting = false;
  }

  #lay(answer: Tonight, before: (TonightPick | null)[], more = false) {
    this.answer = answer;
    const now = new Map(answer.picks.map((p) => [p.meta.id, p]));
    const seats = before.map((s) => (s && !this.#gone(s.meta.id) ? (now.get(s.meta.id) ?? null) : null));
    const taken = new Set(seats.flatMap((s) => (s ? [s.meta.id] : [])));
    const kinds = new Set(seats.map((s) => s?.place));
    const waiting = answer.picks
      .filter((p) => !this.#gone(p.meta.id) && !taken.has(p.meta.id))
      .filter((p) => !more || (!kinds.has(p.place) && kinds.add(p.place)));
    for (let i = 0; i < SEATS; i++) seats[i] ??= waiting.shift() ?? null;
    this.#seat(more ? seats : seats.filter((s) => s));
  }

  #seat(seats: (TonightPick | null)[]) {
    this.seats = seats;
    if (this.answer) this.#evening.shown.set(keyOf(this.wish), { answer: this.answer, seats });
  }

  #replace(id: string) {
    const seat = this.seats.findIndex((s) => s?.meta.id === id);
    const place = this.seats[seat]?.place;
    if (!place) return;
    const taken = new Set(this.seats.flatMap((s) => (s ? [s.meta.id] : [])));
    const next = nextFor(place, this.left, taken);
    const seats = this.seats.with(seat, next);
    this.#seat(next || this.searching ? seats : seats.filter((s) => s));
  }

  #restore(id: string) {
    const was = this.#evening.refused.get(id);
    this.#evening.refused.delete(id);
    if (!was || !this.answer?.picks.some((p) => p.meta.id === id)) return;
    const others = this.seats.filter((s) => s);
    const full = others.length >= SEATS;
    this.#seat(full ? others.with(was.seat, was.pick) : others.toSpliced(was.seat, 0, was.pick));
  }
}
