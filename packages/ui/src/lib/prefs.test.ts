import { describe, expect, it, vi } from "vitest";
import { settledStore } from "./prefs";

describe("settledStore", () => {
  it("prefs_wait_for_the_saved_ones", async () => {
    let finish!: (v: { volume: number }) => void;
    const save = vi.fn(async () => {});
    const store = settledStore(() => new Promise<{ volume: number }>((r) => (finish = r)), save);
    const loading = store.load();
    // A tap before the saved prefs arrived would overwrite them with defaults.
    expect(await store.save({ volume: 100 })).toBe(false);
    expect(save).not.toHaveBeenCalled();
    finish({ volume: 40 });
    expect(await loading).toEqual({ volume: 40 });
    expect(await store.save({ volume: 50 })).toBe(true);
    expect(save).toHaveBeenCalledWith({ volume: 50 });
  });

  it("unreadable_prefs_can_still_be_replaced", async () => {
    const save = vi.fn(async () => {});
    const store = settledStore<{ volume: number }>(async () => JSON.parse("{bad json"), save);
    await store.load().catch(() => {});
    expect(await store.save({ volume: 70 })).toBe(true);
  });

  it("prefs_the_app_did_not_answer_for_are_not_overwritten", async () => {
    const save = vi.fn(async () => {});
    const load = vi
      .fn<() => Promise<{ volume: number }>>()
      .mockRejectedValueOnce("command setting_get failed")
      .mockResolvedValueOnce({ volume: 40 });
    const store = settledStore(load, save);
    await store.load().catch(() => {});
    // The saved copy may be fine: saving the defaults over it would lose it.
    expect(store.settled).toBe(false);
    expect(await store.save({ volume: 100 })).toBe(false);
    expect(save).not.toHaveBeenCalled();
    // Read again later, it settles and saving works.
    expect(await store.load()).toEqual({ volume: 40 });
    expect(await store.save({ volume: 50 })).toBe(true);
  });

  it("one_read_at_a_time", async () => {
    const load = vi.fn(async () => ({ volume: 40 }));
    const store = settledStore(load, async () => {});
    await Promise.all([store.load(), store.load()]);
    expect(load).toHaveBeenCalledTimes(1);
  });
});
