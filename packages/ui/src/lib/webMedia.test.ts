import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { showToSystem } from "./webMedia";

const handlers = new Map<string, unknown>();
const session = {
  metadata: null as unknown,
  setActionHandler(action: string, handler: unknown) {
    // As a browser without that control answers.
    if (action === "previoustrack") throw new TypeError("not a control");
    handlers.set(action, handler);
  },
};

beforeEach(() => {
  handlers.clear();
  session.metadata = null;
  vi.stubGlobal("navigator", { mediaSession: session });
  vi.stubGlobal("MediaMetadata", class { constructor(public of: unknown) {} });
});
afterEach(() => vi.unstubAllGlobals());

it("hands the film and its controls to the system, and takes both back", () => {
  const play = () => {};
  const stop = showToSystem({ title: "T1:E2 Rain", show: "A series", poster: "https://img.example/p.jpg" }, { play, previoustrack: play, nexttrack: null });
  expect(session.metadata).toMatchObject({ of: { title: "T1:E2 Rain", artist: "A series", artwork: [{ src: "https://img.example/p.jpg" }] } });
  // One the browser doesn't know doesn't take the others away.
  expect([...handlers]).toEqual([["play", play], ["nexttrack", null]]);
  stop();
  expect(session.metadata).toBeNull();
  expect([...handlers.values()]).toEqual([null, null]);
});

it("does nothing where the system has no such controls", () => {
  vi.stubGlobal("navigator", {});
  expect(() => showToSystem({ title: "A film", poster: null }, { play: () => {} })()).not.toThrow();
});
