import { afterEach, expect, it, vi } from "vitest";
import { forgetViewerStorage, inTab, onDevice } from "./pageStorage";

afterEach(() => vi.unstubAllGlobals());

// Chrome with site data blocked throws on `sessionStorage` itself: read while the modules loaded,
// it took the whole app down before the page could say why.
it("a_browser_that_keeps_nothing_still_remembers_while_the_page_lives", async () => {
  const blocked = {
    get(): never {
      throw new Error("SecurityError");
    },
    configurable: true,
  };
  Object.defineProperty(globalThis, "sessionStorage", blocked);
  Object.defineProperty(globalThis, "localStorage", blocked);
  try {
    expect(inTab.get("k")).toBeNull();
    inTab.set("k", "v");
    expect(inTab.get("k")).toBe("v");
    inTab.remove("k");
    expect(inTab.get("k")).toBeNull();
    vi.resetModules();
    const { session } = await import("./session.svelte");
    const { updates } = await import("./updater.svelte");
    expect([session.chosen, updates.snooze]).toEqual([false, null]);
  } finally {
    Reflect.deleteProperty(globalThis, "sessionStorage");
    Reflect.deleteProperty(globalThis, "localStorage");
  }
});

it("a_full_browser_keeps_the_newest_value_for_the_page", () => {
  let full = true;
  const kept = new Map([["k", "old"]]);
  vi.stubGlobal("localStorage", {
    getItem: (k: string) => kept.get(k) ?? null,
    setItem: (k: string, v: string) => {
      if (full) throw new Error("QuotaExceededError");
      kept.set(k, v);
    },
    removeItem: (k: string) => kept.delete(k),
  });
  onDevice.set("k", "new");
  expect(onDevice.get("k")).toBe("new");
  full = false;
  onDevice.set("k", "newer");
  expect([onDevice.get("k"), kept.get("k")]).toEqual(["newer", "newer"]);
});

it("signing_out_forgets_the_viewers_choices_kept_or_not", () => {
  const kept = new Map([["tutio.recentSearches.a", "[]"], ["tutio.discover", "{}"], ["tutio.librarySort", "name"], ["other.app", "1"]]);
  vi.stubGlobal("localStorage", {
    get length() {
      return kept.size;
    },
    key: (i: number) => [...kept.keys()][i] ?? null,
    getItem: (k: string) => kept.get(k) ?? null,
    setItem: () => {
      throw new Error("QuotaExceededError");
    },
    removeItem: (k: string) => kept.delete(k),
  });
  expect(onDevice.set("tutio.discover.b", "{}")).toBe(false);
  onDevice.set("tutio.tonight.b", "{}");
  forgetViewerStorage();
  expect([...kept.keys()]).toEqual(["tutio.librarySort", "other.app"]);
  expect(onDevice.get("tutio.discover.b")).toBeNull();
  expect(onDevice.get("tutio.tonight.b")).toBeNull();
});
