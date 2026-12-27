import type { Locale } from "./i18n/index.svelte";

// Catalog addons (Cinemeta and most others, some with TMDB's names) name genres in English. The value sent back to
// the addon must stay as-is; only the label on screen is translated.
const NAMES: Partial<Record<Locale, Record<string, string>>> = {
  "pt-BR": {
    Action: "Ação", Adventure: "Aventura", Animation: "Animação", Biography: "Biografia", Comedy: "Comédia",
    Crime: "Crime", Documentary: "Documentário", Drama: "Drama", Family: "Família", Fantasy: "Fantasia",
    "Game-Show": "Game show", History: "História", Horror: "Terror", Mystery: "Mistério", "Reality-TV": "Reality show",
    Romance: "Romance", "Sci-Fi": "Ficção científica", Sport: "Esporte", "Talk-Show": "Talk show", Thriller: "Suspense",
    War: "Guerra", Western: "Faroeste", Music: "Música", Musical: "Musical", Anime: "Anime", Kids: "Infantil",
    Short: "Curta-metragem", News: "Notícias", "Film-Noir": "Film noir", Reality: "Reality show", Talk: "Talk show", Soap: "Novela",
    "Science Fiction": "Ficção científica", "TV Movie": "Filme para TV", "Action & Adventure": "Ação e aventura",
    "Sci-Fi & Fantasy": "Ficção científica e fantasia", "War & Politics": "Guerra e política",
  },
  es: {
    Action: "Acción", Adventure: "Aventura", Animation: "Animación", Biography: "Biografía", Comedy: "Comedia",
    Crime: "Crimen", Documentary: "Documental", Drama: "Drama", Family: "Familia", Fantasy: "Fantasía",
    "Game-Show": "Concursos", History: "Historia", Horror: "Terror", Mystery: "Misterio", "Reality-TV": "Reality",
    Romance: "Romance", "Sci-Fi": "Ciencia ficción", Sport: "Deporte", "Talk-Show": "Programas de entrevistas",
    Thriller: "Suspense", War: "Bélica", Western: "Western", Music: "Música", Musical: "Musical", Anime: "Anime", Kids: "Infantil",
    Short: "Cortometraje", News: "Noticias", "Film-Noir": "Cine negro", Reality: "Reality", Talk: "Programas de entrevistas", Soap: "Telenovela",
    "Science Fiction": "Ciencia ficción", "TV Movie": "Película de TV", "Action & Adventure": "Acción y aventura",
    "Sci-Fi & Fantasy": "Ciencia ficción y fantasía", "War & Politics": "Guerra y política",
  },
  fr: {
    Action: "Action", Adventure: "Aventure", Animation: "Animation", Biography: "Biopic", Comedy: "Comédie",
    Crime: "Policier", Documentary: "Documentaire", Drama: "Drame", Family: "Famille", Fantasy: "Fantastique",
    "Game-Show": "Jeux télévisés", History: "Histoire", Horror: "Horreur", Mystery: "Mystère", "Reality-TV": "Téléréalité",
    Romance: "Romance", "Sci-Fi": "Science-fiction", Sport: "Sport", "Talk-Show": "Talk-show", Thriller: "Thriller",
    War: "Guerre", Western: "Western", Music: "Musique", Musical: "Comédie musicale", Anime: "Anime", Kids: "Enfants",
    Short: "Court métrage", News: "Actualités", "Film-Noir": "Film noir", Reality: "Téléréalité", Talk: "Talk-show", Soap: "Feuilleton",
    "Science Fiction": "Science-fiction", "TV Movie": "Téléfilm", "Action & Adventure": "Action et aventure",
    "Sci-Fi & Fantasy": "Science-fiction et fantastique", "War & Politics": "Guerre et politique",
  },
  de: {
    Action: "Action", Adventure: "Abenteuer", Animation: "Animation", Biography: "Biografie", Comedy: "Komödie",
    Crime: "Krimi", Documentary: "Dokumentarfilm", Drama: "Drama", Family: "Familie", Fantasy: "Fantasy",
    "Game-Show": "Spielshow", History: "Geschichte", Horror: "Horror", Mystery: "Mystery", "Reality-TV": "Reality-TV",
    Romance: "Liebesfilm", "Sci-Fi": "Science-Fiction", Sport: "Sport", "Talk-Show": "Talkshow", Thriller: "Thriller",
    War: "Krieg", Western: "Western", Music: "Musik", Musical: "Musical", Anime: "Anime", Kids: "Kinder",
    Short: "Kurzfilm", News: "Nachrichten", "Film-Noir": "Film noir", Reality: "Reality-TV", Talk: "Talkshow", Soap: "Seifenoper",
    "Science Fiction": "Science-Fiction", "TV Movie": "Fernsehfilm", "Action & Adventure": "Action & Abenteuer",
    "Sci-Fi & Fantasy": "Science-Fiction & Fantasy", "War & Politics": "Krieg & Politik",
  },
};

export function genreLabel(genre: string, locale: Locale): string {
  return NAMES[locale]?.[genre] ?? genre;
}
