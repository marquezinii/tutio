// @vitest-environment happy-dom
import { afterEach, expect, it, vi } from "vitest";
import { watchIdle } from "./idle.svelte";

afterEach(() => vi.useRealTimers());

it("postpones selection on input and asks once when a backgrounded tab wakes", () => {
  vi.useFakeTimers();
  const expired = vi.fn();
  const stop = watchIdle(5, expired);
  vi.advanceTimersByTime(290000);
  document.dispatchEvent(new Event("keydown"));
  vi.advanceTimersByTime(299000);
  expect(expired).not.toHaveBeenCalled();
  vi.setSystemTime(Date.now() + 2000);
  document.dispatchEvent(new Event("visibilitychange"));
  vi.advanceTimersByTime(10000);
  expect(expired).toHaveBeenCalledTimes(1);
  stop();
});

it("cancels the timer on entering playback", () => {
  vi.useFakeTimers();
  const expired = vi.fn();
  watchIdle(5, expired)();
  vi.advanceTimersByTime(310000);
  expect(expired).not.toHaveBeenCalled();
});
