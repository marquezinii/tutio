import { beforeEach, describe, expect, it, vi } from "vitest";

const homePrefsApi = vi.fn();
const saveHomePrefsApi = vi.fn(async (_prefs: { hidden?: string[] }) => {});
vi.mock("./api", () => ({ api: { homePrefs: homePrefsApi, saveHomePrefs: saveHomePrefsApi } }));

beforeEach(() => {
  vi.resetModules();
  vi.clearAllMocks();
});

// Each test loads a fresh copy: the module keeps one saved-copy guard.
const load = () => import("./homePrefs");

describe("home rows shown or hidden", () => {
  it("a_toggle_lands_on_the_saved_rows", async () => {
    homePrefsApi.mockResolvedValue({ hidden: ["a", "b"] });
    const m = await load();
    expect(await m.loadHiddenRows()).toEqual(["a", "b"]);
    expect(await m.toggleHomeRow("c")).toEqual(["a", "b", "c"]);
    expect(saveHomePrefsApi).toHaveBeenLastCalledWith({ hidden: ["a", "b", "c"] });
    homePrefsApi.mockResolvedValue({ hidden: ["a", "b", "c"] });
    expect(await m.toggleHomeRow("a")).toEqual(["b", "c"]);
  });

  // The rows hidden before must survive a tap made while they couldn't be read: the setting
  // is synced, so the loss would reach every device.
  it("a_toggle_before_the_saved_rows_are_read_saves_nothing", async () => {
    homePrefsApi.mockRejectedValue(new Error("app didn't answer"));
    const m = await load();
    await expect(m.loadHiddenRows()).rejects.toThrow();
    expect(await m.toggleHomeRow("c")).toBeNull();
    expect(saveHomePrefsApi).not.toHaveBeenCalled();
  });

  it("a_toggle_while_the_first_read_is_running_waits_for_it", async () => {
    let answer!: (v: unknown) => void;
    homePrefsApi.mockReturnValueOnce(new Promise((r) => (answer = r)));
    const m = await load();
    const first = m.loadHiddenRows();
    const toggled = m.toggleHomeRow("c");
    answer({ hidden: ["a"] });
    await first;
    expect(await toggled).toEqual(["a", "c"]);
    expect(saveHomePrefsApi).toHaveBeenCalledWith({ hidden: ["a", "c"] });
  });

  it("unreadable_saved_rows_count_as_none_hidden", async () => {
    homePrefsApi.mockRejectedValue(new SyntaxError("bad json"));
    const m = await load();
    expect(await m.loadHiddenRows()).toEqual([]);
    expect(await m.toggleHomeRow("c")).toEqual(["c"]);
  });

  it("other_home_settings_are_kept", async () => {
    homePrefsApi.mockResolvedValue({ hidden: [], order: ["x"] });
    const m = await load();
    await m.toggleHomeRow("c");
    expect(saveHomePrefsApi).toHaveBeenCalledWith({ hidden: ["c"], order: ["x"] });
  });
});

it("overlapping toggles keep both changes and a later failed read writes nothing", async () => {
  let saved = { hidden: ["a"] };
  homePrefsApi.mockImplementation(async () => saved);
  saveHomePrefsApi.mockImplementation(async (prefs) => { saved = { hidden: prefs.hidden ?? [] }; });
  const m = await load();
  await Promise.all([m.toggleHomeRow("b"), m.toggleHomeRow("c")]);
  expect(saved.hidden).toEqual(["a", "b", "c"]);
  homePrefsApi.mockRejectedValueOnce(new Error("busy"));
  expect(await m.toggleHomeRow("d")).toBeNull();
  expect(saveHomePrefsApi).toHaveBeenCalledTimes(2);
});
