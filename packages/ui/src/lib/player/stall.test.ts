import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { PREPARE_AFTER_MS, Runway, STALL_AFTER_MS, StallWatch, SWITCH_AFTER_MS } from "./stall";

describe("a source that stops sending mid-film", () => {
  let stalls: number;
  let told: number[];
  let watch: StallWatch;
  const wait = (ms: number) => vi.advanceTimersByTimeAsync(ms);
  beforeEach(() => {
    vi.useFakeTimers();
    stalls = 0;
    told = [];
    watch = new StallWatch((ms) => {
      told.push(ms);
      if (ms >= STALL_AFTER_MS) stalls++;
    });
    watch.hold("opening", false);
  });
  afterEach(() => vi.useRealTimers());

  it("is told once, after 30 s of nothing", async () => {
    watch.buffering(true);
    await wait(STALL_AFTER_MS - 1);
    expect(stalls).toBe(0);
    await wait(1);
    expect(stalls).toBe(1);
    await wait(STALL_AFTER_MS * 3);
    expect(stalls).toBe(1);
  });

  it("is told of on the way there, so that another source can be found and take over sooner", async () => {
    watch.buffering(true);
    await wait(PREPARE_AFTER_MS - 1);
    expect(told).toEqual([]);
    await wait(1);
    expect(told).toEqual([PREPARE_AFTER_MS]);
    await wait(SWITCH_AFTER_MS - PREPARE_AFTER_MS);
    expect(told).toEqual([PREPARE_AFTER_MS, SWITCH_AFTER_MS]);
    // Then every two seconds: the other source may be ready only now.
    await wait(4000);
    expect(told.slice(2)).toEqual([SWITCH_AFTER_MS + 2000, SWITCH_AFTER_MS + 4000]);
  });

  it("says nothing more once whoever was told ended it", async () => {
    watch = new StallWatch((ms) => {
      told.push(ms);
      watch.reset();
    });
    watch.hold("opening", false);
    watch.buffering(true);
    await wait(STALL_AFTER_MS * 2);
    expect(told).toEqual([PREPARE_AFTER_MS]);
  });

  it("isn't stalled when data comes back in time", async () => {
    watch.buffering(true);
    await wait(STALL_AFTER_MS - 1);
    watch.buffering(false);
    await wait(STALL_AFTER_MS * 2);
    expect(stalls).toBe(0);
    watch.buffering(true);
    await wait(STALL_AFTER_MS);
    expect(stalls).toBe(1);
  });

  // The player said it was waiting once, before the pause: it won't say it again after.
  it("counts again after a pause in the middle of the wait", async () => {
    watch.buffering(true);
    watch.hold("paused", true);
    await wait(STALL_AFTER_MS * 10);
    expect(stalls).toBe(0);
    watch.hold("paused", false);
    await wait(STALL_AFTER_MS - 1);
    expect(stalls).toBe(0);
    await wait(1);
    expect(stalls).toBe(1);
  });

  it("doesn't blame the source while the device has no network", async () => {
    watch.hold("offline", true);
    watch.buffering(true);
    await wait(STALL_AFTER_MS * 10);
    expect(stalls).toBe(0);
    watch.hold("offline", false);
    await wait(STALL_AFTER_MS);
    expect(stalls).toBe(1);
  });

  it("needs every reason to hold gone", async () => {
    watch.buffering(true);
    watch.hold("offline", true);
    watch.hold("paused", true);
    watch.hold("offline", false);
    await wait(STALL_AFTER_MS * 2);
    expect(stalls).toBe(0);
  });

  it("starts over when the position moves or a seek asks for another place", async () => {
    watch.buffering(true);
    await wait(STALL_AFTER_MS - 1);
    watch.moved();
    await wait(STALL_AFTER_MS - 1);
    expect(stalls).toBe(0);
    await wait(1);
    expect(stalls).toBe(1);
  });

  it("moving on is no stall when nothing is awaited", async () => {
    watch.moved();
    await wait(STALL_AFTER_MS * 2);
    expect(stalls).toBe(0);
  });

  // Android may draw the first picture while still filling up, and then never get any further.
  it("counts from the picture a wait that began before it", async () => {
    watch.reset();
    watch.buffering(true);
    await wait(STALL_AFTER_MS * 2);
    expect(stalls).toBe(0);
    watch.hold("opening", false);
    await wait(STALL_AFTER_MS);
    expect(stalls).toBe(1);
  });

  it("a source left behind says nothing of the next", async () => {
    watch.buffering(true);
    await wait(STALL_AFTER_MS - 1);
    watch.reset();
    watch.hold("opening", false);
    await wait(STALL_AFTER_MS * 2);
    expect(stalls).toBe(0);
  });
});

describe("a film about to run out", () => {
  let runway: Runway;
  let at: number;
  beforeEach(() => {
    runway = new Runway();
    at = 0;
  });
  /** It plays for `secs`, with this much loaded at the end of them. */
  const play = (secs: number, from: number, loaded: (pos: number) => number, length = 3600) => {
    let low = false;
    for (let i = 0; i <= secs * 2; i++) {
      low = runway.low(from + i / 2, loaded(from + i / 2), length, at);
      at += 500;
    }
    return low;
  };

  it("is known before the picture stops: little is left and nothing comes", () => {
    expect(play(40, 100, () => 160)).toBe(false);
    expect(play(6, 146, () => 160)).toBe(true);
  });

  it("isn't one that goes on loading, however little is ahead", () => {
    expect(play(60, 100, (pos) => pos + 4)).toBe(false);
  });

  // A phone loads fifty seconds and stops, a browser as it likes.
  it("isn't one with plenty ahead, though nothing comes", () => {
    expect(play(60, 100, () => 400)).toBe(false);
  });

  it("isn't the end of the film, nor a channel, which has no length", () => {
    expect(play(12, 3587, () => 3600)).toBe(false);
    expect(play(30, 100, () => 101, 0)).toBe(false);
  });

  it("another source starts counting from nothing", () => {
    play(4, 150, () => 160);
    runway.reset();
    expect(play(4, 150, () => 160)).toBe(false);
  });
});
