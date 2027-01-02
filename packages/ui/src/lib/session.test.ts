import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Profile } from "./types";

const profiles = vi.fn();
const switchProfileApi = vi.fn();
const addonsAccess = vi.fn();
vi.mock("./api", () => ({ api: { profiles, switchProfile: switchProfileApi, addonsAccess } }));

const stored = new Map<string, string>();
vi.stubGlobal("sessionStorage", {
  getItem: (k: string) => stored.get(k) ?? null,
  setItem: (k: string, v: string) => void stored.set(k, v),
  removeItem: (k: string) => void stored.delete(k),
});

const { session, loadProfiles, switchProfile, askWhoIsWatching, activeProfile, gateNeeded, mayGoBack, pageWaits } =
  await import("./session.svelte");
const { pinPrompt, answerPin } = await import("./pin.svelte");
const tick = () => new Promise((r) => setTimeout(r, 0));

const profile = (id: number, avatar: string | null, uid = `uid-${id}`): Profile =>
  ({ id, uid, name: `P${id}`, color: "#000", avatar, position: id }) as Profile;

beforeEach(() => {
  vi.clearAllMocks();
  addonsAccess.mockRejectedValue(new Error("no answer"));
  stored.clear();
  session.profiles = [];
  session.active = 1;
  session.ready = false;
  session.chosen = false;
});

describe("loadProfiles", () => {
  it("gives_every_profile_an_avatar_and_takes_the_active_one", async () => {
    profiles.mockResolvedValue({ profiles: [profile(1, "a07"), profile(2, null, "abc")], active: 2 });
    await loadProfiles();
    expect(session.profiles.map((p) => p.avatar)).toEqual(["a07", "a06"]);
    expect(session.active).toBe(2);
    expect(activeProfile()?.name).toBe("P2");
    expect(session.ready).toBe(true);
    // Two people: "who's watching?" is still to be asked.
    expect(session.chosen).toBe(false);
    expect(stored.get("tutio.profileChosen")).toBeUndefined();
  });

  it("a_lone_profile_counts_as_chosen", async () => {
    profiles.mockResolvedValue({ profiles: [profile(1, null)], active: 1 });
    await loadProfiles();
    expect(session.chosen).toBe(true);
    expect(stored.get("tutio.profileChosen")).toBe("uid-1");
  });

  it("another_profile_in_use_than_the_one_chosen_asks_again", async () => {
    // Signing in replaced the device's own profile, or the one in use was deleted: the backend
    // goes on as the first one, whose PIN nobody was asked (R-PROF-9).
    profiles.mockResolvedValue({ profiles: [profile(1, null)], active: 1 });
    await loadProfiles();
    profiles.mockResolvedValue({ profiles: [{ ...profile(2, null), locked: true }, profile(3, null)], active: 2 });
    await loadProfiles();
    expect(session.chosen).toBe(false);
    expect(stored.has("tutio.profileChosen")).toBe(false);
  });

  it("a_locked_profile_left_alone_is_still_asked_for", async () => {
    const main = { ...profile(1, null), locked: true };
    // The teenager deleted their own profile: only the main one is left.
    session.chosen = true;
    stored.set("tutio.profileChosen", "uid-2");
    profiles.mockResolvedValue({ profiles: [main], active: 1 });
    await loadProfiles();
    expect(session.chosen).toBe(false);
    expect(gateNeeded()).toBe(true);
    // Its PIN typed: open, and it stays so when the list is read again.
    switchProfileApi.mockResolvedValue(undefined);
    const done = switchProfile(1);
    await tick();
    answerPin("1234");
    expect(await done).toBe(true);
    await loadProfiles();
    expect(gateNeeded()).toBe(false);
  });

  it("a_second_profile_doesnt_ask_who_is_watching_mid_session", async () => {
    profiles.mockResolvedValue({ profiles: [profile(1, null)], active: 1 });
    await loadProfiles();
    profiles.mockResolvedValue({ profiles: [profile(1, null), profile(2, null)], active: 1 });
    await loadProfiles();
    expect(session.chosen).toBe(true);
  });

  it("a_page_opened_again_keeps_the_choice_only_for_the_same_profile", async () => {
    session.chosen = true;
    stored.set("tutio.profileChosen", "uid-2");
    profiles.mockResolvedValue({ profiles: [profile(1, null), profile(2, null)], active: 2 });
    await loadProfiles();
    expect(session.chosen).toBe(true);
    // Another tab went on as someone else meanwhile.
    profiles.mockResolvedValue({ profiles: [profile(1, null), profile(2, null)], active: 1 });
    await loadProfiles();
    expect(session.chosen).toBe(false);
  });

  it("a_profile_without_uid_draws_from_its_id", async () => {
    profiles.mockResolvedValue({ profiles: [profile(7, null, "")], active: 7 });
    await loadProfiles();
    // "7" draws another picture than an empty uid would ("a38").
    expect(session.profiles[0].avatar).toBe("a07");
  });

  it("the_app_is_never_left_blank_when_profiles_cannot_be_read", async () => {
    profiles.mockRejectedValue(new Error("store busy"));
    await expect(loadProfiles()).rejects.toThrow("store busy");
    expect(session.ready).toBe(true);
    expect(session.active).toBe(1);
  });
});

describe("switchProfile", () => {
  it("switches_and_marks_the_choice", async () => {
    session.profiles = [profile(1, null), profile(3, null)];
    switchProfileApi.mockResolvedValue(undefined);
    await switchProfile(3);
    expect(switchProfileApi).toHaveBeenCalledWith(3, null, false);
    expect(session.active).toBe(3);
    expect(session.chosen).toBe(true);
    expect(stored.get("tutio.profileChosen")).toBe("uid-3");
  });

  it("a_failed_switch_reloads_the_list_rethrows_and_keeps_the_current_profile", async () => {
    session.active = 1;
    switchProfileApi.mockRejectedValue(new Error("profile gone"));
    profiles.mockResolvedValue({ profiles: [profile(1, null), profile(2, null)], active: 1 });
    await expect(switchProfile(9)).rejects.toThrow("profile gone");
    expect(profiles).toHaveBeenCalledTimes(1);
    expect(session.active).toBe(1);
    expect(session.chosen).toBe(false);
  });

  it("the_original_error_wins_even_when_the_reload_fails_too", async () => {
    switchProfileApi.mockRejectedValue(new Error("profile gone"));
    profiles.mockRejectedValue(new Error("offline"));
    await expect(switchProfile(9)).rejects.toThrow("profile gone");
  });
});

describe("a locked profile", () => {
  it("asks_the_pin_again_after_a_wrong_one_and_switches_with_the_right_one", async () => {
    session.profiles = [profile(1, null), { ...profile(2, null), locked: true }];
    switchProfileApi.mockImplementation(async (_id: number, pin: string | null) => {
      if (pin !== "2468") throw new Error(pin ? "pin_wrong" : "pin_required");
    });
    const done = switchProfile(2);
    await tick();
    expect(pinPrompt.profile?.id).toBe(2);
    expect(pinPrompt.note).toEqual({ kind: "required" });
    answerPin("1111");
    await tick();
    expect(pinPrompt.note).toEqual({ kind: "wrong" });
    answerPin("2468");
    expect(await done).toBe(true);
    expect(session.active).toBe(2);
    expect(pinPrompt.profile).toBeNull();
  });

  it("a_pin_set_meanwhile_on_the_web_page_is_asked_too", async () => {
    session.profiles = [profile(1, null), profile(2, null)];
    switchProfileApi.mockRejectedValueOnce(new Error("pin_required")).mockResolvedValueOnce(undefined);
    const done = switchProfile(2);
    await tick();
    expect(pinPrompt.profile?.id).toBe(2);
    answerPin("1234");
    expect(await done).toBe(true);
    expect(switchProfileApi).toHaveBeenLastCalledWith(2, "1234", false);
  });

  it("leaving_a_kids_profile_asks_a_grown_ups_pin", async () => {
    session.active = 1;
    session.profiles = [{ ...profile(1, null), kids: true }, profile(2, null), { ...profile(3, null), locked: true }];
    switchProfileApi.mockRejectedValueOnce(new Error("pin_required")).mockResolvedValueOnce(undefined);
    const done = switchProfile(2);
    await tick();
    expect(pinPrompt.profile?.id).toBe(2);
    expect(pinPrompt.grownUp).toBe(true);
    answerPin("1234");
    expect(await done).toBe(true);
    // A locked profile asks its own PIN, from anywhere.
    session.active = 1;
    switchProfileApi.mockResolvedValueOnce(undefined);
    const own = switchProfile(3);
    await tick();
    expect(pinPrompt.grownUp).toBe(false);
    answerPin("1111");
    expect(await own).toBe(true);
  });

  it("whose_pin_a_child_needs_is_on_the_prompt", async () => {
    const [bia, ana] = [{ ...profile(2, null), kids: true }, profile(3, null)];
    session.active = 2;
    session.profiles = [{ ...profile(1, null), locked: true }, bia, ana];
    addonsAccess.mockResolvedValue({ mainId: 1 });
    switchProfileApi.mockRejectedValue(new Error("pin_required"));
    const done = switchProfile(3);
    await tick();
    expect(pinPrompt.profile?.id).toBe(1);
    expect(pinPrompt.grownUp).toBe(true);
    answerPin(null);
    expect(await done).toBe(false);
    // The list has no PIN for the main profile: the one asked was just set on Ana's.
    session.profiles = [profile(1, null), bia, ana];
    const again = switchProfile(3);
    await tick();
    expect(pinPrompt.profile?.id).toBe(3);
    answerPin(null);
    await again;
  });

  // No PIN to ask: a grown-up is asked for all the same, and a PIN set meanwhile after that.
  it("a_child_leaves_with_a_grown_up_when_there_is_no_pin", async () => {
    session.active = 2;
    session.profiles = [profile(1, null), { ...profile(2, null), kids: true }, profile(3, null)];
    addonsAccess.mockResolvedValue({ mainId: 1 });
    switchProfileApi.mockReset().mockRejectedValueOnce(new Error("grown_up_required")).mockRejectedValueOnce(new Error("pin_required")).mockResolvedValueOnce(undefined);
    const done = switchProfile(3);
    await tick();
    expect(pinPrompt).toMatchObject({ note: { kind: "grownUp" }, profile: { id: 3 } });
    answerPin("4729");
    await tick();
    expect(switchProfileApi).toHaveBeenLastCalledWith(3, null, true);
    expect(pinPrompt.note).toEqual({ kind: "required" });
    answerPin("1234");
    expect(await done).toBe(true);
    expect(switchProfileApi).toHaveBeenLastCalledWith(3, "1234", true);
  });

  it("giving_up_keeps_the_current_profile", async () => {
    session.active = 1;
    session.profiles = [profile(1, null), { ...profile(2, null), locked: true }];
    const done = switchProfile(2);
    await tick();
    answerPin(null);
    expect(await done).toBe(false);
    expect(switchProfileApi).not.toHaveBeenCalled();
    expect(session.active).toBe(1);
    expect(session.chosen).toBe(false);
  });
});

it("asking_who_is_watching_forgets_the_choice", () => {
  session.chosen = true;
  stored.set("tutio.profileChosen", "uid-1");
  askWhoIsWatching();
  expect(session.chosen).toBe(false);
  expect(session.next).toBe("/");
  expect(stored.has("tutio.profileChosen")).toBe(false);
  // The first-launch guide goes on to Add-ons once someone is chosen.
  askWhoIsWatching("/addons");
  expect(session.next).toBe("/addons");
});

// R-PROF-4: a question opened by hand can be dropped, and only by whoever's page is under it.
it("who_opened_the_question_by_hand_may_go_back_while_the_profile_is_still_theirs", async () => {
  const both = [profile(1, null), profile(2, null)];
  profiles.mockResolvedValue({ profiles: both, active: 1 });
  await loadProfiles();
  askWhoIsWatching();
  expect([pageWaits(), mayGoBack()]).toEqual([false, false]);
  askWhoIsWatching(null);
  expect([pageWaits(), mayGoBack()]).toEqual([true, false]);
  askWhoIsWatching(null, true);
  expect([pageWaits(), mayGoBack()]).toEqual([true, true]);
  // Another device deleted that profile: the backend goes on as one nobody chose.
  profiles.mockResolvedValue({ profiles: [both[1], profile(3, null)], active: 2 });
  await loadProfiles();
  expect([pageWaits(), mayGoBack()]).toEqual([false, false]);
  switchProfileApi.mockResolvedValue(undefined);
  await switchProfile(2);
  expect(pageWaits()).toBe(false);
});

// Titles whose rating didn't come in time are missing from a kids profile's lists "that time"
// (R-PROF-10): kept as long as everybody's, they would stay missing.
it("a kids profile's lists are asked for again soon, everybody else's are kept", async () => {
  const { cached, listMs } = await import("./cache");
  const QUARTER = 15 * 60_000;
  const list = vi.fn(async () => ["what is known so far"]);
  const read = () => cached("row", listMs(QUARTER), list);
  vi.useFakeTimers();
  try {
    const both = [profile(1, null), { ...profile(2, null), kids: true }];
    profiles.mockResolvedValue({ profiles: both, active: 2 });
    await loadProfiles();
    await read();
    await read();
    expect(list).toHaveBeenCalledTimes(1);
    vi.advanceTimersByTime(60_000);
    await read();
    expect(list).toHaveBeenCalledTimes(2);

    switchProfileApi.mockResolvedValue(undefined);
    await switchProfile(1);
    await read();
    vi.advanceTimersByTime(QUARTER - 1);
    await read();
    expect(list).toHaveBeenCalledTimes(3);
    // The mark can also come with a sync.
    both[0] = profile(3, null);
    profiles.mockResolvedValue({ profiles: both, active: 2 });
    await loadProfiles();
    expect(listMs(QUARTER)).toBeLessThanOrEqual(60_000);
  } finally {
    vi.useRealTimers();
  }
});

describe("viewer identity", () => {
  it("distinguishes a reused row and kids filtering but keeps a renamed profile", async () => {
    const { viewer, viewerStorageKey } = await import("./session.svelte");
    expect(viewerStorageKey("recentSearches")).toBeNull();
    const key = () => [viewer(), viewerStorageKey("recentSearches")];
    session.profiles = [profile(1, null, "first")];
    const original = key();
    session.profiles[0].name = "Renamed";
    expect(key()).toEqual(original);
    session.profiles[0].kids = true;
    expect(viewer()).not.toBe(original[0]);
    expect(viewerStorageKey("recentSearches")).not.toBe(original[1]);
    session.profiles = [profile(1, null, "second")];
    expect(viewer()).not.toBe(original[0]);
    expect(viewerStorageKey("recentSearches")).not.toBe(original[1]);
  });

  it("an old profile list cannot undo a newer sync or a successful choice", async () => {
    const list = [profile(1, null), profile(2, null)];
    let finish!: () => void;
    const delay = () => new Promise((resolve) => (finish = () => resolve({ profiles: list, active: 1 })));
    profiles.mockImplementationOnce(delay).mockResolvedValueOnce({ profiles: list, active: 2 });
    const first = loadProfiles();
    await loadProfiles();
    finish();
    await first;
    expect(session.active).toBe(2);
    const renamed = [profile(1, null), { ...profile(2, null), name: "Renamed" }];
    profiles.mockImplementationOnce(delay).mockResolvedValueOnce({ profiles: renamed, active: 2 });
    const beforeSwitch = loadProfiles();
    switchProfileApi.mockResolvedValue(undefined);
    await switchProfile(2);
    finish();
    await beforeSwitch;
    expect(session.active).toBe(2);
    // What it was asked for still comes: the list is read again after the switch.
    expect(activeProfile()?.name).toBe("Renamed");
    expect(gateNeeded()).toBe(false);
  });

  it("a denied write keeps the choice in this page only for its owner", async () => {
    const list = [profile(1, null), profile(2, null)];
    session.profiles = list;
    switchProfileApi.mockResolvedValue(undefined);
    const blocked = vi.spyOn(sessionStorage, "setItem").mockImplementation(() => { throw new Error("full"); });
    try {
      await switchProfile(2);
      profiles.mockResolvedValueOnce({ profiles: list, active: 2 }).mockResolvedValueOnce({ profiles: list, active: 1 });
      await loadProfiles();
      expect(gateNeeded()).toBe(false);
      await loadProfiles();
      expect(gateNeeded()).toBe(true);
    } finally {
      blocked.mockRestore();
    }
  });
});
