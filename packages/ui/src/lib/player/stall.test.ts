import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { STALL_AFTER_MS, StallWatch } from "./stall";

describe("a source that stops buffering mid-film", () => {
  let calls: number[];
  let watch: StallWatch;
  beforeEach(() => {
    vi.useFakeTimers();
    calls = [];
    watch = new StallWatch((attempt) => calls.push(attempt));
  });
  afterEach(() => {
    watch.dispose();
    vi.useRealTimers();
  });

  it("fails only after 30 continuous seconds, once per buffering period", async () => {
    watch.buffering(1);
    await vi.advanceTimersByTimeAsync(STALL_AFTER_MS - 1);
    expect(calls).toEqual([]);
    watch.buffering(1);
    await vi.advanceTimersByTimeAsync(1);
    expect(calls).toEqual([1]);
    await vi.advanceTimersByTimeAsync(60_000);
    expect(calls).toEqual([1]);
    // A later network failure may hit the same source again; it is a new buffering period.
    watch.recovered();
    watch.buffering(1);
    await vi.advanceTimersByTimeAsync(STALL_AFTER_MS);
    expect(calls).toEqual([1, 1]);
  });

  it("recovery, a pause and going out of sight cancel the wait", async () => {
    watch.buffering(1);
    watch.recovered();
    watch.buffering(1);
    watch.pause();
    watch.buffering(1);
    watch.visible(false);
    await vi.advanceTimersByTimeAsync(60_000);
    expect(calls).toEqual([]);
    // Merely becoming visible again doesn't mean the player is buffering.
    watch.visible(true);
    await vi.advanceTimersByTimeAsync(60_000);
    expect(calls).toEqual([]);
  });

  it("an old source's timer can't fail its replacement", async () => {
    watch.buffering(1);
    await vi.advanceTimersByTimeAsync(STALL_AFTER_MS / 2);
    watch.recovered();
    watch.buffering(2);
    await vi.advanceTimersByTimeAsync(STALL_AFTER_MS / 2);
    expect(calls).toEqual([]);
    await vi.advanceTimersByTimeAsync(STALL_AFTER_MS / 2);
    expect(calls).toEqual([2]);
  });

  it("leaving the player cancels it", async () => {
    watch.buffering(1);
    watch.dispose();
    await vi.advanceTimersByTimeAsync(60_000);
    expect(calls).toEqual([]);
  });
});
