import { describe, expect, it, vi } from "vitest";
import { pickFeatured, wideTitles } from "./featured";
import type { CatalogRef, MetaPreview } from "./types";

const row = (id: string): CatalogRef => ({ transportUrl: "https://a/manifest.json", type: "movie", id }) as CatalogRef;
const title = (id: string, background?: string): MetaPreview => ({ id, type: "movie", name: id, genres: [], background });
const narrow = [title("n1"), title("n2")];
const wide = [title("w1", "https://img/1"), title("w1", "https://img/1"), title("w2", "https://img/2"), title("n3")];

/** A board whose rows answer with `lists[i]` (an Error rejects). */
function catalogs(lists: (MetaPreview[] | Error)[]) {
  const board = lists.map((_, i) => row(`r${i}`));
  const load = vi.fn(async (c: CatalogRef) => {
    const l = lists[Number(c.id.slice(1))];
    if (l instanceof Error) throw l;
    return l;
  });
  return { board, load };
}

describe("hero titles", () => {
  it("wide_titles_keep_artwork_once_each", () => {
    expect(wideTitles(wide).map((m) => m.id)).toEqual(["w1", "w2"]);
    expect(wideTitles(wide, 1).map((m) => m.id)).toEqual(["w1"]);
  });

  it("the_first_row_with_wide_art_is_featured_and_later_rows_are_not_read", async () => {
    const { board, load } = catalogs([narrow, wide, wide]);
    expect((await pickFeatured(board, load, () => false))?.map((m) => m.id)).toEqual(["w1", "w2"]);
    expect(load).toHaveBeenCalledTimes(2);
  });

  // Non-Cinemeta add-ons often have posters only in their first rows.
  it("wide_art_past_the_first_three_rows_is_found", async () => {
    const { board, load } = catalogs([narrow, narrow, new Error("offline"), narrow, wide]);
    expect((await pickFeatured(board, load, () => false))?.map((m) => m.id)).toEqual(["w1", "w2"]);
  });

  // "Loaded, nothing to feature" must be told apart from "still loading", or the hero's
  // placeholder shimmers forever.
  it("nothing_to_feature_settles_as_an_empty_list", async () => {
    const failing = catalogs([new Error("a"), new Error("b"), new Error("c")]);
    expect(await pickFeatured(failing.board, failing.load, () => false)).toEqual([]);
    const posters = catalogs([narrow, narrow, narrow, narrow]);
    expect(await pickFeatured(posters.board, posters.load, () => false)).toEqual([]);
    expect(await pickFeatured([], posters.load, () => false)).toEqual([]);
  });

  it("a_long_board_is_not_read_to_the_end", async () => {
    const { board, load } = catalogs(Array.from({ length: 30 }, () => narrow));
    expect(await pickFeatured(board, load, () => false)).toEqual([]);
    expect(load.mock.calls.length).toBeLessThan(30);
  });

  it("a_newer_load_drops_the_answer", async () => {
    const { board, load } = catalogs([wide]);
    expect(await pickFeatured(board, load, () => true)).toBeUndefined();
  });
});
