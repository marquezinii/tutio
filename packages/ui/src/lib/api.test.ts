import { beforeEach, describe, expect, it, vi } from "vitest";
import type { CatalogRef } from "./types";

// Outside the desktop app (tests, a plain browser in dev) every call goes to `./mock`: that is
// the seam where the arguments each backend command receives can be read.
const mockInvoke = vi.fn(async (..._args: unknown[]): Promise<unknown> => null);
vi.mock("./mock", () => ({ mockInvoke, seedPreview: vi.fn() }));

const { api, inTauri, AWAY_MS } = await import("./api");
const { cacheClear, cacheSize, cached, listsForKids } = await import("./cache");

const calls = () => mockInvoke.mock.calls.map(([cmd, args]) => [cmd, args]);

beforeEach(() => {
  mockInvoke.mockReset();
  mockInvoke.mockResolvedValue(null);
});

it("tests_run_outside_the_app", () => {
  expect(inTauri).toBe(false);
});

// A backup restores settings as they are in the file.
describe("saved preferences", () => {
  it("a_home_setting_that_is_no_list_of_rows_hides_none", async () => {
    for (const [saved, read] of [
      ["null", {}],
      ["[1]", {}],
      ['{"hidden":5}', {}],
      ['{"hidden":["a",null,3,"b"],"later":1}', { hidden: ["a", "b"], later: 1 }],
      [null, {}],
    ]) {
      mockInvoke.mockResolvedValueOnce(saved);
      expect(await api.homePrefs()).toEqual(read);
    }
  });

  it("a_player_preference_of_the_wrong_type_reads_as_unset", async () => {
    mockInvoke.mockResolvedValueOnce({ audioLangs: ["en"], subLangs: 5, quality: "8k", volume: 80, later: true });
    expect(await api.playerPrefs()).toEqual({ volume: 80, later: true });
  });
});

describe("arguments sent to the backend", () => {
  it("player_switches_are_sent_as_mpv_yes_and_no", async () => {
    await api.playerSet("pause", true);
    await api.playerSet("fullscreen", false);
    await api.playerSet("volume", 55);
    await api.playerSet("sid", "no");
    expect(calls()).toEqual([
      ["player_set", { name: "pause", value: "yes" }],
      ["player_set", { name: "fullscreen", value: "no" }],
      ["player_set", { name: "volume", value: "55" }],
      ["player_set", { name: "sid", value: "no" }],
    ]);
  });

  it("player_commands_are_sent_as_strings", async () => {
    await api.playerCommand("seek", 10, "relative");
    expect(calls()).toEqual([["player_command", { args: ["seek", "10", "relative"] }]]);
  });

  it("source_reports_send_whole_non_negative_milliseconds_and_never_throw", async () => {
    const source = { stream: { url: "https://x/f.mkv" }, addonUrl: "https://a/manifest.json", servers: ["nyx"] } as never;
    const pickedFor = { kind: "movie", id: "tt1" };
    const watched = { episode: false, length: 6000, secs: 300, waits: 0, waited: 0 };
    await api.sourceReport(source, "played", 1234.6, pickedFor);
    await api.sourceReport(source, "failed", -50);
    await api.sourceReport(source, "too_big");
    await api.sourceRan(source, watched);
    expect(calls()).toEqual([
      ["source_report", { source, went: "played", ms: 1235, pickedFor }],
      ["source_report", { source, went: "failed", ms: 0, pickedFor: null }],
      ["source_report", { source, went: "too_big", ms: 0, pickedFor: null }],
      ["source_ran", { source, watched }],
    ]);
    mockInvoke.mockRejectedValue(new Error("store busy"));
    await expect(api.sourceReport(source, "played", 1)).resolves.toBeUndefined();
    await expect(api.sourceRan(source, watched)).resolves.toBeUndefined();
    mockInvoke.mockReset();
  });

  it("missing_optional_values_are_sent_as_null", async () => {
    await api.addToLibrary({ id: "tt1", type: "movie", name: "One" } as never);
    await api.importStremio({ authKey: "k" });
    await api.play({ url: "https://x" } as never);
    await api.catalog({ transportUrl: "https://a/manifest.json", type: "movie", id: "top" } as never);
    expect(calls()).toEqual([
      ["library_add", { metaId: "tt1", metaType: "movie", name: "One", poster: null }],
      ["import_stremio", { email: null, password: null, authKey: "k" }],
      ["play", { request: { stream: { url: "https://x" }, resumeAt: null, kind: null, videoId: null } }],
      ["catalog", { transportUrl: "https://a/manifest.json", kind: "movie", id: "top", skip: 0, genre: null }],
    ]);
  });

  it("sign_in_and_sign_up_carry_the_apps_language", async () => {
    await api.syncSignIn("a@b.c", "pw");
    await api.syncSignUp("a@b.c", "pw");
    await api.syncConfirmSignUp("a@b.c", "123456", "pw");
    await api.syncResetPassword("a@b.c", "123456", "pw");
    await api.syncSignOut("Me");
    await api.syncSignOut("Me", { keep: true });
    expect(calls()).toEqual([
      ["sync_sign_in", { email: "a@b.c", password: "pw", locale: "en" }],
      ["sync_sign_up", { email: "a@b.c", password: "pw", locale: "en" }],
      ["sync_confirm_sign_up", { email: "a@b.c", code: "123456", password: "pw", locale: "en" }],
      ["sync_reset_password", { email: "a@b.c", code: "123456", password: "pw", locale: "en" }],
      ["sync_sign_out", { defaultName: "Me", force: false, keep: false }],
      ["sync_sign_out", { defaultName: "Me", force: false, keep: true }],
    ]);
  });

  it("opening_a_link_or_choosing_where_a_backup_goes_holds_quiet_updates_for_ten_minutes_first", async () => {
    await api.openLink("https://tutio.online");
    await api.exportBackup();
    expect(AWAY_MS).toBe(600_000);
    expect(calls()).toEqual([
      ["update_hold", { ms: 600_000 }],
      ["open_link", { url: "https://tutio.online" }],
      ["update_hold", { ms: 600_000 }],
      ["backup_export", undefined],
    ]);
  });
});

describe("saved preferences", () => {
  it("the_players_come_as_one_object_and_go_out_as_what_changed", async () => {
    mockInvoke.mockResolvedValueOnce({ volume: 40 });
    expect(await api.playerPrefs()).toEqual({ volume: 40 });
    await api.savePlayerPrefs({ volume: 50, subLangs: null });
    expect(mockInvoke).toHaveBeenLastCalledWith("player_prefs_set", { changes: { volume: 50, subLangs: null } });
  });

  it("the_homes_are_saved_as_json", async () => {
    mockInvoke.mockResolvedValueOnce('{"rows":["a"]}').mockResolvedValueOnce("{bad");
    expect(await api.homePrefs()).toEqual({ rows: ["a"] });
    await expect(api.homePrefs()).rejects.toBeInstanceOf(SyntaxError);
  });
});

describe("cached reads", () => {
  it("a_title_page_is_asked_once_within_three_minutes", async () => {
    mockInvoke.mockResolvedValue({ id: "tt9" });
    await api.meta("movie", "tt9");
    await api.meta("movie", "tt9");
    expect(mockInvoke).toHaveBeenCalledTimes(1);
  });

  // The database keeps the lists, and its copy is renewed behind the first answer: holding on to
  // that first answer would show last week's rows for the whole visit.
  it("a_list_is_asked_again_a_couple_of_minutes_later", async () => {
    vi.useFakeTimers();
    try {
      const c = { transportUrl: "https://lists/manifest.json", type: "movie", id: "top" } as never;
      mockInvoke.mockResolvedValueOnce([{ id: "old" }]).mockResolvedValueOnce([{ id: "new" }]);
      await Promise.all([api.catalog(c), api.catalog(c)]);
      expect(mockInvoke).toHaveBeenCalledTimes(1);
      vi.advanceTimersByTime(121_000);
      expect(await api.catalog(c)).toEqual([{ id: "new" }]);
    } finally {
      vi.useRealTimers();
    }
  });

  it("changing_addons_or_importing_forgets_cached_pages", async () => {
    for (const change of [
      () => api.installAddon("https://a"),
      () => api.removeAddon("https://a"),
      () => api.setAddonEnabled("https://a", false),
      () => api.reorderAddons([]),
      () => api.importNuvio(false),
      () => api.importStremio({}),
      () => api.importBackup("{}"),
      () => api.clearCache(),
    ]) {
      await cached("k", 60_000, async () => 1);
      expect(cacheSize()).toBeGreaterThan(0);
      await change();
      expect(cacheSize()).toBe(0);
    }
  });

  it("streams_are_never_asked_outside_the_app", async () => {
    expect(await api.streams("movie", "tt1", () => {})).toBe(0);
    expect(mockInvoke).not.toHaveBeenCalled();
  });
});

it("a colon in an add-on type or title id does not alias another cached page", async () => {
  await api.meta("a:b", "c");
  await api.meta("a", "b:c");
  expect(mockInvoke).toHaveBeenCalledTimes(2);
});

it("an add-on change drops reads that began before it completed", async () => {
  let finish!: () => void;
  mockInvoke.mockReturnValueOnce(new Promise((r) => (finish = () => r(null))));
  const change = api.reorderAddons([]);
  await api.meta("movie", "tt999");
  finish();
  await change;
  await api.meta("movie", "tt999");
  expect(mockInvoke).toHaveBeenCalledTimes(3);
});

it("a kids profile's rows are asked for again within a minute", async () => {
  const row = { transportUrl: "https://a/manifest.json", type: "movie", id: "top" } as CatalogRef;
  vi.useFakeTimers();
  try {
    for (const [kids, asked] of [[false, 1], [true, 2]] as const) {
      cacheClear();
      mockInvoke.mockClear();
      listsForKids(kids);
      await api.catalog(row);
      await api.catalog(row);
      expect(mockInvoke).toHaveBeenCalledTimes(1);
      vi.advanceTimersByTime(60_000);
      await api.catalog(row);
      expect(mockInvoke, String(kids)).toHaveBeenCalledTimes(asked);
    }
  } finally {
    listsForKids(false);
    vi.useRealTimers();
  }
});

it("only a completed sign-out that removes account data drops stored searches and filters", async () => {
  const data = new Map([
    ["tutio.recentSearches.1", "old"],
    ['tutio.recentSearches.["abc",false]', "recent"],
    ["tutio.librarySort", "name"],
    ["another.app", "unrelated"],
  ]);
  const tab = new Map([["tutio.discover", "old"], ['tutio.discover.["abc",true]', "new"]]);
  const storage = (values: Map<string, string>) => ({
    get length() { return values.size; },
    key: (i: number) => [...values.keys()][i],
    removeItem: (key: string) => values.delete(key),
  });
  vi.stubGlobal("localStorage", storage(data));
  vi.stubGlobal("sessionStorage", storage(tab));
  try {
    mockInvoke.mockRejectedValueOnce("sync_unsent").mockResolvedValueOnce(true).mockResolvedValueOnce(false);
    await expect(api.syncSignOut("Me")).rejects.toBe("sync_unsent");
    expect(data.size).toBe(4);
    await api.syncSignOut("Me", { keep: true });
    expect(tab.size).toBe(2);
    expect(data.size).toBe(4);
    await api.syncSignOut("Me");
    expect([...data.keys()]).toEqual(["tutio.librarySort", "another.app"]);
    expect(tab.size).toBe(0);
  } finally {
    vi.unstubAllGlobals();
  }
});
