import type { MetaPreview } from "./types";

export const anyTitle = { genre: "", year: "", rating: 0 };
export type Filters = typeof anyTitle;

export const yearOf = (m: MetaPreview) => m.releaseInfo?.match(/\b\d{4}\b/)?.[0] ?? "";

export function matches(m: MetaPreview, { genre, year, rating }: Filters) {
  const score = Number(String(m.imdbRating ?? "").replace(",", "."));
  return (!genre || m.genres.includes(genre)) && (!year || yearOf(m) === year)
    && (!rating || (score >= rating && score <= 10));
}
