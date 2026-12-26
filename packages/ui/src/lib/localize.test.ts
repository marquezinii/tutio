import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Localized, LocalizeItem } from "./types";

const localize = vi.fn<(items: LocalizeItem[], locale: string) => Promise<(Localized | null)[]>>();
const localizeAvailable = vi.fn(async () => true);
let current = "pt-BR";
vi.mock("./api", () => ({ api: { localize, localizeAvailable } }));
vi.mock("./i18n/index.svelte", () => ({ locale: () => current }));
vi.mock("./ui.svelte", () => ({ ui: { localizedArt: true } }));

const { loadLocalize, localized, request, RETRY_MS } = await import("./localize.svelte");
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

  it("a_title_that_couldnt_be_asked_is_asked_again_later", async () => {
    // null from the backend = "couldn't ask now" (offline, TMDB resting), not "nothing official".
    localize.mockResolvedValueOnce([null]).mockResolvedValueOnce([{ name: "Coração Valente" }]);
    const t = { type: "movie", id: "tt0112573" };
    vi.useFakeTimers({ toFake: ["Date"] });
    try {
      request(t);
      await tick();
      expect(localized(t)).toBeNull();
      request(t);
      await tick();
      expect(localize).toHaveBeenCalledTimes(1);
      vi.setSystemTime(Date.now() + RETRY_MS);
      request(t);
      await tick();
      expect(localize).toHaveBeenCalledTimes(2);
      expect(localized(t)?.name).toBe("Coração Valente");
      // Answered: never asked again.
      vi.setSystemTime(Date.now() + RETRY_MS);
      request(t);
      await tick();
      expect(localize).toHaveBeenCalledTimes(2);
    } finally {
      vi.useRealTimers();
    }
  });

  it("a_failed_call_is_asked_again_later_too", async () => {
    localize.mockRejectedValueOnce(new Error("offline")).mockResolvedValueOnce([{ name: "Ok" }]);
    const t = { type: "movie", id: "tt0000088" };
    vi.useFakeTimers({ toFake: ["Date"] });
    try {
      request(t);
      await tick();
      expect(localized(t)).toBeNull();
      vi.setSystemTime(Date.now() + RETRY_MS);
      request(t);
      await tick();
      expect(localized(t)?.name).toBe("Ok");
    } finally {
      vi.useRealTimers();
    }
  });
});

it("a language change while gathering keeps each batch in its original language", async () => {
  const item = { type: "movie", id: "tt500" };
  localize.mockReset().mockImplementation(async (_, lang) => [{ name: lang }]);
  current = "pt-BR";
  request(item);
  current = "es";
  request(item);
  await vi.waitFor(() => expect(localize).toHaveBeenCalledTimes(2));
  expect(localized(item)?.name).toBe("es");
  current = "pt-BR";
  expect(localized(item)?.name).toBe("pt-BR");
});

it("a title asked for again outlives newer ones nobody asked about since", async () => {
  localize.mockReset().mockImplementation(async (items: unknown[]) => items.map(() => ({ name: "x" })));
  const title = (n: number) => ({ type: "movie", id: `tt9${n}` });
  const flushed = (n: number) => vi.waitFor(() => expect(localized(title(n))?.name).toBe("x"));
  request(...Array.from({ length: 2000 }, (_, i) => title(i)));
  await flushed(1999);
  request(title(0));
  request(title(2000));
  await flushed(2000);
  expect(localized(title(0))?.name).toBe("x");
  expect(localized(title(1))).toBeUndefined();
});

it("the first cards don't wait for the last ones", async () => {
  // The backend answers a call when all of its titles are done, six at a time for the whole app.
  const calls: { items: LocalizeItem[]; answer: () => void }[] = [];
  localize.mockReset().mockImplementation(
    (items) => new Promise((r) => calls.push({ items, answer: () => r(items.map((i) => ({ name: `Título ${i.id}` }))) })),
  );
  const row = Array.from({ length: 14 }, (_, i) => ({ type: "movie", id: `tt77${i}` }));
  request(...row);
  await tick();
  expect(calls.map((c) => c.items.length)).toEqual([6, 6, 2]);
  calls[0].answer();
  await tick(0);
  expect(row.map((t) => localized(t)?.name !== undefined)).toEqual(row.map((_, i) => i < 6));
  for (const c of calls) c.answer();
  await tick(0);
  expect(row.every((t) => localized(t)?.name)).toBe(true);
});

it("a title opened meanwhile doesn't wait for a wall of cards", async () => {
  const calls: { ids: string[]; answer: () => void }[] = [];
  localize.mockReset().mockImplementation(
    (items) =>
      new Promise((r) => calls.push({ ids: items.map((i) => i.id), answer: () => r(items.map((i) => ({ name: i.id }))) })),
  );
  const wall = Array.from({ length: 60 }, (_, i) => ({ type: "movie", id: `tt66${i}` }));
  request(...wall);
  await tick();
  // The rest waits here: in the backend's line, whatever else a page asks TMDB would come after it.
  expect(calls).toHaveLength(3);
  const opened = { type: "movie", id: "tt6700" };
  request(opened);
  request(wall[59]);
  await tick();
  expect(calls).toHaveLength(3);
  calls[1].answer();
  await tick(0);
  expect(calls[3].ids).toEqual([opened.id]);
  for (let i = 0; i < calls.length; i++) {
    calls[i].answer();
    await tick(0);
  }
  // All of them in the end, each once.
  expect(calls.flatMap((c) => c.ids).sort()).toEqual([...wall, opened].map((t) => t.id).sort());
  expect([...wall, opened].every((t) => localized(t)?.name === t.id)).toBe(true);
});

it("requests in flight are shared until the answer arrives", async () => {
  const item = { type: "movie", id: "tt501" };
  let finish!: () => void;
  localize.mockReset().mockReturnValueOnce(new Promise((r) => (finish = () => r([{ name: "One" }]))));
  request(item);
  await tick();
  request(item);
  await tick();
  finish();
  await tick();
  expect(localize).toHaveBeenCalledTimes(1);
  expect(localized(item)?.name).toBe("One");
});
