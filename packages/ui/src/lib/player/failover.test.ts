import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { streamKey } from "../playback.svelte";
import type { Candidate, Stream, TooHeavy } from "../types";
import { MAX_TRIES, READY_FOR_MS, SeamlessFailover, onWait } from "./failover";
import { PREPARE_AFTER_MS, STALL_AFTER_MS, SWITCH_AFTER_MS } from "./stall";

const PROVEN = 3 * 60_000;
const source = (name: string, over: Partial<Stream> = {}): Candidate => ({
  stream: { url: `https://x/${name}`, sources: [], subtitles: [], behaviorHints: { notWebReady: false }, ...over },
  addonUrl: "https://a/manifest.json",
  addonName: "Add-on",
  score: 0,
  resolution: 0,
  servers: [],
});
const torrent = (hash: string) => source(hash, { url: undefined, infoHash: hash });
const key = (name: string) => `https://x/${name}`;
const [a, b, c] = ["a", "b", "c"].map((n) => source(n));

/** What the add-ons have, best first; `ask` leaves out what it is told to, as the core does. */
let have: Candidate[];
let asked: { left: string[]; beside: Stream | null; ahead: boolean; tooHeavy?: TooHeavy }[];
let answers: () => Promise<unknown>;
let failover: SeamlessFailover;
const next = async () => (await failover.next(true))?.source;

beforeEach(() => {
  vi.useFakeTimers();
  have = [a, b, c];
  asked = [];
  answers = () => Promise.resolve();
  failover = new SeamlessFailover(async (left, beside, ahead, tooHeavy) => {
    asked.push({ left, beside, ahead, ...(tooHeavy && { tooHeavy }) });
    await answers();
    return have.filter((s) => !left.includes(streamKey(s.stream)) && (!tooHeavy || s.resolution < tooHeavy.lines));
  });
});
afterEach(() => vi.useRealTimers());

describe("what a wait for data asks for", () => {
  const usual = { ready: true, jump: false, slow: false };

  it("nothing at first, then somebody to take over, then the change", () => {
    expect(onWait(PREPARE_AFTER_MS - 1, usual)).toBe("wait");
    expect(onWait(PREPARE_AFTER_MS, usual)).toBe("prepare");
    expect(onWait(SWITCH_AFTER_MS, usual)).toBe("switch");
    expect(onWait(STALL_AFTER_MS, usual)).toBe("fail");
  });

  it("no change for nobody: without another source ready the film gets its half minute", () => {
    const alone = { ...usual, ready: false };
    expect(onWait(SWITCH_AFTER_MS, alone)).toBe("prepare");
    expect(onWait(STALL_AFTER_MS - 1, alone)).toBe("prepare");
    expect(onWait(STALL_AFTER_MS, alone)).toBe("fail");
  });

  it("a source that keeps stopping goes as soon as another is ready", () => {
    expect(onWait(PREPARE_AFTER_MS, { ...usual, slow: true })).toBe("switch");
    expect(onWait(PREPARE_AFTER_MS, { ...usual, slow: true, ready: false })).toBe("prepare");
  });

  // Every source has to fetch the place somebody jumped to; a torrent may take a while.
  it("the wait after a jump is no reason to change", () => {
    const jump = { ...usual, jump: true, slow: true };
    expect(onWait(PREPARE_AFTER_MS, jump)).toBe("wait");
    expect(onWait(STALL_AFTER_MS - 1, jump)).toBe("prepare");
    expect(onWait(STALL_AFTER_MS, jump)).toBe("fail");
  });
});

describe("the line of sources", () => {
  it("each failure asks again for the best ones left", async () => {
    expect(await next()).toBe(a);
    // What failed changed the order.
    have = [a, c, b];
    expect(await next()).toBe(c);
    expect(await next()).toBe(b);
    expect(await next()).toBeUndefined();
    expect(asked.map((q) => q.left.length)).toEqual([0, 1, 2, 3]);
  });

  it("the source picked by hand opens first, and nobody is asked", async () => {
    failover.restart([b]);
    expect(await next()).toBe(b);
    expect(asked).toEqual([]);
    expect(await next()).toBe(a);
  });

  it("in manual mode only what was picked is tried", async () => {
    failover.restart([b]);
    expect((await failover.next(false))?.source).toBe(b);
    expect(await failover.next(false)).toBeNull();
    expect(asked).toEqual([]);
  });

  it("add-ons that don't answer in time leave what they said before", async () => {
    await next();
    await failover.prepare(a);
    answers = () => new Promise(() => {});
    const going = next();
    await vi.advanceTimersByTimeAsync(2000);
    expect(await going).toBe(b);
  });

  it("a search that failed says why, and the last list goes on", async () => {
    answers = () => Promise.reject("sources_unanswered");
    expect(await next()).toBeUndefined();
    expect(failover.searchError).toBe("sources_unanswered");
    answers = () => Promise.resolve();
    expect(await next()).toBe(a);
    expect(failover.searchError).toBeNull();
  });

  it("a search overtaken by another one opens nothing", async () => {
    let answer = () => {};
    answers = () => new Promise<void>((r) => (answer = r));
    const first = failover.next(true);
    const release = answer;
    answers = () => Promise.resolve();
    expect(await next()).toBe(a);
    release();
    expect(await first).toBeUndefined();
    expect(failover.tried).toEqual([key("a")]);
  });

  it("stops after so many", async () => {
    have = Array.from({ length: MAX_TRIES + 5 }, (_, i) => source(`s${i}`));
    for (let i = 0; i < MAX_TRIES; i++) expect(await next()).toBeDefined();
    expect(await next()).toBeUndefined();
  });

  it("without the torrent engine the torrents are passed over, not tried", async () => {
    have = [torrent("t1"), torrent("t2"), a];
    failover.engineDown = true;
    expect(await next()).toBe(a);
    expect(failover.tried).toEqual([key("a")]);
    have = [torrent("t1"), torrent("t2")];
    expect(await next()).toBeUndefined();
  });

  it("starts over as if nothing had been tried", async () => {
    failover.engineDown = true;
    await next();
    failover.restart([]);
    expect(failover.engineDown).toBe(false);
    expect(await next()).toBe(a);
  });
});

describe("another source at the ready", () => {
  beforeEach(async () => {
    await next();
    asked = [];
  });

  it("is chosen while the film plays, away from the server it plays from", async () => {
    expect(failover.ready).toBe(false);
    await failover.prepare(a);
    expect(asked).toEqual([{ left: [key("a")], beside: a.stream, ahead: true }]);
    expect(failover.ready).toBe(true);
    expect(failover.tried).toEqual([key("a")]);
  });

  it("is asked for once, not at every sign of trouble", async () => {
    await Promise.all([failover.prepare(a), failover.prepare(a)]);
    await failover.prepare(a);
    expect(asked).toHaveLength(1);
    // What was seen of it holds no longer than that.
    await vi.advanceTimersByTimeAsync(READY_FOR_MS);
    expect(failover.ready).toBe(false);
    await failover.prepare(a);
    expect(asked).toHaveLength(2);
    expect(failover.ready).toBe(true);
  });

  it("the player still has the last source open as it changes: its server is told of", async () => {
    await failover.next(true, a.stream);
    await failover.next(true);
    expect(asked.map(({ beside, ahead }) => ({ beside, ahead }))).toEqual([
      { beside: a.stream, ahead: false },
      { beside: null, ahead: false },
    ]);
  });

  it("is looked for again a little later when nobody came", async () => {
    answers = () => Promise.reject("request_failed");
    await failover.prepare(a);
    await vi.advanceTimersByTimeAsync(10_000);
    await failover.prepare(a);
    expect(asked).toHaveLength(1);
    await vi.advanceTimersByTimeAsync(20_000);
    answers = () => Promise.resolve();
    await failover.prepare(a);
    expect(failover.ready).toBe(true);
  });

  it("nothing found, or no answer, is nobody at the ready", async () => {
    have = [a];
    await failover.prepare(a);
    expect(failover.ready).toBe(false);
    failover.restart([]);
    await next();
    answers = () => Promise.reject("request_failed");
    await failover.prepare(a);
    expect(failover.ready).toBe(false);
  });

  it("the source that took over gets one of its own", async () => {
    await failover.prepare(a);
    expect(await next()).toBe(b);
    expect(failover.ready).toBe(false);
    await failover.prepare(b);
    expect(failover.ready).toBe(true);
    expect(await next()).toBe(c);
  });

  it("an answer that comes after the change says nothing of the new source", async () => {
    let answer = () => {};
    answers = () => new Promise<void>((r) => (answer = r));
    const preparing = failover.prepare(a);
    const release = answer;
    answers = () => Promise.resolve();
    expect(await next()).toBe(b);
    release();
    await preparing;
    expect(failover.ready).toBe(false);
  });

  describe("for a picture this device doesn't keep up with", () => {
    const of = (name: string, resolution: number) => ({ ...source(name), resolution });
    const [uhd, hd] = [of("uhd", 2160), of("hd", 1080)];
    const tooHeavy = { lines: 2160, codec: "hevc", stream: a.stream };

    it("is a lighter one, however far down the list, and still is when the change comes", async () => {
      have = [a, uhd, hd];
      await failover.prepare(a);
      await failover.prepare(a, tooHeavy);
      expect(failover.ready).toBe(true);
      expect(await next()).toBe(hd);
      expect(asked.map((q) => q.tooHeavy)).toEqual([undefined, tooHeavy, tooHeavy]);
    });

    it("is nobody where none is lighter, not even who was ready for another trouble", async () => {
      have = [a, uhd];
      await failover.prepare(a);
      expect(failover.ready).toBe(true);
      await failover.prepare(a, tooHeavy);
      expect(failover.ready).toBe(false);
      // Should the source fail after that, one as heavy is better than none.
      expect(await next()).toBe(uhd);
    });

    it("is forgotten with the title", async () => {
      await failover.prepare(a, tooHeavy);
      failover.restart([]);
      have = [uhd];
      expect(await next()).toBe(uhd);
      expect(asked.at(-1)).not.toHaveProperty("tooHeavy");
    });
  });

  it("torrents are nobody when their engine is down", async () => {
    failover.engineDown = true;
    have = [torrent("t1")];
    await failover.prepare(a);
    expect(failover.ready).toBe(false);
  });
});

describe("a source that played", () => {
  it("is opened again once when it drops, if it had played well", () => {
    expect(failover.reopens(a, 20_000)).toBe(false);
    expect(failover.reopens(a, null)).toBe(false);
    expect(failover.reopens(a, PROVEN)).toBe(true);
    expect(failover.reopens(a, PROVEN)).toBe(false);
    expect(failover.reopens(b, PROVEN)).toBe(true);
  });

  it("is gone back to when none of the others works", async () => {
    await next();
    failover.left(a, PROVEN);
    await next();
    failover.left(b, 5000);
    await next();
    failover.left(c, null);
    expect(await failover.next(true)).toEqual({ source: a, back: true });
    // Dropping again it isn't opened a third time in a row: there is nothing left.
    failover.left(a, 5000);
    expect(failover.reopens(a, PROVEN)).toBe(false);
    expect(await failover.next(true)).toBeNull();
  });

  it("holding again, it may be gone back to again", async () => {
    have = [a];
    await next();
    for (let i = 0; i < 3; i++) {
      failover.left(a, PROVEN);
      expect(await failover.next(true)).toEqual({ source: a, back: true });
    }
  });

  it("the one that played the longest is the one", async () => {
    await next();
    failover.left(a, PROVEN);
    await next();
    failover.left(b, PROVEN * 4);
    await next();
    failover.left(c, PROVEN * 2);
    expect(await next()).toBe(b);
  });

  it("in manual mode the person decides", async () => {
    failover.restart([a]);
    await failover.next(false);
    failover.left(a, PROVEN);
    expect(await failover.next(false)).toBeNull();
  });
});

describe("a source that only plays from the start", () => {
  it("gives way to one that takes the place, and is what is left when none does", async () => {
    await next();
    expect(failover.losesPlace(a)).toBe(true);
    expect(await next()).toBe(b);
    expect(failover.losesPlace(b)).toBe(true);
    await next();
    expect(await failover.next(true)).toEqual({ source: a, back: false });
    // Now it plays, from wherever it starts.
    expect(failover.losesPlace(a)).toBe(false);
    expect(await failover.next(true)).toBeNull();
  });

  it("comes after the one that played well tonight", async () => {
    await next();
    failover.left(a, PROVEN);
    await next();
    failover.losesPlace(b);
    await next();
    expect(await next()).toBe(a);
    expect(await next()).toBe(b);
  });
});

it("a network that keeps up with nothing isn't a reason to change for ever", () => {
  for (const may of [true, true, false]) {
    expect(failover.leavesSlow).toBe(may);
    failover.slowChanges++;
  }
  failover.restart([]);
  expect(failover.leavesSlow).toBe(true);
});
