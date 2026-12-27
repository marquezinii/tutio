import { expect, test } from "vitest";
import { cacheClear, cacheExpire } from "./cache";
import { lastSaga } from "./lastSaga";
import type { Saga } from "./types";

const saga = (name: string): Saga => ({ name, parts: [], current: null, seen: [], next: null });

test("a film gone back to has the saga its page showed last, in that language", () => {
  expect(lastSaga("tt1", "en").saga).toBeNull();
  lastSaga("tt1", "en").keep(saga("Road"));
  lastSaga("tt1", "en").keep(saga("Long Road"));
  expect(lastSaga("tt1", "en").saga?.name).toBe("Long Road");
  expect(lastSaga("tt1", "pt-BR").saga).toBeNull();
  expect(lastSaga("tt2", "en").saga).toBeNull();
  // A sync brought something: the page gone back to is still as it was left.
  cacheExpire();
  expect(lastSaga("tt1", "en").saga?.name).toBe("Long Road");
});

// A kids profile must not find the films another profile's page listed (R-PROF-10).
test("another viewer finds nothing, not even an answer that was on its way", () => {
  const before = lastSaga("tt1", "en");
  before.keep(saga("Road"));
  cacheClear();
  expect(lastSaga("tt1", "en").saga).toBeNull();
  before.keep(saga("Road"));
  expect(lastSaga("tt1", "en").saga).toBeNull();
});

test("only the films seen last are kept", () => {
  cacheClear();
  for (let i = 0; i < 40; i++) lastSaga(`tt${i}`, "en").keep(saga(`${i}`));
  expect(lastSaga("tt0", "en").saga).toBeNull();
  expect(lastSaga("tt39", "en").saga?.name).toBe("39");
});
