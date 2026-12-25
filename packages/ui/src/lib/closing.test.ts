import type { Window } from "@tauri-apps/api/window";
import { beforeEach, expect, it, vi } from "vitest";

// As Tauri does it: a close asked for goes to every page listener, and each one destroys the
// window once its handler is done.
type Handler = Parameters<Window["onCloseRequested"]>[0];
let handlers: Handler[] = [];
const destroyed = vi.fn();
const win = {
  onCloseRequested: vi.fn(async (handler: Handler) => {
    handlers.push(handler);
    return () => void (handlers = handlers.filter((h) => h !== handler));
  }),
};
const close = () => Promise.all(handlers.map(async (h) => (await h({} as never), destroyed())));

let closing: typeof import("./closing");
beforeEach(async () => {
  handlers = [];
  vi.clearAllMocks();
  vi.resetModules();
  closing = await import("./closing");
});

it("the_window_waits_for_the_film_to_be_saved", async () => {
  const order: string[] = [];
  destroyed.mockImplementation(() => order.push("destroyed"));
  const off = closing.saveBeforeClosing(win, async () => {
    await new Promise((r) => setTimeout(r, 5));
    order.push("saved");
  });
  await close();
  expect(order).toEqual(["saved", "destroyed"]);
  off();
  await Promise.resolve();
  expect(handlers).toHaveLength(0);
});

// Tauri keeps the listener of a page that was reloaded: it holds the window open for an answer
// that nobody gives, unless the new page does.
it("after_a_reload_the_window_closes_again", async () => {
  closing.answerClosing(win);
  closing.answerClosing(win);
  await Promise.resolve();
  expect(handlers).toHaveLength(1);
  await close();
  expect(destroyed).toHaveBeenCalledTimes(1);
});

it("after_a_reload_a_later_film_is_still_saved_once_before_closing", async () => {
  const order: string[] = [];
  destroyed.mockImplementation(() => order.push("destroyed"));
  const save = vi.fn(async () => {
    await new Promise((r) => setTimeout(r, 5));
    order.push("saved");
  });
  closing.answerClosing(win);
  closing.saveBeforeClosing(win, save);
  await close();
  expect(save).toHaveBeenCalledTimes(1);
  expect(order[0]).toBe("saved");
});

it("a_film_that_was_left_is_not_saved_again", async () => {
  const save = vi.fn(async () => {});
  closing.answerClosing(win);
  closing.saveBeforeClosing(win, save)();
  await close();
  expect(save).not.toHaveBeenCalled();
});
