//! Which titles a kids profile sees (F-11, R-PROF-10): those rated for children in the app
//! language's country, by TMDB's certifications, with a fallback country. A title without a
//! known rating is **hidden**: a kids profile shows too little rather than too much.
//!
//! This is the rule; asking TMDB (cached, a few at a time, with a deadline) is
//! `TmdbService::kids_keep`'s job. Ratings are kept per TMDB id for every country at once, so
//! changing the app's language doesn't ask again.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The country whose ratings decide when the app language's country has none.
pub const FALLBACK_COUNTRY: &str = "US";

/// Ratings suitable for children, per country (ISO 3166-1), for movies and TV together. Kept
/// strict: 10 in Brazil, PG in the US. A rating not listed here hides the title. Spain's `Ai`,
/// `7i` and `ERI` are its "specially recommended for children", Portugal's `Públicos` is for
/// the youngest.
const FOR_CHILDREN: &[(&str, &[&str])] = &[
    ("BR", &["L", "10"]),
    (
        "US",
        &["G", "PG", "TV-Y", "TV-Y7", "TV-Y7-FV", "TV-G", "TV-PG"],
    ),
    ("GB", &["U", "PG"]),
    ("DE", &["0", "6"]),
    ("FR", &["U", "TP"]),
    ("ES", &["A", "Ai", "APTA", "ERI", "TP", "7", "7i"]),
    ("PT", &["Públicos", "M/3", "M/4", "M/6", "T"]),
];

/// Whether TMDB says something with `rating`: `NR` is its "no rating information".
fn is_rating(rating: &str) -> bool {
    !rating.is_empty() && !rating.eq_ignore_ascii_case("NR")
}

/// The ratings TMDB knows for one title, by country (those that say nothing left out).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ratings(pub BTreeMap<String, Vec<String>>);

impl Ratings {
    fn add(&mut self, country: Option<&str>, rating: Option<&str>) {
        let (Some(country), Some(rating)) = (country, rating.map(str::trim)) else {
            return;
        };
        if country.is_empty() || !is_rating(rating) {
            return;
        }
        let list = self.0.entry(country.to_ascii_uppercase()).or_default();
        if !list.iter().any(|r| r == rating) {
            list.push(rating.to_owned());
        }
    }

    /// From TMDB's `/movie/{id}/release_dates`.
    pub fn from_release_dates(v: &serde_json::Value) -> Self {
        let mut out = Self::default();
        for country in v["results"].as_array().into_iter().flatten() {
            for date in country["release_dates"].as_array().into_iter().flatten() {
                out.add(
                    country["iso_3166_1"].as_str(),
                    date["certification"].as_str(),
                );
            }
        }
        out
    }

    /// From TMDB's `/tv/{id}/content_ratings`.
    pub fn from_content_ratings(v: &serde_json::Value) -> Self {
        let mut out = Self::default();
        for country in v["results"].as_array().into_iter().flatten() {
            out.add(country["iso_3166_1"].as_str(), country["rating"].as_str());
        }
        out
    }
}

/// The country whose ratings come first for an app language: its own (`pt-BR` → BR), the
/// language's home country (`de` → DE), the US for English.
pub fn country_for(locale: &str) -> String {
    match locale.split_once(['-', '_']) {
        Some((_, region)) if region.len() == 2 => region.to_ascii_uppercase(),
        _ => match locale.to_ascii_lowercase().as_str() {
            "en" => "US".to_owned(),
            other if other.len() == 2 => other.to_ascii_uppercase(),
            _ => FALLBACK_COUNTRY.to_owned(),
        },
    }
}

/// Whether a kids profile may see a title with `ratings`, for the app language's `country`.
/// In a country, the strictest of its ratings decides (every one must be in its list). The
/// title must pass in `country` **and** in [`FALLBACK_COUNTRY`] whenever both rated it, so
/// choosing another language never loosens the filter; with one of them only, that one
/// decides; with neither, hidden.
pub fn for_children(ratings: &Ratings, country: &str) -> bool {
    let verdict = |c: &str| {
        // Ratings kept from before `NR` was left out still have it.
        let mut given = ratings.0.get(c)?.iter().filter(|r| is_rating(r)).peekable();
        given.peek()?;
        let allowed = FOR_CHILDREN
            .iter()
            .find(|(k, _)| *k == c)
            .map_or(&[][..], |(_, list)| *list);
        Some(given.all(|r| allowed.iter().any(|a| a.eq_ignore_ascii_case(r))))
    };
    match (verdict(country), verdict(FALLBACK_COUNTRY)) {
        (Some(here), Some(us)) => here && us,
        (Some(one), None) | (None, Some(one)) => one,
        (None, None) => false,
    }
}

/// The title a video belongs to, for deciding about it: a series' episode `tt123:1:2` is the
/// series `tt123`. Other ids stay as they are (`tmdb:1399:1:2` is read by its TMDB number;
/// ids TMDB can't know stay unknown, so hidden). A guess per format, never stored (ADR 0006).
pub fn title_of(video_id: &str) -> &str {
    match video_id.split_once(':') {
        Some((title, _)) if crate::tmdb::is_imdb(title) => title,
        _ => video_id,
    }
}

/// Whether the "Titles and posters in your language" switch (the interface's `ui` setting,
/// JSON, `localizedArt`) is on; it is unless the saved preferences say otherwise. A kids
/// profile depends on it: with it off, TMDB isn't asked and nothing is shown.
pub fn tmdb_switch_on(ui_setting: Option<&str>) -> bool {
    ui_setting
        .and_then(|raw| serde_json::from_str::<serde_json::Value>(raw).ok())
        .and_then(|v| v.get("localizedArt").and_then(serde_json::Value::as_bool))
        .unwrap_or(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn ratings(pairs: &[(&str, &str)]) -> Ratings {
        let mut r = Ratings::default();
        for (c, v) in pairs {
            r.add(Some(c), Some(v));
        }
        r
    }

    #[test]
    fn ratings_are_read_from_both_tmdb_shapes() {
        let movie = Ratings::from_release_dates(&json!({"id": 1, "results": [
            {"iso_3166_1": "BR", "release_dates": [{"certification": "L", "type": 3},
                                                     {"certification": "", "type": 4},
                                                     {"certification": "L", "type": 5}]},
            {"iso_3166_1": "US", "release_dates": [{"certification": "PG-13"}]},
            {"iso_3166_1": "XX", "release_dates": [{"certification": " "}]},
            {"release_dates": [{"certification": "G"}]}
        ]}));
        assert_eq!(movie, ratings(&[("BR", "L"), ("US", "PG-13")]));
        let tv = Ratings::from_content_ratings(&json!({"results": [
            {"iso_3166_1": "BR", "rating": "12"}, {"iso_3166_1": "US", "rating": "TV-Y7"},
            {"iso_3166_1": "DE"}
        ]}));
        assert_eq!(tv, ratings(&[("BR", "12"), ("US", "TV-Y7")]));
        assert_eq!(
            Ratings::from_content_ratings(&json!({})),
            Ratings::default()
        );
    }

    /// Both the language's country and the US must pass when both rated the title: a kid
    /// can't loosen the filter by picking another language.
    #[test]
    fn the_language_never_loosens_the_filter() {
        let r = ratings(&[("BR", "L"), ("US", "PG-13")]);
        for country in ["BR", "US", "ES", "DE"] {
            assert!(!for_children(&r, country), "{country}");
        }
        let both = ratings(&[("BR", "L"), ("US", "PG")]);
        assert!(for_children(&both, "BR") && for_children(&both, "US"));
        // The language's country can be stricter than the US.
        assert!(!for_children(&ratings(&[("BR", "12"), ("US", "PG")]), "BR"));
        assert!(!for_children(&ratings(&[("DE", "6"), ("US", "R")]), "DE"));
        // One of the two rated it: that one decides.
        assert!(for_children(&ratings(&[("US", "TV-G")]), "DE"));
        assert!(for_children(&ratings(&[("BR", "10")]), "BR"));
        assert!(
            !for_children(&ratings(&[("BR", "10")]), "FR"),
            "neither FR nor US rated it"
        );
    }

    #[test]
    fn the_strictest_rating_of_the_country_wins() {
        assert!(!for_children(&ratings(&[("BR", "L"), ("BR", "14")]), "BR"));
        assert!(for_children(&ratings(&[("BR", "L"), ("BR", "10")]), "BR"));
    }

    /// The certifications TMDB lists for Spain and Portugal, the "specially recommended for
    /// children" ones included: Toy Story is `Ai` and `A` in Spain, Encanto `7i`.
    #[test]
    fn ratings_recommended_for_children_are_for_children() {
        let toy_story = ratings(&[("ES", "Ai"), ("ES", "A"), ("US", "G")]);
        assert!(for_children(&toy_story, "ES"));
        assert!(for_children(&ratings(&[("ES", "7i"), ("US", "PG")]), "ES"));
        assert!(for_children(&ratings(&[("ES", "ERI")]), "ES"));
        assert!(for_children(&ratings(&[("PT", "Públicos")]), "PT"));
        // The US still has its say.
        assert!(!for_children(
            &ratings(&[("ES", "7i"), ("US", "PG-13")]),
            "ES"
        ));
        assert!(!for_children(&ratings(&[("ES", "Ai"), ("ES", "12")]), "ES"));
    }

    /// `NR` is TMDB's "no rating information": a country that says only that didn't rate the
    /// title. Ratings kept before this was known still have it.
    #[test]
    fn not_rated_is_no_rating() {
        let kept = |pairs: &[(&str, &str)]| {
            let mut r = Ratings::default();
            for (c, v) in pairs {
                r.0.entry((*c).into()).or_default().push((*v).into());
            }
            r
        };
        assert!(for_children(&kept(&[("BR", "L"), ("US", "NR")]), "BR"));
        assert!(for_children(&kept(&[("US", "nr"), ("US", "G")]), "US"));
        // It never lets anything in by itself, nor hides behind a stricter one.
        assert!(!for_children(&kept(&[("BR", "NR"), ("US", "NR")]), "BR"));
        assert!(!for_children(&kept(&[("US", "NR")]), "US"));
        assert!(!for_children(
            &kept(&[("BR", "L"), ("US", "NR"), ("US", "R")]),
            "BR"
        ));
        // Not kept at all from now on: such a title is asked about again in days, not a month.
        assert_eq!(ratings(&[("US", "NR"), ("ES", " nr ")]), Ratings::default());
    }

    /// Unknown is hidden: nothing rated, or rated only where nobody decides.
    #[test]
    fn titles_without_a_known_rating_are_hidden() {
        assert!(!for_children(&Ratings::default(), "BR"));
        assert!(!for_children(&ratings(&[("JP", "G")]), "BR"));
        // A country without a list of its own hides what it rated.
        assert!(!for_children(&ratings(&[("JP", "G")]), "JP"));
    }

    #[test]
    fn the_country_follows_the_app_language() {
        assert_eq!(country_for("pt-BR"), "BR");
        assert_eq!(country_for("es"), "ES");
        assert_eq!(country_for("de"), "DE");
        assert_eq!(country_for("fr"), "FR");
        assert_eq!(country_for("en"), "US");
        assert_eq!(country_for(""), "US");
    }

    #[test]
    fn an_episode_is_judged_by_its_series() {
        assert_eq!(title_of("tt0944947:1:2"), "tt0944947");
        assert_eq!(title_of("tt0944947"), "tt0944947");
        assert_eq!(title_of("tmdb:1399:1:2"), "tmdb:1399:1:2");
        assert_eq!(title_of("kitsu:1:2"), "kitsu:1:2");
        assert_eq!(title_of("ttx:1"), "ttx:1");
    }

    #[test]
    fn the_tmdb_switch_is_on_unless_turned_off() {
        assert!(tmdb_switch_on(None));
        assert!(tmdb_switch_on(Some("not json")));
        assert!(tmdb_switch_on(Some(r#"{"posterSize":"small"}"#)));
        assert!(tmdb_switch_on(Some(r#"{"localizedArt":true}"#)));
        assert!(!tmdb_switch_on(Some(r#"{"localizedArt":false}"#)));
    }
}
