// How the pages name one catalog, link to it and order the kinds of title. Home, Explore, the
// title page and Settings each need the same spellings: a key written by one page is read by
// another (a hidden row, a "See all" address), so they are written once here.
import { hash } from "./hash.ts";
import { t } from "./i18n/index.svelte";
import type { CatalogRef, DiscoverCatalog, Meta } from "./types";

/** Cinemeta, the catalog add-on a new device starts with: Home turns its lists into its rows. */
export const CINEMETA = "https://v3-cinemeta.strem.io/manifest.json";

/** A catalog's name in a list of them: Cinemeta's three are ours to name, others name theirs. */
export function catalogName(c: CatalogRef): string {
  if (c.transportUrl !== CINEMETA) return c.name;
  if (c.id === "top" || c.id === "year" || c.id === "imdbRating") return t(`catalog.${c.id}`);
  return c.name;
}

/** A catalog as a Home row (`transportUrl|type|id`): the key the `home` setting hides it by. */
export const rowKey = (c: CatalogRef) => `${c.transportUrl}|${c.type}|${c.id}`;

/**
 * A catalog among those of its type on Explore: the `catalog` of its address. The add-on goes in as
 * a number, never as its own address, which may carry a personal key: a link is shown in the
 * browser's status and address bars, copied, and kept in a history that signing out can't erase.
 */
export const exploreKey = (c: CatalogRef) => `${hash(c.transportUrl).toString(36)}|${c.id}`;

/** The Explore page opened on this catalog (and genre or year), for a row's "See all". */
export function exploreLink(c: CatalogRef, genre?: string): string {
  const q = new URLSearchParams({ type: c.type, catalog: exploreKey(c) });
  if (genre) q.set("genre", genre);
  return `/discover?${q}`;
}

const TYPE_ORDER = ["movie", "series", "anime", "channel", "tv"];

/** Where a kind of title sorts: movies first, kinds only an add-on knows after the known ones. */
export function typeRank(type: string): number {
  const at = TYPE_ORDER.indexOf(type);
  return at < 0 ? 99 : at;
}

/**
 * "More like this" on a title page: a catalog of the same kind of title that can filter by one
 * of its genres, taking the title's genres in order. Cinemeta's popular list comes first; a
 * catalog that needs a genre (the years of "New") is no list of similar titles.
 */
export function similarCatalog(
  meta: Pick<Meta, "type" | "genres">,
  browsable: DiscoverCatalog[],
): { catalog: DiscoverCatalog; genre: string } | null {
  const popular = (c: DiscoverCatalog) => c.transportUrl === CINEMETA && c.id === "top";
  const fits = browsable
    .filter((c) => c.type === meta.type && !c.genreRequired)
    .sort((a, b) => Number(popular(b)) - Number(popular(a)));
  for (const genre of meta.genres) {
    const catalog = fits.find((c) => c.genres.includes(genre));
    if (catalog) return { catalog, genre };
  }
  return null;
}
