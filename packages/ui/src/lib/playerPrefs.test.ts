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

  it("a_change_that_was_not_saved_goes_back_to_what_is", async () => {
    playerPrefsApi.mockResolvedValue({ volume: 40 });
    const m = await load();
    expect(await m.savePlayerPrefs({ seekStep: 5 })).toBe(true);
    savePlayerPrefsApi.mockRejectedValueOnce("storage_failed: disk full");
    const patch = { volume: 90, seekStep: 30 };
    await expect(m.savePlayerPrefs(patch)).rejects.toBe("storage_failed: disk full");
    // Moved again while the first save was failing: that one stays.
    m.playerPrefs.volume = 60;
    m.undoPlayerPrefs(patch);
    expect(m.playerPrefs).toEqual({ ...m.PLAYER_DEFAULTS, volume: 60, seekStep: 5 });
  });
});
