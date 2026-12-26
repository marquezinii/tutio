// The browser preview's sagas: it has no TMDB token, so a short and a long one are written out.
// The order and the next one as the backend decides them (crates/tutio-core/src/saga.rs), short.
import type { MetaPreview, Saga } from "./types";

type Film = [id: string, tmdbId: number, name: string, year: string];
const SAGAS: { names: Record<string, string>; genres: string[]; films: Film[] }[] = [
  {
    names: {
      en: "Home Alone Collection",
      "pt-BR": "Esqueceram de Mim: Coletânea",
      es: "Solo en casa: Colección",
      fr: "Maman, j'ai raté l'avion ! : Saga",
      de: "Kevin – Allein zu Haus Filmreihe",
    },
    genres: ["Comedy", "Family"],
    films: [
      ["tt0099785", 771, "Home Alone", "1990"],
      ["tt0104431", 772, "Home Alone 2: Lost in New York", "1992"],
      ["tt0119303", 9714, "Home Alone 3", "1997"],
      ["tt0329200", 12536, "Home Alone 4", "2002"],
      ["tt2308733", 134375, "Home Alone: The Holiday Heist", "2012"],
      ["tt11012066", 654974, "Home Sweet Home Alone", "2021"],
    ],
  },
  {
    names: { en: "Harry Potter Collection", "pt-BR": "Harry Potter: Coletânea", de: "Harry Potter Filmreihe" },
    genres: ["Adventure", "Fantasy"],
    films: [
      ["tt0241527", 671, "Harry Potter and the Sorcerer's Stone", "2001"],
      ["tt0295297", 672, "Harry Potter and the Chamber of Secrets", "2002"],
      ["tt0304141", 673, "Harry Potter and the Prisoner of Azkaban", "2004"],
      ["tt0330373", 674, "Harry Potter and the Goblet of Fire", "2005"],
      ["tt0373889", 675, "Harry Potter and the Order of the Phoenix", "2007"],
      ["tt0417741", 767, "Harry Potter and the Half-Blood Prince", "2009"],
      ["tt0926084", 12444, "Harry Potter and the Deathly Hallows: Part 1", "2010"],
      ["tt1201607", 12445, "Harry Potter and the Deathly Hallows: Part 2", "2011"],
    ],
  },
];

/** The saga `title` is part of, with what `watched` has of it; `allowed`: what the profile may see. */
export function mockSaga(title: { kind: string; id: string }, locale: string, watched: Set<string>, allowed: (m: MetaPreview) => boolean): Saga | null {
  const found = title.kind === "movie" ? SAGAS.find((s) => s.films.some(([id]) => id === title.id)) : undefined;
  if (!found) return null;
  const parts = found.films
    .map(([id, tmdbId, name, year]): MetaPreview => ({ id, type: "movie", name, releaseInfo: year, genres: found.genres, moviedbId: String(tmdbId) }))
    .filter(allowed);
  if (parts.length < 2) return null;
  const at = parts.findIndex((p) => p.id === title.id);
  const unseen = (p: MetaPreview) => !watched.has(p.id);
  return {
    name: found.names[locale] ?? found.names.en,
    parts,
    current: parts[at]?.id ?? null,
    seen: parts.filter((p) => watched.has(p.id)).map((p) => p.id),
    next: (parts.slice(at + 1).find(unseen) ?? parts.slice(0, Math.max(at, 0)).find(unseen))?.id ?? null,
  };
}
