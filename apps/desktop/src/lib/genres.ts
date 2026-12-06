import type { Locale } from "./i18n/index.svelte";

// Catalog addons (Cinemeta and most others) name genres in English. The value sent back to
// the addon must stay as-is; only the label on screen is translated.
const NAMES: Partial<Record<Locale, Record<string, string>>> = {
  "pt-BR": {
    Action: "Ação", Adventure: "Aventura", Animation: "Animação", Biography: "Biografia", Comedy: "Comédia",
    Crime: "Crime", Documentary: "Documentário", Drama: "Drama", Family: "Família", Fantasy: "Fantasia",
    "Game-Show": "Game show", History: "História", Horror: "Terror", Mystery: "Mistério", "Reality-TV": "Reality show",
    Romance: "Romance", "Sci-Fi": "Ficção científica", Sport: "Esporte", "Talk-Show": "Talk show", Thriller: "Suspense",
    War: "Guerra", Western: "Faroeste", Music: "Música", Musical: "Musical", Anime: "Anime", Kids: "Infantil",
  },
  es: {
    Action: "Acción", Adventure: "Aventura", Animation: "Animación", Biography: "Biografía", Comedy: "Comedia",
    Crime: "Crimen", Documentary: "Documental", Drama: "Drama", Family: "Familia", Fantasy: "Fantasía",
    "Game-Show": "Concursos", History: "Historia", Horror: "Terror", Mystery: "Misterio", "Reality-TV": "Reality",
    Romance: "Romance", "Sci-Fi": "Ciencia ficción", Sport: "Deporte", "Talk-Show": "Programas de entrevistas",
    Thriller: "Suspense", War: "Bélica", Western: "Western", Music: "Música", Musical: "Musical", Anime: "Anime", Kids: "Infantil",
  },
  fr: {
    Action: "Action", Adventure: "Aventure", Animation: "Animation", Biography: "Biopic", Comedy: "Comédie",
    Crime: "Policier", Documentary: "Documentaire", Drama: "Drame", Family: "Famille", Fantasy: "Fantastique",
    "Game-Show": "Jeux télévisés", History: "Histoire", Horror: "Horreur", Mystery: "Mystère", "Reality-TV": "Téléréalité",
    Romance: "Romance", "Sci-Fi": "Science-fiction", Sport: "Sport", "Talk-Show": "Talk-show", Thriller: "Thriller",
    War: "Guerre", Western: "Western", Music: "Musique", Musical: "Comédie musicale", Anime: "Anime", Kids: "Enfants",
  },
  de: {
    Action: "Action", Adventure: "Abenteuer", Animation: "Animation", Biography: "Biografie", Comedy: "Komödie",
    Crime: "Krimi", Documentary: "Dokumentarfilm", Drama: "Drama", Family: "Familie", Fantasy: "Fantasy",
    "Game-Show": "Spielshow", History: "Geschichte", Horror: "Horror", Mystery: "Mystery", "Reality-TV": "Reality-TV",
    Romance: "Liebesfilm", "Sci-Fi": "Science-Fiction", Sport: "Sport", "Talk-Show": "Talkshow", Thriller: "Thriller",
    War: "Krieg", Western: "Western", Music: "Musik", Musical: "Musical", Anime: "Anime", Kids: "Kinder",
  },
};

export function genreLabel(genre: string, locale: Locale): string {
  return NAMES[locale]?.[genre] ?? genre;
}
