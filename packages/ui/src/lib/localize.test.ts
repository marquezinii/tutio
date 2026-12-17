import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Localized, LocalizeItem } from "./types";

const localize = vi.fn<(items: LocalizeItem[], locale: string) => Promise<(Localized | null)[]>>();
const localizeAvailable = vi.fn(async () => true);
let current = "pt-BR";
vi.mock("./api", () => ({ api: { localize, localizeAvailable } }));
vi.mock("./i18n/index.svelte", () => ({ locale: () => current }));
vi.mock("./ui.svelte", () => ({ ui: { localizedArt: true } }));

const { loadLocalize, localized, request } = await import("./localize.svelte");
const tick = (ms = 40) => new Promise((r) => setTimeout(r, ms));
const homeAlone = { type: "movie", id: "tt0099785", moviedbId: "771" };

describe("localize", () => {
  beforeEach(async () => {
    localize.mockReset();
    current = "pt-BR";
    await loadLocalize();
  });

  it("asks_once_per_title_in_one_batch_and_lays_the_answer_over", async () => {
    localize.mockResolvedValueOnce([{ name: "Esqueceram de Mim" }, {}]);
    const other = { type: "series", id: "tt1" };
    expect(localized(homeAlone)).toBeUndefined();
    request(homeAlone, other, homeAlone);
    request(homeAlone);
    await tick();
    expect(localize).toHaveBeenCalledTimes(1);
    expect(localize.mock.calls[0][0]).toEqual([
      { kind: "movie", id: "tt0099785", tmdbId: "771" },
      { kind: "series", id: "tt1", tmdbId: null },
    ]);
    expect(localize.mock.calls[0][1]).toBe("pt-BR");
    expect(localized(homeAlone)?.name).toBe("Esqueceram de Mim");
    // Nothing official in the language: the add-on's data, and no second ask.
    expect(localized(other)).toBeNull();
    request(other);
    await tick();
    expect(localize).toHaveBeenCalledTimes(1);
  });

  it("titles_it_cant_look_up_are_never_asked", async () => {
    const kitsu = { type: "series", id: "kitsu:1" };
    const channel = { type: "channel", id: "tt5" };
    expect(localized(kitsu)).toBeNull();
    expect(localized(channel)).toBeNull();
    request(kitsu, channel);
    await tick();
    expect(localize).not.toHaveBeenCalled();
  });

  it("english_needs_nothing", async () => {
    current = "en";
    expect(localized({ type: "movie", id: "tt42" })).toBeNull();
    request({ type: "movie", id: "tt42" });
    await tick();
    expect(localize).not.toHaveBeenCalled();
  });

  it("a_failed_call_shows_the_original_instead_of_waiting", async () => {
    localize.mockRejectedValueOnce(new Error("offline"));
    const t = { type: "movie", id: "tt77" };
    request(t);
    await tick();
    expect(localized(t)).toBeNull();
  });

  it("each_language_has_its_own_answers", async () => {
    localize.mockResolvedValueOnce([{ name: "Solo en casa" }]);
    current = "es";
    request(homeAlone);
    await tick();
    expect(localized(homeAlone)?.name).toBe("Solo en casa");
    current = "pt-BR";
    expect(localized(homeAlone)?.name).toBe("Esqueceram de Mim");
  });
});
