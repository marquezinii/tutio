// @vitest-environment happy-dom
import { afterEach, expect, it, vi } from "vitest";
import { busyWhileOpen, watchIdle } from "./idle.svelte";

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

// A trailer's clicks stay inside YouTube's frame, and an emailed code takes a while to arrive.
it("waits for what is open, and counts from when it closes", () => {
  vi.useFakeTimers();
  const expired = vi.fn();
  const stop = watchIdle(5, expired);
  const close = busyWhileOpen();
  vi.advanceTimersByTime(17 * 60_000);
  // Back from the email app, with the form still open.
  document.dispatchEvent(new Event("visibilitychange"));
  document.dispatchEvent(new Event("pointerdown"));
  expect(expired).not.toHaveBeenCalled();
  vi.advanceTimersByTime(4 * 60_000);
  close();
  vi.advanceTimersByTime(299_000);
  expect(expired).not.toHaveBeenCalled();
  vi.advanceTimersByTime(1000);
  expect(expired).toHaveBeenCalledTimes(1);
  stop();
});
