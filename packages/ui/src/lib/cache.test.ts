import { afterEach, describe, expect, it, vi } from "vitest";
import { cached, cacheClear, cacheExpire, cacheRevision, cacheSize, perCache, viewRevision } from "./cache";

describe("cached", () => {
  afterEach(() => {
    cacheClear();
    vi.useRealTimers();
  });

  it("cached_forgets_old_entries", async () => {
    for (let i = 0; i < 250; i++) await cached(`k${i}`, 60_000, async () => i);
    expect(cacheSize()).toBe(200);
    // The newest stay.
    let loads = 0;
    expect(await cached("k249", 60_000, async () => (loads++, -1))).toBe(249);
    expect(loads).toBe(0);

    vi.useFakeTimers();
    cacheClear();
    await cached("short", 1_000, async () => 1);
    await cached("long", 60_000, async () => 2);
    vi.advanceTimersByTime(5_000);
    await cached("new", 60_000, async () => 3);
    expect(cacheSize()).toBe(2);
  });

  it("a_failed_load_is_not_kept", async () => {
    await cached("x", 60_000, async () => Promise.reject(new Error("offline"))).catch(() => {});
    expect(await cached("x", 60_000, async () => 7)).toBe(7);
  });
});

it("a sync asks again and keeps what the pages hold", async () => {
  const held = perCache(() => new Set<string>());
  const [before, views] = [cacheRevision(), viewRevision()];
  held().add("row");
  await cached("k", 60_000, async () => 1);
  cacheExpire();
  expect(await cached("k", 60_000, async () => 2)).toBe(2);
  expect([cacheRevision() > before, viewRevision(), held().size]).toEqual([true, views, 1]);
  cacheClear();
  expect([viewRevision() > views, held().size]).toEqual([true, 0]);
});

it("a failed request cannot evict a replacement after invalidation", async () => {
  let reject!: (e: Error) => void;
  const first = cached("same", 60000, () => new Promise((_, fail) => (reject = fail)));
  cacheClear();
  const replacement = cached("same", 60000, async () => "new");
  reject(new Error("offline"));
  await expect(first).rejects.toThrow("offline");
  expect(cached("same", 60000, async () => "wrong")).toBe(replacement);
  cacheClear();
});
