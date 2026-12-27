import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { countdown } from "./countdown";

describe("the countdown to the next episode", () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => {
    vi.restoreAllMocks();
    vi.useRealTimers();
  });

  it("tells_each_second_and_ends_once", () => {
    const seen: number[] = [];
    const done = vi.fn();
    countdown(4, (left) => seen.push(left), done);
    vi.advanceTimersByTime(3999);
    expect(seen).toEqual([3, 2, 1]);
    expect(done).not.toHaveBeenCalled();
    vi.advanceTimersByTime(60_000);
    expect(done).toHaveBeenCalledTimes(1);
    expect(seen.at(-1)).toBe(1);
  });

  // A window minimized for long: its repeating timers come once a minute, or later.
  it("ends_on_time_even_when_the_ticks_never_come", () => {
    vi.spyOn(globalThis, "setInterval").mockReturnValue(0 as unknown as ReturnType<typeof setInterval>);
    const done = vi.fn();
    countdown(8, () => {}, done);
    vi.advanceTimersByTime(8000);
    expect(done).toHaveBeenCalledTimes(1);
  });

  it("called_off_it_neither_ticks_nor_ends", () => {
    const tick = vi.fn();
    const done = vi.fn();
    const stop = countdown(8, tick, done);
    vi.advanceTimersByTime(2000);
    stop();
    vi.advanceTimersByTime(60_000);
    expect(tick).toHaveBeenCalledTimes(2);
    expect(done).not.toHaveBeenCalled();
  });
});
