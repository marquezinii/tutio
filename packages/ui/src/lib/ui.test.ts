import { describe, expect, it, vi } from "vitest";

const setting = vi.fn<(key: string) => Promise<string | null>>();
const setSetting = vi.fn<(key: string, value: string) => Promise<void>>(async () => {});
vi.mock("./api", () => ({ api: { setting, setSetting } }));

const { loadUi, saveUi, ui } = await import("./ui.svelte");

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
