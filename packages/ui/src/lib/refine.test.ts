import { afterEach, expect, it } from "vitest";
import { setLocale } from "./i18n/index.svelte";
import { anyTitle, genresOf, matches } from "./refine";
import type { MetaPreview } from "./types";

const title = (genres: string[], more: Partial<MetaPreview> = {}): MetaPreview => ({ id: genres.join(), type: "movie", name: "x", genres, ...more });
afterEach(() => setLocale("en"));

it("reads_the_first_year_and_the_rating_as_the_add_ons_write_them", () => {
  const m = title(["Drama"], { releaseInfo: "2018–2022", imdbRating: "8,3" });
  expect(matches(m, { ...anyTitle, year: "2018" })).toBe(true);
  expect(matches(m, { ...anyTitle, year: "2022" })).toBe(false);
  expect(matches(m, { ...anyTitle, rating: 8 })).toBe(true);
  expect(matches(m, { ...anyTitle, rating: 9 })).toBe(false);
  expect(matches(title([]), { ...anyTitle, rating: 6 })).toBe(false);
});

// Cinemeta says "Sci-Fi" where an add-on in Portuguese says "Ficção científica".
it("the_same_genre_from_two_add_ons_is_one_choice_with_the_titles_of_both", async () => {
  await setLocale("pt-BR");
  const all = [title(["Sci-Fi", "Drama"]), title(["Ficção científica"]), title(["Ação"])];
  expect(genresOf(all)).toEqual(["Ação", "Drama", "Ficção científica"]);
  expect(all.map((m) => matches(m, { ...anyTitle, genre: "Ficção científica" }))).toEqual([true, true, false]);
});
