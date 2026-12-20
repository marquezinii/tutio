// Home's rows of catalogs, in the order they are shown.
import { CINEMETA, exploreLink, rowKey } from "./catalogs";
import { genreLabel } from "./genres";
import { locale, t } from "./i18n/index.svelte";
import { typeLabel } from "./playback.svelte";
import type { CatalogRef, DiscoverCatalog } from "./types";
import type { UiPrefs } from "./ui.svelte";

export type HomeRow = {
  key: string;
  catalog: CatalogRef;
  genre?: string;
  title?: string;
  note?: string;
  more?: string;
  ranked?: boolean;
  from?: number;
};

const MOVIE_GENRES = ["Action", "Comedy", "Horror", "Animation", "Sci-Fi", "Thriller", "Romance", "Documentary", "Family"];
const SERIES_GENRES = ["Crime", "Comedy", "Animation", "Documentary", "Reality-TV"];

/**
 * Cinemeta's three lists (Popular, New by year, Featured) become the rows people expect
 * from a streaming app: new and popular movies and series, top rated, then genres.
 * Other add-ons keep their own rows, in add-on order.
 *
 * `board`: the catalogs Home shows (hidden rows left out); `discover`: the ones Explore can
 * browse; `year`: the year "New" is asked for.
 */
export function buildRows(
  board: CatalogRef[],
  discover: DiscoverCatalog[],
  show: Pick<UiPrefs, "showTop10" | "showReleases" | "showGenres">,
  year: string,
): HomeRow[] {
  const out: HomeRow[] = [];
  const find = (type: string, id: string) => discover.find((c) => c.transportUrl === CINEMETA && c.type === type && c.id === id);
  const visible = (type: string, id: string) => board.some((c) => c.transportUrl === CINEMETA && c.type === type && c.id === id);
  // A row of one of Cinemeta's lists, when Explore can browse it (and it has that genre or year).
  const add = (c: DiscoverCatalog | undefined, title: string, { genre, note = "", ranked = false, from = 0 }: Pick<HomeRow, "genre" | "note" | "ranked" | "from"> = {}) => {
    if (!c || (genre && !c.genres.includes(genre))) return;
    const key = `${c.type}|${c.id}|${genre ?? ""}${ranked ? "|top10" : ""}`;
    out.push({ key, catalog: c, genre, title, note, more: exploreLink(c, genre), ranked, from });
  };
  // With the Top 10 on, the popular row goes on from number 11 instead of repeating it.
  const after = show.showTop10 ? 10 : 0;
  let cinemetaDone = false;
  for (const c of board) {
    if (c.transportUrl !== CINEMETA) {
      // Only catalogs Explore can browse (no required filter it can't fill) get "See all".
      const browsable = discover.find((d) => d.transportUrl === c.transportUrl && d.type === c.type && d.id === c.id);
      out.push({ key: rowKey(c), catalog: c, more: browsable ? exploreLink(c) : undefined });
      continue;
    }
    if (cinemetaDone) continue;
    cinemetaDone = true;
    // Like the streaming services: a ranked "Top 10" after the first row of each kind.
    if (show.showReleases) add(find("movie", "year"), t("home.newMovies", { year }), { genre: year });
    if (show.showTop10 && visible("movie", "top")) add(find("movie", "top"), t("home.top10Movies"), { ranked: true });
    if (visible("movie", "top")) add(find("movie", "top"), t("home.popularMovies"), { from: after });
    if (show.showReleases) add(find("series", "year"), t("home.newSeries", { year }), { genre: year });
    if (show.showTop10 && visible("series", "top")) add(find("series", "top"), t("home.top10Series"), { ranked: true });
    if (visible("series", "top")) add(find("series", "top"), t("home.popularSeries"), { from: after });
    if (visible("movie", "imdbRating")) add(find("movie", "imdbRating"), t("home.topMovies"));
    if (visible("series", "imdbRating")) add(find("series", "imdbRating"), t("home.topSeries"));
    // The genre rows are the popular list by genre: hidden in Settings, it gives none either.
    if (show.showGenres && visible("movie", "top")) {
      for (const g of MOVIE_GENRES) add(find("movie", "top"), genreLabel(g, locale()), { genre: g, note: typeLabel("movie") });
    }
    if (show.showGenres && visible("series", "top")) {
      for (const g of SERIES_GENRES) add(find("series", "top"), genreLabel(g, locale()), { genre: g, note: typeLabel("series") });
    }
  }
  return out;
}
