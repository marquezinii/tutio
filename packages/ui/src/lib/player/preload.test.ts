import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Candidate } from "../types";
import { type Playing, PredictivePreload } from "./preload";

const source = (name: string): Candidate => ({
  stream: { url: `https://x/${name}`, sources: [], subtitles: [], behaviorHints: { notWebReady: false } },
  addonUrl: "https://a/manifest.json",
  addonName: "Add-on",
  score: 0,
  resolution: 0,
  servers: [],
});
const [a, b, c, d] = ["a", "b", "c", "d"].map(source);

/** What was done, in order. */
let did: string[];
let have: Candidate[];
let opens: (s: Candidate) => Promise<boolean>;
let another: boolean;
let gathered: () => Promise<unknown>;
let preload: PredictivePreload;

const MIN = 60;
/** A 45-minute episode, this many seconds before its end. */
const left = (secs: number, over: Partial<Playing> = {}): Playing => ({ time: 45 * MIN - secs, duration: 45 * MIN, loaded: true, full: false, ...over });
const settle = () => vi.advanceTimersByTimeAsync(0);
const follow = async (film: Playing, all = true) => {
  preload.follow(film, all);
  await settle();
};
const name = (s: Candidate | null) => s?.stream.url?.slice(-1) ?? null;

beforeEach(() => {
  vi.useFakeTimers();
  did = [];
  have = [a, b, c, d];
  opens = async () => true;
  another = true;
  gathered = async () => {};
  preload = new PredictivePreload({
    gather: () => (did.push("gather"), gathered()),
    choose: async () => (did.push("choose"), have),
    open: (s) => (did.push(`open ${name(s)}`), opens(s)),
    broke: async (s) => (did.push(`broke ${name(s)}`), another),
  });
});
afterEach(() => vi.useRealTimers());

describe("when", () => {
  it("nothing until five minutes before the end, then everything once", async () => {
    await follow(left(5 * MIN + 1));
    expect(did).toEqual([]);
    for (const secs of [300, 299, 200, 10]) await follow(left(secs));
    expect(did).toEqual(["gather", "choose", "open a"]);
    expect(name(preload.source)).toBe("a");
  });

  it("before credits longer than that, which offer it as they start", async () => {
    const credits = 35 * MIN;
    await follow({ time: credits - 61, duration: 45 * MIN, credits, loaded: true, full: false });
    expect(did).toEqual([]);
    await follow({ time: credits - 60, duration: 45 * MIN, credits, loaded: true, full: false });
    expect(did).toContain("open a");
  });

  it("past the middle of a short episode, and never of one whose length nobody knows", async () => {
    await follow({ time: 100, duration: 240, loaded: true, full: true });
    await follow({ time: 100, duration: 0, loaded: true, full: true });
    expect(did).toEqual([]);
    await follow({ time: 120, duration: 240, loaded: true, full: false });
    expect(did).toContain("open a");
  });

  it("nothing is opened beside an episode still loading; near the credits it is chosen", async () => {
    await follow(left(200, { loaded: false }));
    expect(did).toEqual(["gather"]);
    await follow(left(45, { loaded: false }));
    await follow(left(44, { loaded: false }));
    expect(did).toEqual(["gather", "choose"]);
    expect(preload.source).toBeNull();
    await follow(left(20));
    expect(did).toEqual(["gather", "choose", "open a"]);
  });

  it("beside one that never loads to its end, near the credits and with the connection to spare", async () => {
    const browser = { loaded: false, full: true };
    await follow(left(46, browser));
    expect(did).toEqual(["gather"]);
    await follow(left(45, { loaded: false }));
    expect(did).toEqual(["gather", "choose"]);
    await follow(left(44, browser));
    expect(did).toEqual(["gather", "choose", "open a"]);
  });

  it("only its links where it doesn't start by itself", async () => {
    await follow(left(200), false);
    await follow(left(10), false);
    expect(did).toEqual(["gather"]);
  });

  it("every add-on is heard before the choice", async () => {
    let answer = () => {};
    gathered = () => new Promise<void>((r) => (answer = r));
    await follow(left(200));
    await follow(left(199));
    expect(did).toEqual(["gather"]);
    answer();
    await settle();
    expect(did).toEqual(["gather", "choose", "open a"]);
  });
});

describe("what", () => {
  it("a choice older than what was seen of its file is made again", async () => {
    await follow(left(45, { loaded: false }));
    vi.advanceTimersByTime(3 * MIN * 1000);
    await follow(left(20));
    expect(did).toEqual(["gather", "choose", "choose", "open a"]);
  });

  it("one that won't open gives way to the next, three in all", async () => {
    opens = () => Promise.reject(new Error("no_peers"));
    await follow(left(200));
    await follow(left(100));
    expect(did).toEqual(["gather", "choose", "open a", "broke a", "open b", "broke b", "open c", "broke c"]);
    expect(preload.source).toBeNull();
  });

  it("where no other would do either, none is tried", async () => {
    opens = () => Promise.reject(new Error("no_space"));
    another = false;
    await follow(left(200));
    expect(did).toEqual(["gather", "choose", "open a", "broke a"]);
  });

  it("one that has to wait for its turn keeps it: no other is opened in its place", async () => {
    opens = async () => false;
    await follow(left(200));
    await follow(left(100));
    expect(did).toEqual(["gather", "choose", "open a"]);
    expect(preload.source).toBeNull();
  });

  it("one still opening is the one to play already", async () => {
    opens = () => new Promise(() => {});
    await follow(left(200));
    expect(name(preload.source)).toBe("a");
  });

  it("nobody has it: asked again half a minute later", async () => {
    have = [];
    await follow(left(200));
    await follow(left(190));
    expect(did).toEqual(["gather", "choose"]);
    vi.advanceTimersByTime(30_000);
    have = [b];
    await follow(left(170));
    expect(did).toEqual(["gather", "choose", "choose", "open b"]);
  });
});

describe("the film changes its source", () => {
  it("what was opened ahead is gone, and is opened again", async () => {
    await follow(left(200));
    preload.reset();
    expect(preload.source).toBeNull();
    await follow(left(190));
    expect(did).toEqual(["gather", "choose", "open a", "open a"]);
    expect(name(preload.source)).toBe("a");
  });

  it("an opening under way then counts for nothing", async () => {
    const answers: ((ok: boolean) => void)[] = [];
    opens = () => new Promise((r) => answers.push(r));
    await follow(left(200));
    preload.reset();
    await follow(left(190));
    answers[0](false);
    await settle();
    expect(name(preload.source), "the second one's").toBe("a");
    answers[1](true);
    await settle();
    await follow(left(180));
    expect(did).toEqual(["gather", "choose", "open a", "open a"]);
  });
});
