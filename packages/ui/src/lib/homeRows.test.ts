import { describe, expect, test, vi } from "vitest";
import { CINEMETA, exploreKey } from "./catalogs";
import type { CatalogRef, DiscoverCatalog } from "./types";

vi.mock("$app/navigation", () => ({ goto: vi.fn() }));

const { buildRows } = await import("./homeRows");

const OTHER = "https://other.example/manifest.json";
const ALL = { showTop10: true, showReleases: true, showGenres: true };
const PLAIN = { showTop10: false, showReleases: false, showGenres: false };

const ref = (transportUrl: string, type: string, id: string, name = id): CatalogRef => ({
  transportUrl,
  addonName: transportUrl === CINEMETA ? "Cinemeta" : "Other",
  type,
  id,
  name,
});
const browsable = (c: CatalogRef, genres: string[] = [], genreRequired = false): DiscoverCatalog => ({ ...c, genres, genreRequired, paged: true });

const movieTop = ref(CINEMETA, "movie", "top");
const movieYear = ref(CINEMETA, "movie", "year");
const movieRated = ref(CINEMETA, "movie", "imdbRating");
const seriesTop = ref(CINEMETA, "series", "top");
const seriesYear = ref(CINEMETA, "series", "year");
const seriesRated = ref(CINEMETA, "series", "imdbRating");
const otherMovies = ref(OTHER, "movie", "netflix", "Netflix");
const otherChannels = ref(OTHER, "channel", "live", "Live");

const board = [movieTop, movieYear, movieRated, seriesTop, seriesYear, seriesRated];
const discover = [
  browsable(movieTop, ["Action", "Comedy", "Western"]),
  browsable(movieYear, ["2026", "2025"], true),
  browsable(movieRated, ["Action"]),
  browsable(seriesTop, ["Crime", "Reality-TV"]),
  browsable(seriesYear, ["2026"], true),
  browsable(seriesRated),
];

const titles = (rows: { title?: string }[]) => rows.map((r) => r.title);

describe("home rows", () => {
  test("cinemetas_lists_become_the_rows_of_a_streaming_app_in_this_order", () => {
    expect(titles(buildRows(board, discover, ALL, "2026"))).toEqual([
      "New movies of 2026",
      "Top 10 movies",
      "Popular movies",
      "New series of 2026",
      "Top 10 series",
      "Popular series",
      "Top rated movies",
      "Top rated series",
      // One row per genre the popular list can filter by, movies then series.
      "Action",
      "Comedy",
      "Crime",
      "Reality-TV",
    ]);
  });

  test("each_row_says_what_to_load_and_where_see_all_leads", () => {
    const rows = buildRows(board, discover, ALL, "2026");
    expect(rows[0]).toEqual({
      key: "movie|year|2026",
      catalog: discover[1],
      genre: "2026",
      title: "New movies of 2026",
      note: "",
      more: `/discover?type=movie&catalog=${encodeURIComponent(exploreKey(movieYear))}&genre=2026`,
      ranked: false,
      from: 0,
    });
    expect(rows[1]).toMatchObject({ key: "movie|top||top10", catalog: discover[0], ranked: true, from: 0, note: "" });
    expect(rows[1].genre).toBeUndefined();
    expect(rows[1].more).toBe(`/discover?type=movie&catalog=${encodeURIComponent(exploreKey(movieTop))}`);
    expect(rows[8]).toMatchObject({ key: "movie|top|Action", genre: "Action", note: "Movies", ranked: false, from: 0 });
    expect(rows[10]).toMatchObject({ key: "series|top|Crime", genre: "Crime", note: "Series" });
  });

  test("with_the_top_10_on_the_popular_row_goes_on_from_number_11", () => {
    const popular = (show: typeof ALL) => buildRows(board, discover, show, "2026").filter((r) => r.key === "movie|top|" || r.key === "series|top|");
    expect(popular(ALL).map((r) => r.from)).toEqual([10, 10]);
    expect(popular({ ...ALL, showTop10: false }).map((r) => r.from)).toEqual([0, 0]);
  });

  test("each_switch_takes_its_rows_away", () => {
    expect(titles(buildRows(board, discover, PLAIN, "2026"))).toEqual(["Popular movies", "Popular series", "Top rated movies", "Top rated series"]);
    expect(titles(buildRows(board, discover, { ...PLAIN, showTop10: true }, "2026"))).toContain("Top 10 series");
    expect(titles(buildRows(board, discover, { ...PLAIN, showReleases: true }, "2026"))).toContain("New series of 2026");
    expect(titles(buildRows(board, discover, { ...PLAIN, showGenres: true }, "2026"))).toContain("Reality-TV");
  });

  test("a_hidden_list_takes_every_row_made_from_it_away_genre_rows_included", () => {
    // Popular movies hidden in Settings: no Top 10, no popular row and no genre rows for
    // movies, which are that same list by genre. "New" comes from another list.
    const rows = buildRows(board.filter((c) => c !== movieTop), discover, ALL, "2026");
    expect(titles(rows)).toEqual([
      "New movies of 2026",
      "New series of 2026",
      "Top 10 series",
      "Popular series",
      "Top rated movies",
      "Top rated series",
      "Crime",
      "Reality-TV",
    ]);
  });

  test("a_row_needs_its_list_among_the_browsable_ones_and_its_genre_in_it", () => {
    // No list of years for series, and the movies' one names no year.
    const known = discover.filter((c) => c.id !== "year").concat(browsable(movieYear, ["Action", "Classics"], true));
    const rows = buildRows(board, known, { ...PLAIN, showReleases: true }, "2026");
    expect(titles(rows)).toEqual(["Popular movies", "Popular series", "Top rated movies", "Top rated series"]);
    expect(buildRows(board, [], ALL, "2026")).toEqual([]);
  });

  test("new_is_the_newest_year_each_list_offers_and_never_a_later_one", () => {
    const years = (movies: string[], series: string[]) => {
      const known = [browsable(movieYear, movies, true), browsable(seriesYear, series, true)];
      return buildRows([movieYear, seriesYear], known, { ...PLAIN, showReleases: true }, "2027").map((r) => [r.key, r.genre, r.title, r.more]);
    };
    const link = (type: string, year: string) => `/discover?type=${type}&catalog=${encodeURIComponent(exploreKey(movieYear))}&genre=${year}`;
    // On January 1st the lists may still end in the year before: the row stays, and says which.
    expect(years(["2026", "2025"], ["2025", "2026", "2024"])).toEqual([
      ["movie|year|2026", "2026", "New movies of 2026", link("movie", "2026")],
      ["series|year|2026", "2026", "New series of 2026", link("series", "2026")],
    ]);
    // Announced titles of the years to come aren't what came out.
    expect(years(["2028", "2027", "2026"], ["2028"])).toEqual([["movie|year|2027", "2027", "New movies of 2027", link("movie", "2027")]]);
  });

  test("other_addons_keep_their_rows_in_addon_order_around_cinemetas", () => {
    const rows = buildRows([otherMovies, movieRated, otherChannels, seriesRated], [browsable(otherMovies), ...discover], PLAIN, "2026");
    expect(rows.map((r) => r.key)).toEqual([`${OTHER}|movie|netflix`, "movie|imdbRating|", "series|imdbRating|", `${OTHER}|channel|live`]);
    // Its own name and order: no title, genre or rank from here.
    expect(rows[0]).toEqual({ key: `${OTHER}|movie|netflix`, catalog: otherMovies, more: `/discover?type=movie&catalog=${encodeURIComponent(exploreKey(otherMovies))}` });
    // Explore can't browse this one (a filter it can't fill): no "See all".
    expect(rows[3]).toEqual({ key: `${OTHER}|channel|live`, catalog: otherChannels, more: undefined });
  });

  test("cinemetas_rows_come_once_where_its_first_shown_list_is", () => {
    const rows = buildRows([seriesRated, otherMovies, movieTop], discover, PLAIN, "2026");
    expect(rows.map((r) => r.key)).toEqual(["movie|top|", "series|imdbRating|", `${OTHER}|movie|netflix`]);
  });

  test("nothing_to_show_without_catalogs", () => {
    expect(buildRows([], discover, ALL, "2026")).toEqual([]);
  });
});
