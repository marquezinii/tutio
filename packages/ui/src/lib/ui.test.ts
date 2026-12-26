import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const setting = vi.fn<(key: string) => Promise<string | null>>();
const setSetting = vi.fn<(key: string, value: string) => Promise<void>>(async () => {});
vi.mock("./api", () => ({ api: { setting, setSetting } }));

const { artCandidates, cardBackground, loadUi, saveUi, ui } = await import("./ui.svelte");

describe("ui prefs", () => {
  it("a_change_after_a_failed_read_lands_on_the_saved_prefs", async () => {
    setting
      .mockRejectedValueOnce("command setting_get failed")
      .mockResolvedValueOnce(JSON.stringify({ posterSize: "large", showGenres: false }));
    await loadUi();
    expect(ui.posterSize).toBe("medium");
    await saveUi({ heroAutoplay: false });
    // Read again first: the other saved choices survive the change.
    expect(setSetting).toHaveBeenCalledTimes(1);
    const saved = JSON.parse(setSetting.mock.calls[0][1]);
    expect(saved).toMatchObject({ posterSize: "large", showGenres: false, heroAutoplay: false });
  });

  it("a_failed_save_puts_the_change_back_and_passes_the_error_on", async () => {
    setSetting.mockRejectedValueOnce(new Error("disk full"));
    expect(ui.showTop10).toBe(true);
    await expect(saveUi({ showTop10: false })).rejects.toThrow("disk full");
    expect(ui.showTop10).toBe(true);
  });

  // Two quick choices: the first one failing must not undo the second.
  it("a_failed_save_does_not_undo_a_newer_change", async () => {
    let fail!: (e: Error) => void;
    setSetting.mockImplementationOnce(() => new Promise((_, rej) => (fail = rej)));
    const first = saveUi({ posterSize: "small" });
    await vi.waitFor(() => expect(fail).toBeDefined());
    const second = saveUi({ posterSize: "large" });
    expect(ui.posterSize).toBe("large");
    fail(new Error("offline"));
    await expect(first).resolves.toBe(true); // the second one took it along
    await expect(second).resolves.toBe(true);
    expect(ui.posterSize).toBe("large");
  });

  // Every save writes all the prefs: a later change's save carries an earlier one too. When the
  // earlier save fails and the later one lands, the earlier change is saved: it must stay.
  it("a_failed_save_keeps_a_change_a_later_save_carried", async () => {
    let fail!: (e: Error) => void;
    setSetting.mockImplementationOnce(() => new Promise((_, rej) => (fail = rej)));
    const first = saveUi({ showMyList: false });
    await vi.waitFor(() => expect(fail).toBeDefined());
    const second = saveUi({ showReleases: false });
    fail(new Error("offline"));
    await expect(first).resolves.toBe(true); // the second one took it along
    await expect(second).resolves.toBe(true);
    const saved = JSON.parse(setSetting.mock.calls.at(-1)![1]);
    expect(saved).toMatchObject({ showMyList: false, showReleases: false });
    expect(ui.showMyList).toBe(false);
    expect(ui.showReleases).toBe(false);
  });

  // And when that later save fails too, both go back to what is saved.
  it("when_every_save_fails_all_their_changes_go_back", async () => {
    setSetting.mockRejectedValueOnce(new Error("offline")).mockRejectedValueOnce(new Error("offline"));
    const before = { showContinue: ui.showContinue, localizedArt: ui.localizedArt };
    const first = saveUi({ showContinue: !before.showContinue });
    const second = saveUi({ localizedArt: !before.localizedArt });
    await expect(first).rejects.toThrow("offline");
    await expect(second).rejects.toThrow("offline");
    expect({ showContinue: ui.showContinue, localizedArt: ui.localizedArt }).toEqual(before);
  });

  it("a_save_that_works_says_so", async () => {
    await expect(saveUi({ showGenres: false })).resolves.toBe(true);
    expect(ui.showGenres).toBe(false);
  });
});

describe("hide what I've seen", () => {
  it("is_off_unless_it_was_switched_on", async () => {
    const read = async (saved: string | null) => {
      vi.resetModules();
      setting.mockReset().mockResolvedValue(saved);
      const fresh = await import("./ui.svelte");
      await fresh.loadUi();
      return fresh.ui.hideSeen;
    };
    expect(await read(null)).toBe(false);
    expect(await read(JSON.stringify({ hideSeen: "yes" }))).toBe(false);
    expect(await read(JSON.stringify({ hideSeen: 1 }))).toBe(false);
    expect(await read(JSON.stringify({ hideSeen: true }))).toBe(true);
  });
});

describe("the addresses a picture is tried at", () => {
  const metahub = (size: string) => `https://images.metahub.space/poster/${size}/tt123/img`;
  beforeEach(() => {
    ui.posterSize = "medium";
  });

  it("an_imdb_title_without_a_poster_uses_metahubs", () => {
    expect(artCandidates(null, "tt123")).toEqual([metahub("small"), metahub("medium"), `${metahub("small")}?retry=1`]);
    expect(artCandidates(null, "tmdb:5")).toEqual([]);
  });

  it("a_metahub_poster_has_no_other_to_fall_back_to", () => {
    expect(artCandidates(metahub("small"), "tt123")).toEqual(artCandidates(null, "tt123"));
  });

  // A poster service whose key ran out: every address it gave fails.
  it("another_hosts_poster_ends_in_metahubs_for_an_imdb_title", () => {
    const own = "https://posters.example/tt123.jpg?v=1";
    expect(artCandidates(own, "tt123")).toEqual([own, `${own}&retry=1`, metahub("small")]);
    expect(artCandidates(own, "tmdb:5")).toEqual([own, `${own}&retry=1`]);
    expect(artCandidates(own)).toEqual([own, `${own}&retry=1`]);
  });
});

describe("the background of a small card", () => {
  const medium = "https://images.metahub.space/background/medium/tt123/img";
  const small = "https://images.metahub.space/background/small/tt123/img";
  afterEach(() => vi.unstubAllGlobals());

  it("is_the_small_one_where_it_looks_as_sharp", () => {
    vi.stubGlobal("devicePixelRatio", 1);
    expect(cardBackground(medium, 331)).toBe(small);
    vi.stubGlobal("devicePixelRatio", 2.6);
    expect(cardBackground(medium, 199)).toBe(small);
    vi.stubGlobal("devicePixelRatio", 3);
    expect(cardBackground(medium, 199)).toBe(medium);
    // The large one is there when the small one doesn't load.
    expect(artCandidates(small)).toEqual([small, medium, `${small}?retry=1`]);
  });

  it("is_the_add_ons_own_from_any_other_host", () => {
    const own = "https://art.example/background/medium/tt123.jpg";
    expect(cardBackground(own, 100)).toBe(own);
    expect(cardBackground(null, 100)).toBeNull();
  });
});

describe("ui prefs that can't be read", () => {
  // Nothing is saved over a copy that couldn't be read: the switch goes back and the page
  // hears that nothing was saved.
  it("a_change_while_the_saved_prefs_cant_be_read_is_put_back", async () => {
    vi.resetModules();
    setting.mockReset().mockRejectedValue("command setting_get failed");
    setSetting.mockClear();
    const fresh = await import("./ui.svelte");
    await fresh.loadUi();
    await expect(fresh.saveUi({ heroAutoplay: false })).resolves.toBe(false);
    expect(fresh.ui.heroAutoplay).toBe(true);
    expect(setSetting).not.toHaveBeenCalled();
  });
});
