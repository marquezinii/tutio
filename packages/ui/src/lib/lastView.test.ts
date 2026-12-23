import { expect, it, vi } from "vitest";
import { cacheClear } from "./cache";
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
  cacheClear();
  second.keep("stale titles");
  expect(open().back).toBeNull();
});
