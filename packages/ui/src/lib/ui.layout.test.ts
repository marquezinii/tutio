// @vitest-environment happy-dom
// The posters' size follows the window: made narrow (or wide), a browser changes to the phone's
// arrangement on the spot, and its posters with it.
import { expect, it, vi } from "vitest";

vi.mock("./api", () => ({ api: { setting: async () => null, setSetting: async () => {} } }));

it("the_posters_change_size_with_the_arrangement_of_the_screen", async () => {
  Object.assign(window, { innerWidth: 1280 });
  const { loadUi } = await import("./ui.svelte");
  await loadUi();
  const width = () => document.documentElement.style.getPropertyValue("--poster-w");
  expect(width()).toBe("clamp(140px, 11vw, 186px)");
  Object.assign(window, { innerWidth: 500 });
  window.dispatchEvent(new Event("resize"));
  expect(width()).toBe("clamp(92px, calc((min(100vw, 100vh) - 52px) / 3.35), 132px)");
  Object.assign(window, { innerWidth: 1280 });
  window.dispatchEvent(new Event("resize"));
  expect(width()).toBe("clamp(140px, 11vw, 186px)");
});
