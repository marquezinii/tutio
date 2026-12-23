import { beforeEach, describe, expect, it, vi } from "vitest";

const playerPrefsApi = vi.fn();
const savePlayerPrefsApi = vi.fn(async () => {});
vi.mock("./api", () => ({ api: { playerPrefs: playerPrefsApi, savePlayerPrefs: savePlayerPrefsApi } }));

beforeEach(() => {
  vi.resetModules();
  vi.clearAllMocks();
});

// Each test loads a fresh copy: the module keeps one shared copy of the preferences.
const load = () => import("./playerPrefs.svelte");

describe("player preferences", () => {
  it("saved_values_lay_over_the_defaults", async () => {
    playerPrefsApi.mockResolvedValue({ volume: 40, subColor: "#FFFF00" });
    const m = await load();
    const prefs = await m.loadPlayerPrefs();
    expect(prefs).toEqual({ ...m.PLAYER_DEFAULTS, volume: 40, subColor: "#FFFF00" });
  });

  it("the_defaults_are_what_the_backend_assumes", async () => {
    const { PLAYER_DEFAULTS } = await load();
    expect(PLAYER_DEFAULTS).toEqual({
      hwdec: true,
      subScale: 1,
      subColor: "#FFFFFF",
      subStyle: "outline",
      subPos: 100,
      volume: 100,
      seekStep: 10,
      autoNext: true,
      torrents: "allow",
      maxSizeGb: 0,
    });
  });

  it("unreadable_preferences_count_as_unset", async () => {
    playerPrefsApi.mockRejectedValue(new SyntaxError("bad json"));
    const m = await load();
    expect(await m.loadPlayerPrefs()).toEqual(m.PLAYER_DEFAULTS);
  });

  it("a_change_lands_on_the_saved_copy_and_saves_everything", async () => {
    playerPrefsApi.mockResolvedValue({ volume: 40 });
    const m = await load();
    expect(await m.savePlayerPrefs({ seekStep: 5 })).toBe(true);
    expect(playerPrefsApi).toHaveBeenCalledTimes(1);
    expect(savePlayerPrefsApi).toHaveBeenCalledWith({ ...m.PLAYER_DEFAULTS, volume: 40, seekStep: 5 });
  });

  it("nothing_is_saved_while_the_saved_copy_cannot_be_read", async () => {
    playerPrefsApi.mockRejectedValue("command setting_get failed");
    const m = await load();
    expect(await m.savePlayerPrefs({ volume: 10 })).toBe(false);
    expect(savePlayerPrefsApi).not.toHaveBeenCalled();
  });

  it("a_reload_replaces_the_copy_and_drops_keys_it_no_longer_has", async () => {
    playerPrefsApi.mockResolvedValueOnce({ volume: 40, extra: 1 }).mockResolvedValueOnce({});
    const m = await load();
    await m.loadPlayerPrefs();
    expect((m.playerPrefs as unknown as Record<string, unknown>).extra).toBe(1);
    // Every load reads the backend again (another page or device may have changed them).
    await m.loadPlayerPrefs();
    expect(playerPrefsApi).toHaveBeenCalledTimes(2);
    expect(m.playerPrefs).toEqual(m.PLAYER_DEFAULTS);
  });

  it("unreadable_saved_preferences_may_be_replaced", async () => {
    playerPrefsApi.mockRejectedValue(new SyntaxError("bad json"));
    const m = await load();
    expect(await m.savePlayerPrefs({ volume: 70 })).toBe(true);
    expect(savePlayerPrefsApi).toHaveBeenCalledWith({ ...m.PLAYER_DEFAULTS, volume: 70 });
  });

  it("a_change_that_was_not_saved_goes_back_unless_the_next_save_took_it_along", async () => {
    playerPrefsApi.mockResolvedValue({ volume: 40 });
    const m = await load();
    expect(await m.savePlayerPrefs({ seekStep: 5 })).toBe(true);
    savePlayerPrefsApi.mockRejectedValueOnce("storage_failed: disk full");
    await expect(m.savePlayerPrefs({ volume: 90 })).rejects.toBe("storage_failed: disk full");
    expect(m.playerPrefs).toEqual({ ...m.PLAYER_DEFAULTS, volume: 40, seekStep: 5 });
    // Two at once: the second is saved with the first one in it, so neither was lost.
    savePlayerPrefsApi.mockRejectedValueOnce("storage_failed: disk full");
    const first = m.savePlayerPrefs({ volume: 90, seekStep: 30 });
    const second = m.savePlayerPrefs({ volume: 60 });
    expect(await Promise.all([first, second])).toEqual([true, true]);
    const now = { ...m.PLAYER_DEFAULTS, volume: 60, seekStep: 30 };
    expect(savePlayerPrefsApi).toHaveBeenLastCalledWith(now);
    expect(m.playerPrefs).toEqual(now);
  });
});

it("two early edits share one read, write in order and roll back only the failed save", async () => {
  const m = await load();
  playerPrefsApi.mockResolvedValue({ volume: 35 });
  let finish!: () => void;
  savePlayerPrefsApi.mockReturnValueOnce(new Promise<void>((resolve) => (finish = resolve)))
    .mockRejectedValueOnce(new Error("full"));
  const first = m.savePlayerPrefs({ seekStep: 5 });
  const second = m.savePlayerPrefs({ volume: 85 });
  await vi.waitFor(() => expect(savePlayerPrefsApi).toHaveBeenCalledTimes(1));
  expect(m.playerPrefs).toMatchObject({ volume: 85, seekStep: 5 });
  finish();
  await expect(first).resolves.toBe(true);
  await expect(second).rejects.toThrow("full");
  expect(playerPrefsApi).toHaveBeenCalledTimes(1);
  expect(m.playerPrefs).toMatchObject({ volume: 35, seekStep: 5 });
});

it("a failed refresh preserves the screen and blocks writes until the next read", async () => {
  const m = await load();
  playerPrefsApi.mockResolvedValueOnce({ sourceMode: "manual" }).mockRejectedValue(new Error("busy"));
  await m.loadPlayerPrefs();
  await m.loadPlayerPrefs();
  expect(m.playerPrefs.sourceMode).toBe("manual");
  expect(await m.savePlayerPrefs({ volume: 10 })).toBe(false);
  expect(savePlayerPrefsApi).not.toHaveBeenCalled();
  expect(m.playerPrefs.volume).toBe(100);
});
