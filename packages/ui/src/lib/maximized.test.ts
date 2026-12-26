import { expect, it, vi } from "vitest";
import { watchMaximized } from "./maximized";

const tick = () => new Promise((r) => setTimeout(r, 0));

function fakeWindow() {
  let resized: (() => void)[] = [];
  const win = {
    now: false,
    isMaximized: vi.fn(async () => win.now),
    onResized: vi.fn(async (handler: unknown) => {
      resized.push(handler as () => void);
      return () => void (resized = resized.filter((h) => h !== handler));
    }),
    /** Maximized or restored any way there is: the button, a double click on the bar, Win + ↑. */
    become(maximized: boolean) {
      win.now = maximized;
      resized.forEach((h) => h());
    },
    listeners: () => resized.length,
  };
  return win;
}

it("tells_what_the_window_is_now_and_every_time_it_changes", async () => {
  const win = fakeWindow();
  win.now = true;
  const told: boolean[] = [];
  const stop = watchMaximized(win, (m) => told.push(m));
  await tick();
  win.become(false);
  await tick();
  expect(told).toEqual([true, false]);
  stop();
  await tick();
  expect(win.listeners()).toBe(0);
});

it("a_bar_that_is_gone_hears_nothing_and_leaves_nothing_listening", async () => {
  const win = fakeWindow();
  const told = vi.fn();
  // The player's bar comes and goes with full screen, sooner than Windows answers.
  watchMaximized(win, told)();
  await tick();
  expect(told).not.toHaveBeenCalled();
  expect(win.listeners()).toBe(0);
});
