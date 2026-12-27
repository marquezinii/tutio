import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { STALL_AFTER_MS, StallWatch } from "./stall";

describe("a source that stops sending mid-film", () => {
  let stalls: number;
  let watch: StallWatch;
  const wait = (ms: number) => vi.advanceTimersByTimeAsync(ms);
  beforeEach(() => {
    vi.useFakeTimers();
    stalls = 0;
    watch = new StallWatch(() => stalls++);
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
