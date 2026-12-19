import { describe, expect, it, vi } from "vitest";
import { switchLanguage } from "./language";

describe("switchLanguage", () => {
  it("a_language_that_cant_be_shown_is_not_saved", async () => {
    const show = vi.fn(async (l: string) => {
      if (l === "pt-BR") throw new Error("chunk failed");
    });
    const save = vi.fn(async () => {});
    await expect(switchLanguage("pt-BR", "en", show, save)).resolves.toBe(false);
    expect(save).not.toHaveBeenCalled();
  });

  it("a_language_that_cant_be_saved_goes_back_on_screen", async () => {
    const shown: string[] = [];
    const show = vi.fn(async (l: string) => {
      shown.push(l);
    });
    const save = vi.fn(async () => {
      throw new Error("disk full");
    });
    await expect(switchLanguage("de", "en", show, save)).resolves.toBe(false);
    expect(shown).toEqual(["de", "en"]);
  });

  it("a_language_shown_and_saved_says_so", async () => {
    const save = vi.fn(async () => {});
    await expect(switchLanguage("fr", "en", async () => {}, save)).resolves.toBe(true);
    expect(save).toHaveBeenCalledWith("fr");
  });
});
