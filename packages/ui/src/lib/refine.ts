// Narrowing titles already on screen by genre, first year and IMDb rating (R-DESC-13).
import { genreLabel } from "./genres";
import { locale } from "./i18n/index.svelte";
import type { MetaPreview } from "./types";

/** `genre`: as the person reads it. Add-ons call the same one "Sci-Fi" and "Ficção científica". */
export const anyTitle = { genre: "", year: "", rating: 0 };
export type Filters = typeof anyTitle;

const named = (m: MetaPreview) => m.genres.map((g) => genreLabel(g, locale()));
export const yearOf = (m: MetaPreview) => m.releaseInfo?.match(/\b\d{4}\b/)?.[0] ?? "";
/** Out of 10; null when nobody told it. */
export function ratingOf(m: MetaPreview): number | null {
  const score = Number(String(m.imdbRating ?? "").replace(",", "."));
  return score > 0 && score <= 10 ? score : null;
}

/** The genres there are to choose from, each once, in the order of the alphabet. */
export function genresOf(items: MetaPreview[]): string[] {
  return [...new Set(items.flatMap(named))].filter(Boolean).sort((a, b) => a.localeCompare(b, locale()));
}

export function matches(m: MetaPreview, { genre, year, rating }: Filters) {
  return (!genre || named(m).includes(genre)) && (!year || yearOf(m) === year) && (!rating || (ratingOf(m) ?? 0) >= rating);
}
