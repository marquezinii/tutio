import { beforeEach, describe, expect, it, vi } from "vitest";

// The stand-in for the Rust side follows its rules (tutio-core store/household.rs, store/pin.rs,
// sync/account.rs): a screen that works over it only because it is kinder would fail in the app.

type Mock = typeof import("./mock");
let mock: Mock;
const call: Mock["mockInvoke"] = (cmd, ...args) => mock.mockInvoke(cmd, ...args);

const FELIPE = 1; // the main profile
const ANA = 2;
const CLARISSA = 3; // PIN 1234
const NILSON = 4;
const BIA = 5; // a kids profile

const film = { metaId: "tt1", metaType: "movie", name: "One", poster: null };
const use = (id: number, pin: string | null = null, grownUp = false) => call("profile_switch", { id, pin, grownUp });
const names = async () => (await call("profiles_list")).profiles.map((p) => p.name);
const signIn = () => call("sync_sign_in", { email: "ana@example.com", password: "a long password", locale: null });

beforeEach(async () => {
  vi.resetModules();
  mock = await import("./mock");
});

describe("profiles", () => {
  it("each_one_has_its_own_library_lists_and_history", async () => {
    await call("library_add", film);
    await call("list_create", { name: "Weekend" });
    await call("watched_set", { items: [{ itemId: "tt1", metaId: "tt1", metaType: "movie", name: "One" }], seen: true });
    await use(ANA);
    expect(await call("library_list")).toEqual([]);
    expect(await call("lists_list")).toEqual([]);
    expect(await call("watched_for", { metaId: "tt1" })).toEqual([]);
    await use(FELIPE);
    expect(await call("library_list")).toHaveLength(1);
    expect(await call("lists_list")).toHaveLength(1);
  });

  it("a_place_goes_to_whoever_was_watching", async () => {
    const at = { videoId: "tt1", metaId: "tt1", metaType: "movie", name: "One", positionSecs: 60, durationSecs: 600, updatedAt: 0 };
    await use(ANA);
    await call("progress_save", { progress: at, profile: "a" });
    await call("progress_save", { progress: { ...at, videoId: "tt2" }, profile: "gone" });
    expect(await call("continue_watching")).toEqual([]);
    await use(FELIPE);
    expect((await call("continue_watching")).map((p) => p.videoId)).toEqual(["tt1"]);
  });

  it("who_edits_and_deletes_whom", async () => {
    await expect(call("profile_delete", { id: FELIPE })).rejects.toThrow("main_profile");
    await use(ANA);
    await expect(call("profile_update", { id: FELIPE, name: "X", color: "#fff", avatar: null })).rejects.toThrow("main_only");
    await call("profile_update", { id: NILSON, name: "Nil", color: "#fff", avatar: null });
    // The family lock is the account's: it holds only signed in.
    await signIn();
    mock.lockFamily(true);
    await expect(call("profile_delete", { id: NILSON })).rejects.toThrow("main_only");
    await call("profile_delete", { id: ANA });
    expect((await call("profiles_list")).active).toBe(FELIPE);
    expect(await names()).not.toContain("Ana");
    await use(BIA);
    await expect(call("profile_delete", { id: BIA })).rejects.toThrow("kids_profile");
    await expect(call("profile_update", { id: BIA, name: "X", color: "#fff", avatar: null })).rejects.toThrow("kids_profile");
  });

  it("names_and_how_many", async () => {
    const add = (name: string) => call("profile_create", { name, color: "#fff", avatar: null });
    await expect(add("  ")).rejects.toThrow("profile_name_empty");
    expect((await add("  Six ")).name).toBe("Six");
    const [seven] = await Promise.all([add("Seven"), add("Eight")]);
    await expect(add("Nine")).rejects.toThrow("profile_limit");
    expect(new Set((await call("profiles_list")).profiles.map((p) => p.id)).size).toBe(8);
    await call("profile_delete", { id: seven.id });
    await add("Nine");
  });

  it("only_one_that_exists_is_used_and_a_child_needs_the_main_profiles_pin_to_leave", async () => {
    await expect(use(99)).rejects.toThrow("profile not found");
    await expect(use(CLARISSA)).rejects.toThrow("pin_required");
    await expect(use(CLARISSA, "0000")).rejects.toThrow("pin_wrong");
    await use(CLARISSA, "1234");
    await use(BIA);
    await expect(use(ANA)).rejects.toThrow("grown_up_required");
    await use(ANA, null, true); // no PIN to ask while the main profile has none: a grown-up will do
    mock.changeProfiles([{ id: FELIPE, locked: true }]);
    await use(BIA);
    await expect(use(ANA)).rejects.toThrow("pin_required");
    await use(ANA, "1234");
  });
});

describe("the account", () => {
  it("signing_out_leaves_one_new_profile_and_nothing_else", async () => {
    await signIn();
    await call("library_add", film);
    expect(await call("sync_sign_out", { defaultName: "Eu", force: null, keep: null })).toBe(false);
    expect(await call("profiles_list")).toMatchObject({ active: 1, profiles: [{ id: 1, name: "Eu" }] });
    expect(await call("library_list")).toEqual([]);
    expect((await call("sync_status")).email).toBe(null);
  });

  it("keeping_everything_only_leaves_the_account_and_its_pins", async () => {
    await signIn();
    await call("library_add", film);
    expect(await call("sync_sign_out", { defaultName: "Eu", force: null, keep: true })).toBe(true);
    expect(await names()).toHaveLength(5);
    expect(await call("library_list")).toHaveLength(1);
  });
});

describe("a backup", () => {
  it("goes_out_and_comes_back_adding_to_what_is_there", async () => {
    await call("library_add", film);
    await call("setting_set", { key: "language", value: "pt-BR" });
    await call("backup_export");
    const json = mock.lastBackup();
    vi.resetModules();
    mock = await import("./mock");
    await call("library_add", { ...film, metaId: "tt2" });
    await call("profile_delete", { id: ANA });
    const report = await call("backup_import", { json });
    expect(report.profiles.map((p) => [p.name, p.library])).toContainEqual(["Felipe", 1]);
    expect((await call("library_list")).map((i) => i.metaId).sort()).toEqual(["tt1", "tt2"]);
    expect(await names()).toEqual(["Felipe", "Clarissa", "Nilson", "Bia", "Ana"]);
    expect(await call("setting_get", { key: "language" })).toBe("pt-BR");
  });

  it("carries_each_persons_preferences", async () => {
    await use(ANA);
    await call("player_prefs_set", { changes: { subBold: true, volume: 70 } });
    await use(FELIPE);
    await call("backup_export");
    const json = mock.lastBackup();
    vi.resetModules();
    mock = await import("./mock");
    await call("backup_import", { json });
    expect(await call("player_prefs_get")).toEqual({ volume: 70 });
    await use(ANA);
    expect(await call("player_prefs_get")).toEqual({ volume: 70, subBold: true });
  });

  it("is_a_file_tutio_wrote_and_not_a_childs_to_restore", async () => {
    await expect(call("backup_import", { json: "{}" })).rejects.toThrow("backup_wrong_format");
    await expect(call("backup_import", { json: "nonsense" })).rejects.toThrow("backup_invalid");
    await use(BIA);
    await expect(call("backup_import", { json: "{}" })).rejects.toThrow("kids_profile");
  });
});

// R-SET-6, as crates/tutio-core/src/store/prefs.rs does it.
describe("a person's preferences", () => {
  it("follow_the_profile_and_the_devices_stay", async () => {
    await call("player_prefs_set", { changes: { subLangs: "spa,eng", volume: 40 } });
    await use(ANA);
    expect(await call("player_prefs_get")).toEqual({ volume: 40 });
    await use(FELIPE);
    expect(await call("player_prefs_get")).toEqual({ volume: 40, subLangs: "spa,eng" });
    await call("player_prefs_set", { changes: { subLangs: null } });
    expect(await call("player_prefs_get")).toEqual({ volume: 40 });
  });

  it("the_language_is_each_ones_and_a_new_profile_starts_with_its_makers", async () => {
    await call("setting_set", { key: "language", value: "en" });
    await call("language_set", { language: "fr" });
    const made = await call("profile_create", { name: "Rui", color: "#fff", avatar: null });
    await use(ANA);
    expect(await call("language_get")).toBe("en");
    await use(made.id);
    expect(await call("language_get")).toBe("fr");
  });

  it("a_kids_profile_keeps_its_language", async () => {
    await call("setting_set", { key: "language", value: "en" });
    await use(BIA);
    await expect(call("language_set", { language: "fr" })).rejects.toThrow("kids_profile");
    await expect(call("setting_set", { key: "account.prefs.e", value: "{}" })).rejects.toThrow("not_allowed");
  });
});
