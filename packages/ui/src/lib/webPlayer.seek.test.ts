// @vitest-environment happy-dom
// Jumping in the browser's player: where the page is told the film is, before anything plays
// there. A source can break on the jump (one whose sound changes shape after its opening does,
// in every Chromium), and the next one must start where the person went, not where they were.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { PlayerEvent, Stream } from "./types";
import { webListen } from "./webEvents";
import { playerWorker, webCommand, webPlay, webStop } from "./webPlayer";

/** What hls.js was told to start each playlist at. */
const starts: unknown[] = [];
vi.mock("hls.js", () => ({
  default: class {
    static Events = {};
    static isSupported = () => true;
    subtitleTracks = [];
    constructor(config: { startPosition: number }) {
      starts.push(config.startPosition);
    }
    on() {}
    loadSource() {}
    attachMedia() {}
    destroy() {}
  },
}));

const events: PlayerEvent[] = [];
await webListen<PlayerEvent>("player", (e) => void events.push(e.payload));
const values = (name: string) => events.flatMap((e) => (e.type === "property" && e.name === name ? [e.value] : []));

const ranges = (end: number) => ({ length: 1, start: () => 0, end: () => end });
/** Safari, for a moment after it knows the film's length. */
const NOT_SAID = { length: 0, start: () => 0, end: () => 0 };

/** Plays a film of `duration` seconds whose server lets it be entered up to `seekable`. */
async function play(o: { resumeAt?: number; duration?: number; seekable?: number | null } = {}) {
  const { resumeAt = null, duration = 6000 } = o;
  const seekable = o.seekable === undefined ? duration : o.seekable;
  await webPlay({ url: "https://films.example/a.mp4", behaviorHints: {} } as Stream, resumeAt, "movie", "tt1");
  const v = document.querySelector("video")!;
  const own = (name: string, value: unknown) => Object.defineProperty(v, name, { value, writable: true, configurable: true });
  own("duration", duration);
  own("seekable", seekable === null ? NOT_SAID : ranges(seekable));
  own("readyState", 4);
  own("currentTime", resumeAt ?? 0);
  v.dispatchEvent(new Event("loadedmetadata"));
  return v;
}

beforeEach(() => {
  events.length = 0;
  playerWorker(async (cmd) => (cmd === "web_subtitles" ? [] : null));
  vi.stubGlobal("MediaError", { MEDIA_ERR_NETWORK: 2, MEDIA_ERR_DECODE: 3, MEDIA_ERR_SRC_NOT_SUPPORTED: 4 });
  vi.spyOn(HTMLMediaElement.prototype, "play").mockResolvedValue(undefined);
  vi.spyOn(HTMLMediaElement.prototype, "load").mockReturnValue(undefined);
});

// `player` restored from a backup as `null` failed every source.
it("plays with saved preferences that can't be read", async () => {
  for (const saved of ["null", "5", "[]", "{oops", '{"subScale":"big","subColor":7}']) {
    playerWorker(async (cmd) => (cmd === "web_subtitles" ? [] : saved));
    await expect(play()).resolves.toBeInstanceOf(HTMLVideoElement);
  }
});

describe("jumping in the browser's player", () => {
  it("says where the film went before the source answers, so a broken one leaves the place", async () => {
    const v = await play();
    webCommand(["seek", "3078", "absolute"]);
    v.dispatchEvent(new Event("seeking"));
    Object.defineProperty(v, "error", { value: { code: 3, message: "decode" }, configurable: true });
    v.dispatchEvent(new Event("error"));
    const told = events.findIndex((e) => e.type === "property" && e.name === "time-pos" && e.value === 3078);
    const broke = events.findIndex((e) => e.type === "endFile");
    expect(told).toBeGreaterThanOrEqual(0);
    expect(broke).toBeGreaterThan(told);
  });

  it("drops a jump the server can't serve instead of starting the film over", async () => {
    const v = await play({ seekable: 0 });
    v.currentTime = 40;
    webCommand(["seek", "3078", "absolute"]);
    expect(v.currentTime).toBe(40);
    expect(values("seek-refused")).toEqual([true]);
  });

  it("says so when it can't start where the film was left", async () => {
    await play({ resumeAt: 1200, seekable: 0 });
    expect(values("seek-refused")).toEqual([true]);
    events.length = 0;
    await play({ resumeAt: 1200 });
    await play({ seekable: 0 });
    expect(values("seek-refused")).toEqual([]);
  });
});

// A server that makes the film as it is watched gives a list with no end yet: left to itself, a
// player opens that as it does a live channel, near the newest part (R-PLAY-16).
describe("a playlist still being written", () => {
  const list = (kind: string, resumeAt: number | null) => webPlay({ url: "https://films.example/a.m3u8", behaviorHints: {} } as Stream, resumeAt, kind, "tt1");
  const own = (v: HTMLVideoElement, name: string, value: unknown) => Object.defineProperty(v, name, { value, writable: true, configurable: true });

  it("is asked for its beginning through hls.js, and a channel for what is on now", async () => {
    vi.spyOn(HTMLMediaElement.prototype, "canPlayType").mockReturnValue("");
    starts.length = 0;
    await list("movie", 0);
    await list("movie", 300);
    await list("tv", null);
    expect(starts).toEqual([0, 300, -1]);
  });

  it("goes to its beginning in the browser's own HLS, and a channel stays where it opened", async () => {
    vi.spyOn(HTMLMediaElement.prototype, "canPlayType").mockReturnValue("maybe");
    const opened = async (kind: string, resumeAt: number | null, duration: number) => {
      await list(kind, resumeAt);
      const v = document.querySelector("video")!;
      own(v, "duration", duration);
      own(v, "seekable", { length: 1, start: () => 2, end: () => 90 });
      own(v, "currentTime", 72);
      v.dispatchEvent(new Event("loadedmetadata"));
      return v.currentTime;
    };
    expect(await opened("movie", 0, Infinity)).toBe(2);
    expect(await opened("tv", null, Infinity)).toBe(72);
    expect(await opened("movie", 0, 90)).toBe(72);
  });
});

// A `<video>` plays the sound of a film whose picture it can't decode, and says nothing of it.
describe("sound without a picture", () => {
  beforeEach(() => void vi.useFakeTimers());
  afterEach(() => {
    webStop();
    vi.useRealTimers();
  });

  /** Opens `address`, whose picture is `width` pixels wide by the time it plays. */
  async function sounds(address: string, kind = "movie", width = 0) {
    await webPlay({ url: `https://films.example/${address}`, behaviorHints: {} } as Stream, 0, kind, "tt1");
    const v = document.querySelector("video")!;
    Object.defineProperty(v, "videoWidth", { value: width, writable: true, configurable: true });
    events.length = 0;
    for (const e of ["loadedmetadata", "playing", "timeupdate"]) v.dispatchEvent(new Event(e));
    return v;
  }
  const told = () => events.filter((e) => e.type !== "property").map((e) => e.type);

  it("is a source that fails, told once the picture had its time to come", async () => {
    const v = await sounds("a.mp4");
    expect(told()).toEqual(["fileLoaded"]);
    // A position that moves would count as a picture.
    expect(values("time-pos")).toEqual([]);
    vi.advanceTimersByTime(2000);
    expect(told()).toEqual(["fileLoaded", "endFile"]);
    expect(v.getAttribute("src")).toBeNull();
  });

  it("isn't when the size comes a moment later, as in Safari", async () => {
    const v = await sounds("a.mp4");
    vi.advanceTimersByTime(300);
    Object.defineProperty(v, "videoWidth", { value: 1920 });
    v.dispatchEvent(new Event("resize"));
    expect(told()).toEqual(["fileLoaded", "playbackRestart"]);
    vi.advanceTimersByTime(5000);
    v.dispatchEvent(new Event("timeupdate"));
    expect(told()).toEqual(["fileLoaded", "playbackRestart"]);
    expect(values("time-pos")).toHaveLength(1);
  });

  it("is what a podcast, a radio or a file of sound has", async () => {
    for (const [address, kind] of [["a.mp3?key=1", "series"], ["a.mp4", "channel"], ["a.mp4", "podcast"]]) {
      await sounds(address, kind);
      expect(told()).toEqual(["fileLoaded", "playbackRestart"]);
    }
    await sounds("a.mp4", "movie", 1920);
    expect(told()).toEqual(["fileLoaded", "playbackRestart"]);
  });
});

describe("a browser that says where a film can be entered only after its length", () => {
  beforeEach(() => void vi.useFakeTimers());
  afterEach(() => void vi.useRealTimers());

  it("is given a moment before the source is passed over", async () => {
    const v = await play({ resumeAt: 1200, seekable: null });
    expect(values("seek-refused")).toEqual([]);
    vi.advanceTimersByTime(500);
    Object.defineProperty(v, "seekable", { value: ranges(6000), configurable: true });
    vi.advanceTimersByTime(10_000);
    expect(values("seek-refused")).toEqual([]);
  });

  it("and one that never says it plays only from the start", async () => {
    await play({ resumeAt: 1200, seekable: null });
    vi.advanceTimersByTime(10_000);
    expect(values("seek-refused")).toEqual([true]);
  });

  it("the wait ends with the film it was about", async () => {
    await play({ resumeAt: 1200, seekable: null });
    await play();
    vi.advanceTimersByTime(10_000);
    expect(values("seek-refused")).toEqual([]);
  });
});
