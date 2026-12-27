//! A frozen catalogue to suggest from: 1,304 titles of Cinemeta's lists as they were on
//! 2026-12-21, most popular first (`catalogue.tsv`: id, kind, name, year, genres, cast,
//! director, country). Real titles on purpose: the way real genres overlap and real casts
//! repeat is what the ranking has to cope with.

use tutio_core::aggregate::DiscoverCatalog;
use tutio_core::for_you::{self, Ask};
use tutio_core::taste::Facts;
use tutio_core::taste::suggest::Candidate;
use tutio_core::types::Meta;

#[derive(Debug, Clone)]
pub struct Title {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub year: u16,
    pub genres: Vec<String>,
    pub cast: Vec<String>,
    pub director: Vec<String>,
    pub country: String,
    /// As the add-on sends it, and as Tutio reads that.
    pub meta: Meta,
    pub facts: Facts,
}

impl Title {
    pub fn has(&self, genre: &str) -> bool {
        self.genres.iter().any(|g| g == genre)
    }
}

pub fn load() -> Vec<Title> {
    let list = |s: &str| -> Vec<String> {
        s.split('|')
            .filter(|x| !x.is_empty())
            .map(str::to_owned)
            .collect()
    };
    include_str!("catalogue.tsv")
        .lines()
        .map(|line| {
            let f: Vec<&str> = line.split('\t').collect();
            let meta: Meta = serde_json::from_value(serde_json::json!({
                "id": f[0], "type": f[1], "name": f[2], "releaseInfo": f[3],
                "genres": list(f[4]), "cast": list(f[5]), "director": list(f[6]),
                "country": f[7], "imdbRating": "7.0",
                "poster": format!("https://img/{}.jpg", f[0]),
            }))
            .expect("a title page");
            Title {
                facts: Facts::of(&meta),
                meta,
                id: f[0].into(),
                kind: f[1].into(),
                name: f[2].into(),
                year: f[3].parse().expect("a year"),
                genres: list(f[4]),
                cast: list(f[5]),
                director: list(f[6]),
                country: f[7].into(),
            }
        })
        .collect()
}

/// The lists the add-on offers: popular, by genre, for films and for series.
pub fn catalogs() -> Vec<DiscoverCatalog> {
    let genres = [
        "Action",
        "Adventure",
        "Animation",
        "Biography",
        "Comedy",
        "Crime",
        "Documentary",
        "Drama",
        "Family",
        "Fantasy",
        "History",
        "Horror",
        "Mystery",
        "Romance",
        "Sci-Fi",
        "Sport",
        "Thriller",
        "War",
        "Western",
    ];
    ["movie", "series"]
        .map(|kind| DiscoverCatalog {
            transport_url: "https://cinemeta".into(),
            addon_name: "Cinemeta".into(),
            kind: kind.into(),
            id: "top".into(),
            name: "Popular".into(),
            genres: genres.map(str::to_owned).to_vec(),
            genre_required: false,
            paged: true,
        })
        .to_vec()
}

/// What the add-on answers to `asks`: 50 titles a page, most popular first.
pub fn answer(all: &[Title], catalogs: &[DiscoverCatalog], asks: &[Ask]) -> Vec<Candidate> {
    let mut out: Vec<Candidate> = Vec::new();
    for ask in asks {
        let kind = &catalogs[ask.catalog].kind;
        let page = all
            .iter()
            .filter(|t| t.kind == *kind && ask.genre.as_ref().is_none_or(|g| t.has(g)))
            .take(50)
            .map(|t| t.meta.clone())
            .collect();
        for c in for_you::listed(page, ask.genre.as_deref()) {
            match out.iter_mut().find(|o| o.meta.id == c.meta.id) {
                Some(o) => o.join(c),
                None => out.push(c),
            }
        }
    }
    out
}
