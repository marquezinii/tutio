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
});
