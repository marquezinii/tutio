import { describe, expect, test } from "vitest";
import { CINEMETA, exploreKey, exploreLink, rowKey, similarCatalog, typeRank } from "./catalogs";
import type { DiscoverCatalog } from "./types";

const catalog = (over: Partial<DiscoverCatalog> = {}): DiscoverCatalog => ({
  transportUrl: CINEMETA,
  addonName: "Cinemeta",
  type: "movie",
  id: "top",
  name: "Popular",
  genres: ["Action", "Drama"],
  genreRequired: false,
  paged: true,
  ...over,
});

describe("catalog keys", () => {
  // The `home` setting stores these: a different spelling would show every hidden row again.
  test("a_home_row_is_keyed_by_addon_type_and_id", () => {
    expect(rowKey(catalog())).toBe(`${CINEMETA}|movie|top`);
  });

  test("explore_keys_a_catalog_within_its_type", () => {
    expect(exploreKey(catalog({ type: "series" }))).toBe(exploreKey(catalog()));
    expect(exploreKey(catalog({ id: "year" }))).not.toBe(exploreKey(catalog()));
    // Two add-ons may share a name and a host, and their catalogs an id.
    expect(exploreKey(catalog({ transportUrl: "https://host/one/manifest.json" }))).not.toBe(
      exploreKey(catalog({ transportUrl: "https://host/two/manifest.json" })),
    );
  });
});

describe("exploreLink", () => {
  test("carries_the_type_and_the_catalog_explore_reads_back", () => {
    const q = new URL(exploreLink(catalog()), "http://tutio").searchParams;
    expect(q.get("type")).toBe("movie");
    expect(q.get("catalog")).toBe(exploreKey(catalog()));
    expect(q.has("genre")).toBe(false);
  });

  test("adds_the_genre_or_year_when_there_is_one", () => {
    const q = new URL(exploreLink(catalog({ id: "new" }), "Sci-Fi"), "http://tutio").searchParams;
    expect(q.get("genre")).toBe("Sci-Fi");
    expect(exploreLink(catalog(), "")).not.toContain("genre");
  });

  // The address bar, a copied link and the browser's history show it (R-SYNC-14).
  test("never_carries_the_addons_address_which_may_hold_a_personal_key", () => {
    const link = decodeURIComponent(exploreLink(catalog({ transportUrl: "https://host/SECRET/manifest.json" })));
    expect(link).not.toContain("SECRET");
    expect(link).not.toContain("host");
  });
});

describe("typeRank", () => {
  test("movies_first_then_series_and_the_other_known_kinds", () => {
    const kinds = ["tv", "podcast", "anime", "series", "channel", "movie"];
    expect(kinds.sort((a, b) => typeRank(a) - typeRank(b))).toEqual(["movie", "series", "anime", "channel", "tv", "podcast"]);
  });

  test("kinds_only_an_addon_knows_keep_their_own_order_at_the_end", () => {
    expect(typeRank("podcast")).toBe(typeRank("radio"));
    expect(typeRank("podcast")).toBeGreaterThan(typeRank("tv"));
  });
});

describe("similarCatalog", () => {
  const other = catalog({ transportUrl: "https://other/manifest.json", addonName: "Other", id: "all", genres: ["Horror", "Drama"] });

  test("the_first_genre_of_the_title_some_catalog_can_filter_by", () => {
    const found = similarCatalog({ type: "movie", genres: ["Noir", "Drama", "Action"] }, [catalog()]);
    expect(found).toEqual({ catalog: catalog(), genre: "Drama" });
  });

  test("cinemetas_popular_list_wins_over_catalogs_listed_before_it", () => {
    const found = similarCatalog({ type: "movie", genres: ["Drama"] }, [other, catalog({ id: "imdbRating" }), catalog()]);
    expect(found?.catalog.id).toBe("top");
    expect(found?.catalog.transportUrl).toBe(CINEMETA);
  });

  test("the_others_keep_the_order_they_came_in", () => {
    const found = similarCatalog({ type: "movie", genres: ["Horror", "Drama"] }, [other, catalog()]);
    // The title's first genre decides, and only the other catalog has it.
    expect(found).toEqual({ catalog: other, genre: "Horror" });
    const rated = catalog({ id: "imdbRating" });
    expect(similarCatalog({ type: "movie", genres: ["Drama"] }, [other, rated])?.catalog).toEqual(other);
  });

  test("only_catalogs_of_the_same_kind_that_need_no_genre", () => {
    const series = catalog({ type: "series" });
    const years = catalog({ id: "year", genres: ["2026", "Drama"], genreRequired: true });
    expect(similarCatalog({ type: "movie", genres: ["Drama"] }, [series, years])).toBeNull();
  });

  test("nothing_without_a_shared_genre", () => {
    expect(similarCatalog({ type: "movie", genres: [] }, [catalog()])).toBeNull();
    expect(similarCatalog({ type: "movie", genres: ["Western"] }, [catalog()])).toBeNull();
    expect(similarCatalog({ type: "movie", genres: ["Drama"] }, [])).toBeNull();
  });

  test("the_list_it_was_given_is_left_as_it_was", () => {
    const list = [other, catalog()];
    similarCatalog({ type: "movie", genres: ["Drama"] }, list);
    expect(list.map((c) => c.addonName)).toEqual(["Other", "Cinemeta"]);
  });
});
