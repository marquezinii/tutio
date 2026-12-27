import { expect, it, vi } from "vitest";
import { cacheClear, cacheExpire } from "./cache";
import { lastView } from "./lastView";

let who = "first";
const navigation = vi.hoisted(() => ({ type: "popstate" }));
vi.mock("$app/state", () => ({ navigating: navigation }));
vi.mock("./session.svelte", () => ({ viewer: () => who }));

it("back restores only the viewer and cache that opened the page", () => {
  const open = lastView<string>();
  const first = open();
  first.keep("my titles");
  expect(open().back).toBe("my titles");
  navigation.type = "link";
  expect(open().back).toBeNull();
  navigation.type = "popstate";
  who = "second";
  first.keep("late save");
  expect(open().back).toBeNull();
  const second = open();
  second.keep("new titles");
  expect(open().back).toBe("new titles");
  // A sync asks everything again, and leaves the page gone back to as it was.
  cacheExpire();
  expect(open().back).toBe("new titles");
  second.keep("titles after the sync");
  expect(open().back).toBe("titles after the sync");
  cacheClear();
  second.keep("stale titles");
  expect(open().back).toBeNull();
});
