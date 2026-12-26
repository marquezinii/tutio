import { beforeEach, describe, expect, it, vi } from "vitest";
import type { CatalogRef, MetaPreview } from "./types";

const board = vi.fn<() => Promise<CatalogRef[]>>();
const catalog = vi.fn<(c: CatalogRef) => Promise<MetaPreview[]>>();
vi.mock("./api", () => ({ api: { board, catalog } }));

const { loadTrending } = await import("./trending");
const { cacheClear, listsForKids } = await import("./cache");

const movies = { transportUrl: "https://a/manifest.json", type: "movie", id: "top" } as CatalogRef;
const series = { transportUrl: "https://a/manifest.json", type: "series", id: "top" } as CatalogRef;
const title = (id: string): MetaPreview => ({ id, type: "movie", name: id, genres: [] });

beforeEach(() => {
  cacheClear();
  board.mockReset();
  catalog.mockReset();
});

describe("popular on search", () => {
  it("reads_the_first_movie_catalog_once", async () => {
    board.mockResolvedValue([series, movies]);
    catalog.mockResolvedValue([title("a"), title("a"), title("b")]);
    expect((await loadTrending()).map((m) => m.id)).toEqual(["a", "b"]);
    await loadTrending();
    expect(board).toHaveBeenCalledTimes(1);
    expect(catalog).toHaveBeenCalledWith(movies);
  });

  // An add-on switched off, removed or imported, or the cache cleared: its titles go too.
  it("is_read_again_after_the_cache_is_cleared", async () => {
    board.mockResolvedValue([movies]);
    catalog.mockResolvedValueOnce([title("old")]).mockResolvedValueOnce([title("new")]);
    expect((await loadTrending()).map((m) => m.id)).toEqual(["old"]);
    cacheClear();
    expect((await loadTrending()).map((m) => m.id)).toEqual(["new"]);
    expect(board).toHaveBeenCalledTimes(2);
  });

  // The titles of a kids profile whose rating wasn't known yet are missing from it.
  it("a kids profile's is read again within a minute", async () => {
    board.mockResolvedValue([movies]);
    catalog.mockResolvedValueOnce([title("a")]).mockResolvedValueOnce([title("a"), title("b")]);
    vi.useFakeTimers();
    listsForKids(true);
    try {
      expect(await loadTrending()).toHaveLength(1);
      vi.advanceTimersByTime(60_000);
      expect(await loadTrending()).toHaveLength(2);
    } finally {
      listsForKids(false);
      vi.useRealTimers();
    }
  });

  // The first answer may be last week's copy: the fresh one behind it shows on the next look.
  it("is_read_again_a_couple_of_minutes_later", async () => {
    vi.useFakeTimers();
    try {
      board.mockResolvedValue([movies]);
      catalog.mockResolvedValueOnce([title("old")]).mockResolvedValueOnce([title("new")]);
      await loadTrending();
      vi.advanceTimersByTime(121_000);
      expect((await loadTrending()).map((m) => m.id)).toEqual(["new"]);
    } finally {
      vi.useRealTimers();
    }
  });

  // First launch installs the default add-on in the background: an empty board then must not
  // leave Search without its list for the whole run.
  it("an_empty_board_is_asked_again", async () => {
    board.mockResolvedValueOnce([]).mockResolvedValueOnce([movies]);
    catalog.mockResolvedValue([title("a")]);
    expect(await loadTrending()).toEqual([]);
    expect((await loadTrending()).map((m) => m.id)).toEqual(["a"]);
  });

  it("a_failed_read_is_asked_again", async () => {
    board.mockRejectedValueOnce(new Error("offline")).mockResolvedValueOnce([movies]);
    catalog.mockResolvedValue([title("a")]);
    await expect(loadTrending()).rejects.toThrow("offline");
    expect((await loadTrending()).map((m) => m.id)).toEqual(["a"]);
  });
});
