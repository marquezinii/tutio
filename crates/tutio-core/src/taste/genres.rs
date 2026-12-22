//! Genres as taste compares them. Add-ons and TMDB name the same genre differently ("Sci-Fi",
//! "Science Fiction", "Sci-Fi & Fantasy", "Ficção científica"), so each spelling is read as one
//! of the names below: Cinemeta's, which the interface already translates (`genres.ts`).

/// The genres taste knows, with the share of titles that carry each in a general catalogue
/// (2,641 rated titles of Cinemeta's lists, 2026-12-21). Half of everything is a drama: a
/// profile that watched ten dramas says less than one that watched ten horror films, and the
/// share is what tells them apart. Shows made of guests or contestants say the least.
const KNOWN: &[(&str, f64)] = &[
    ("Action", 0.20),
    ("Adventure", 0.18),
    ("Animation", 0.12),
    ("Biography", 0.09),
    ("Comedy", 0.28),
    ("Crime", 0.17),
    ("Documentary", 0.08),
    ("Drama", 0.60),
    ("Family", 0.06),
    ("Fantasy", 0.08),
    ("Game-Show", 0.02),
    ("History", 0.08),
    ("Horror", 0.09),
    ("Music", 0.03),
    ("Musical", 0.03),
    ("Mystery", 0.10),
    ("Reality-TV", 0.03),
    ("Romance", 0.11),
    ("Sci-Fi", 0.10),
    ("Sport", 0.05),
    ("Talk-Show", 0.02),
    ("Thriller", 0.13),
    ("War", 0.04),
    ("Western", 0.03),
];

/// TMDB's genre numbers, for movies and series. The ones that join two (series only) are both.
const TMDB: &[(u32, &[&str])] = &[
    (28, &["Action"]),
    (12, &["Adventure"]),
    (16, &["Animation"]),
    (35, &["Comedy"]),
    (80, &["Crime"]),
    (99, &["Documentary"]),
    (18, &["Drama"]),
    (10751, &["Family"]),
    (14, &["Fantasy"]),
    (36, &["History"]),
    (27, &["Horror"]),
    (10402, &["Music"]),
    (9648, &["Mystery"]),
    (10749, &["Romance"]),
    (878, &["Sci-Fi"]),
    (53, &["Thriller"]),
    (10752, &["War"]),
    (37, &["Western"]),
    (10759, &["Action", "Adventure"]),
    (10762, &["Family"]),
    (10764, &["Reality-TV"]),
    (10765, &["Sci-Fi", "Fantasy"]),
    (10767, &["Talk-Show"]),
    (10768, &["War"]),
];

/// Other spellings (folded by [`fold`]): TMDB's own names, and what add-ons set to Portuguese,
/// Spanish, French or German send.
const ALIASES: &[(&str, &[&str])] = &[
    ("sciencefiction", &["Sci-Fi"]),
    ("scififantasy", &["Sci-Fi", "Fantasy"]),
    ("actionadventure", &["Action", "Adventure"]),
    ("warpolitics", &["War"]),
    ("kids", &["Family"]),
    ("children", &["Family"]),
    ("anime", &["Animation"]),
    ("reality", &["Reality-TV"]),
    ("talk", &["Talk-Show"]),
    ("sports", &["Sport"]),
    ("historical", &["History"]),
    ("suspense", &["Thriller"]),
    ("biopic", &["Biography"]),
    ("filmnoir", &["Crime"]),
    // pt, es
    ("acao", &["Action"]),
    ("accion", &["Action"]),
    ("aventura", &["Adventure"]),
    ("animacao", &["Animation"]),
    ("animacion", &["Animation"]),
    ("biografia", &["Biography"]),
    ("comedia", &["Comedy"]),
    ("crimen", &["Crime"]),
    ("documentario", &["Documentary"]),
    ("documental", &["Documentary"]),
    ("familia", &["Family"]),
    ("fantasia", &["Fantasy"]),
    ("historia", &["History"]),
    ("terror", &["Horror"]),
    ("misterio", &["Mystery"]),
    ("ficcaocientifica", &["Sci-Fi"]),
    ("cienciaficcion", &["Sci-Fi"]),
    ("esporte", &["Sport"]),
    ("deporte", &["Sport"]),
    ("guerra", &["War"]),
    ("belica", &["War"]),
    ("faroeste", &["Western"]),
    ("musica", &["Music"]),
    // fr, de
    ("aventure", &["Adventure"]),
    ("abenteuer", &["Adventure"]),
    ("comedie", &["Comedy"]),
    ("komodie", &["Comedy"]),
    ("policier", &["Crime"]),
    ("krimi", &["Crime"]),
    ("documentaire", &["Documentary"]),
    ("dokumentarfilm", &["Documentary"]),
    ("drame", &["Drama"]),
    ("famille", &["Family"]),
    ("familie", &["Family"]),
    ("fantastique", &["Fantasy"]),
    ("histoire", &["History"]),
    ("geschichte", &["History"]),
    ("historie", &["History"]),
    ("horreur", &["Horror"]),
    ("mystere", &["Mystery"]),
    ("liebesfilm", &["Romance"]),
    ("guerre", &["War"]),
    ("kriegsfilm", &["War"]),
    ("musique", &["Music"]),
    ("musik", &["Music"]),
];

fn fold(name: &str) -> String {
    crate::tmdb::same_name_key(name)
}

/// The genre called `name`, one of the known ones ("Sci-Fi" → itself).
fn known(name: &str) -> Option<&'static str> {
    let key = fold(name);
    KNOWN.iter().map(|(g, _)| *g).find(|g| fold(g) == key)
}

/// What an add-on's genre means here: nothing (one that says nothing about taste: "Short"),
/// one genre, or two ("Action & Adventure").
pub fn read(name: &str) -> Vec<&'static str> {
    if let Some(g) = known(name) {
        return vec![g];
    }
    let key = fold(name);
    ALIASES
        .iter()
        .find(|(alias, _)| *alias == key)
        .map(|(_, genres)| genres.to_vec())
        .unwrap_or_default()
}

/// Every genre in `names`, once each, in their order.
pub fn read_all<S: AsRef<str>>(names: &[S]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for g in names.iter().flat_map(|n| read(n.as_ref())) {
        if !out.iter().any(|x| x == g) {
            out.push(g.to_owned());
        }
    }
    out
}

/// The genres TMDB numbers `ids`.
pub fn from_tmdb(ids: &[u32]) -> Vec<String> {
    let names: Vec<&str> = ids
        .iter()
        .filter_map(|id| TMDB.iter().find(|(n, _)| n == id))
        .flat_map(|(_, genres)| genres.iter().copied())
        .collect();
    read_all(&names)
}

/// TMDB's number for `genre` in its movies (`tv` false) or its series, to ask for it. The
/// genres TMDB doesn't have on that side have none.
pub fn to_tmdb(genre: &str, tv: bool) -> Option<u32> {
    match (genre, tv) {
        ("Action" | "Adventure", true) => Some(10759),
        ("Sci-Fi" | "Fantasy", true) => Some(10765),
        ("War", true) => Some(10768),
        ("Horror" | "Thriller" | "Romance" | "History" | "Music", true) => None,
        _ => TMDB
            .iter()
            .find(|(id, names)| *names == [genre] && !(10759..=10768).contains(id))
            .map(|(id, _)| *id),
    }
}

/// How common `genre` is in a general catalogue (see [`KNOWN`]).
pub fn common(genre: &str) -> f64 {
    KNOWN
        .iter()
        .find(|(g, _)| *g == genre)
        .map_or(0.05, |(_, share)| *share)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_spelling_reads_as_one_name() {
        for (name, want) in [
            ("Sci-Fi", vec!["Sci-Fi"]),
            ("sci-fi", vec!["Sci-Fi"]),
            ("Science Fiction", vec!["Sci-Fi"]),
            ("Sci-Fi & Fantasy", vec!["Sci-Fi", "Fantasy"]),
            ("Action & Adventure", vec!["Action", "Adventure"]),
            ("Ficção científica", vec!["Sci-Fi"]),
            ("Comédia", vec!["Comedy"]),
            ("Komödie", vec!["Comedy"]),
            ("Terror", vec!["Horror"]),
            ("Reality-TV", vec!["Reality-TV"]),
            ("Short", vec![]),
            ("", vec![]),
        ] {
            assert_eq!(read(name), want, "{name}");
        }
        assert_eq!(
            read_all(&["Drama", "drama", "Sci-Fi & Fantasy", "Fantasy"]),
            ["Drama", "Sci-Fi", "Fantasy"]
        );
    }

    /// Every alias and TMDB number leads to a genre that exists.
    #[test]
    fn tables_name_known_genres() {
        let names = ALIASES
            .iter()
            .flat_map(|(_, g)| g.iter())
            .chain(TMDB.iter().flat_map(|(_, g)| g.iter()));
        for g in names {
            assert!(KNOWN.iter().any(|(k, _)| k == g), "{g}");
        }
        for (alias, _) in ALIASES {
            assert_eq!(&fold(alias), alias, "aliases are written folded");
        }
    }

    #[test]
    fn tmdb_numbers_go_both_ways() {
        assert_eq!(from_tmdb(&[80, 18, 1]), ["Crime", "Drama"]);
        assert_eq!(from_tmdb(&[10765]), ["Sci-Fi", "Fantasy"]);
        assert_eq!(to_tmdb("Crime", true), Some(80));
        assert_eq!(to_tmdb("Horror", false), Some(27));
        assert_eq!(to_tmdb("Horror", true), None, "TMDB's series have none");
        assert_eq!(to_tmdb("Sci-Fi", true), Some(10765));
        assert_eq!(to_tmdb("Family", false), Some(10751));
        assert_eq!(to_tmdb("Sport", false), None);
    }
}
