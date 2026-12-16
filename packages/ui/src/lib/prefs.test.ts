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
    const store = settledStore<{ volume: number }>(() => Promise.reject(new Error("bad json")), save);
    await store.load().catch(() => {});
    expect(await store.save({ volume: 70 })).toBe(true);
  });
});
