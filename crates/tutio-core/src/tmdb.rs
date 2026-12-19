//! Titles, synopses, posters and logos in the app's language, from TMDB (themoviedb.org).
//!
//! Only official data in that language is taken: a title or synopsis from TMDB's translation for
//! the language (and for the country, when the app's language names one: pt-BR never takes
//! Portugal's titles), a poster or logo tagged with that language. Whatever is missing stays
//! `None`, and the app keeps the add-on's own value: never TMDB's English art in its place.
//!
//! Needs an API token (TMDB account → Settings → API). Without one Tutio shows the add-ons' data.

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result, redact};
use crate::types::{lenient_vec, or_default};

pub const API: &str = "https://api.themoviedb.org/3";
/// Image sizes: desktop rows show posters up to ~240 px wide (x2 on dense screens), logos
/// ~460 px. Phone posters are ~112 px wide: the smaller file halves their decoded memory.
#[cfg(not(target_os = "android"))]
const POSTER: &str = "https://image.tmdb.org/t/p/w500";
#[cfg(target_os = "android")]
const POSTER: &str = "https://image.tmdb.org/t/p/w342";
const LOGO: &str = "https://image.tmdb.org/t/p/w500";

/// What changes for one title in the app's language. All `None`: nothing official there.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Localized {
    pub name: Option<String>,
    pub description: Option<String>,
    pub poster: Option<String>,
    pub logo: Option<String>,
}

impl Localized {
    pub fn is_empty(&self) -> bool {
        self.name.is_none()
            && self.description.is_none()
            && self.poster.is_none()
            && self.logo.is_none()
    }
}

/// The app's language as TMDB tags it: `pt-BR` → `pt` in `BR` only; `es` → `es`, Spain first.
#[derive(Debug, Clone, PartialEq)]
pub struct Lang {
    /// ISO 639-1, lower case.
    pub language: String,
    /// ISO 3166-1, upper case: the preferred country.
    pub region: String,
    /// Only that country will do (the locale named one).
    pub strict: bool,
}

impl Lang {
    /// `None` for English: the add-ons (Cinemeta) already speak it.
    pub fn from_locale(locale: &str) -> Option<Lang> {
        let (language, region) = match locale.split_once(['-', '_']) {
            Some((l, r)) => (l.to_ascii_lowercase(), Some(r.to_ascii_uppercase())),
            None => (locale.to_ascii_lowercase(), None),
        };
        if language.len() != 2 || language == "en" {
            return None;
        }
        Some(match region {
            Some(region) => Lang {
                language,
                region,
                strict: true,
            },
            None => Lang {
                region: language.to_ascii_uppercase(),
                language,
                strict: false,
            },
        })
    }

    /// How well a translation or image tagged (`language`, `region`) fits: higher is better,
    /// `None` when it doesn't (another language, or another country when the country matters).
    fn fit(&self, language: Option<&str>, region: Option<&str>) -> Option<u8> {
        if language? != self.language {
            return None;
        }
        match region.filter(|r| !r.is_empty()) {
            Some(r) if r.eq_ignore_ascii_case(&self.region) => Some(2),
            Some(_) if self.strict => None,
            Some(_) => Some(0),
            // Images are often tagged by language only.
            None => Some(1),
        }
    }
}

/// `movie` → TMDB's `movie`, `series` → `tv`; nothing else has TMDB data.
pub fn media(kind: &str) -> Option<&'static str> {
    match kind {
        "movie" => Some("movie"),
        "series" | "tv" => Some("tv"),
        _ => None,
    }
}

// ---- wire shapes (only what is read; an odd field costs its own item, never the answer) ---------------------------------------------------------

#[derive(Debug, Default, Deserialize)]
pub struct Details {
    #[serde(default, deserialize_with = "or_default")]
    pub translations: Translations,
    #[serde(default, deserialize_with = "or_default")]
    pub images: Images,
}

#[derive(Debug, Default, Deserialize)]
pub struct Translations {
    #[serde(default, deserialize_with = "lenient_vec")]
    pub translations: Vec<Translation>,
}

#[derive(Debug, Default, Deserialize)]
pub struct Translation {
    #[serde(default)]
    pub iso_639_1: Option<String>,
    #[serde(default)]
    pub iso_3166_1: Option<String>,
    #[serde(default, deserialize_with = "or_default")]
    pub data: TranslationData,
}

#[derive(Debug, Default, Deserialize)]
pub struct TranslationData {
    /// Movies.
    #[serde(default)]
    pub title: Option<String>,
    /// Series.
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub overview: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
pub struct Images {
    #[serde(default, deserialize_with = "lenient_vec")]
    pub posters: Vec<Image>,
    #[serde(default, deserialize_with = "lenient_vec")]
    pub logos: Vec<Image>,
}

#[derive(Debug, Default, Deserialize)]
pub struct Image {
    #[serde(default)]
    pub file_path: Option<String>,
    #[serde(default)]
    pub iso_639_1: Option<String>,
    #[serde(default)]
    pub iso_3166_1: Option<String>,
    #[serde(default, deserialize_with = "or_default")]
    pub vote_average: f64,
    #[serde(default, deserialize_with = "or_default")]
    pub vote_count: u64,
}

#[derive(Debug, Default, Deserialize)]
struct Found {
    #[serde(default, deserialize_with = "lenient_vec")]
    movie_results: Vec<FoundItem>,
    #[serde(default, deserialize_with = "lenient_vec")]
    tv_results: Vec<FoundItem>,
}

#[derive(Debug, Deserialize)]
struct FoundItem {
    id: u64,
}

fn clean(s: Option<&String>) -> Option<String> {
    s.map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

/// The best translation field for `lang` (first by country fit, then TMDB's order).
fn best_text<'a>(
    list: &'a [Translation],
    lang: &Lang,
    field: impl Fn(&'a TranslationData) -> Option<&'a String>,
) -> Option<String> {
    list.iter()
        .filter_map(|t| {
            let fit = lang.fit(t.iso_639_1.as_deref(), t.iso_3166_1.as_deref())?;
            Some((fit, clean(field(&t.data))?))
        })
        // Stable: among equal fits the earlier one wins.
        .fold(None::<(u8, String)>, |best, (fit, text)| match best {
            Some((b, _)) if b >= fit => best,
            _ => Some((fit, text)),
        })
        .map(|(_, text)| text)
}

/// The best-voted image in `lang` (country fit first).
fn best_image(list: &[Image], lang: &Lang, base: &str) -> Option<String> {
    list.iter()
        .filter_map(|i| {
            let fit = lang.fit(i.iso_639_1.as_deref(), i.iso_3166_1.as_deref())?;
            let path = i.file_path.as_deref().filter(|p| p.starts_with('/'))?;
            Some((fit, i.vote_average, i.vote_count, path))
        })
        .max_by(|a, b| {
            (a.0, a.1, a.2)
                .partial_cmp(&(b.0, b.1, b.2))
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .map(|(_, _, _, path)| format!("{base}{path}"))
}

/// What a TMDB details answer offers in `lang`: only official data in that language.
pub fn pick(details: &Details, lang: &Lang) -> Localized {
    let t = &details.translations.translations;
    Localized {
        name: best_text(t, lang, |d| d.title.as_ref().or(d.name.as_ref())),
        description: best_text(t, lang, |d| d.overview.as_ref()),
        poster: best_image(&details.images.posters, lang, POSTER),
        logo: best_image(&details.images.logos, lang, LOGO),
    }
}

// ---- client ---------------------------------------------------------------------------------

/// A TMDB API client. The token is either the "API Read Access Token" (sent as a bearer
/// token) or the older 32-character "API Key" (sent as `api_key`).
#[derive(Clone)]
pub struct Tmdb {
    http: reqwest::Client,
    token: String,
    base: String,
}

impl std::fmt::Debug for Tmdb {
    // The token stays out of logs.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Tmdb")
            .field("base", &self.base)
            .finish_non_exhaustive()
    }
}

impl Tmdb {
    /// `None` when there is no token.
    pub fn new(http: reqwest::Client, token: &str) -> Option<Self> {
        let token = token.trim();
        (!token.is_empty()).then(|| Self {
            http,
            token: token.to_owned(),
            base: API.to_owned(),
        })
    }

    /// Another server (tests).
    pub fn with_base(mut self, base: &str) -> Self {
        self.base = base.trim_end_matches('/').to_owned();
        self
    }

    async fn get<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, &str)],
    ) -> Result<T> {
        let legacy_key =
            self.token.len() == 32 && self.token.bytes().all(|b| b.is_ascii_hexdigit());
        let mut full = url::Url::parse(&format!("{}{path}", self.base))
            .map_err(|_| Error::InvalidUrl(redact(&self.base)))?;
        {
            let mut pairs = full.query_pairs_mut();
            pairs.extend_pairs(query);
            if legacy_key {
                pairs.append_pair("api_key", &self.token);
            }
        }
        // Errors name the host only: the query may carry the key.
        let url = format!("{}{path}", self.base);
        let mut req = self.http.get(full);
        if !legacy_key {
            req = req.bearer_auth(&self.token);
        }
        let res = req.send().await.map_err(|e| Error::http(url.clone(), e))?;
        let status = res.status();
        if !status.is_success() {
            return Err(Error::Status(url, status.as_u16()));
        }
        let bytes = res.bytes().await.map_err(|e| Error::http(url.clone(), e))?;
        serde_json::from_slice(&bytes).map_err(|e| Error::Parse(url, e))
    }

    /// TMDB's id for an IMDb id (`tt…`) of this kind; `None` when TMDB doesn't know it.
    pub async fn find(&self, kind: &str, imdb: &str) -> Result<Option<u64>> {
        let Some(media) = media(kind) else {
            return Ok(None);
        };
        if !imdb.starts_with("tt") || !imdb[2..].bytes().all(|b| b.is_ascii_digit()) {
            return Ok(None);
        }
        let found: Found = self
            .get(&format!("/find/{imdb}"), &[("external_source", "imdb_id")])
            .await?;
        let list = if media == "movie" {
            found.movie_results
        } else {
            found.tv_results
        };
        Ok(list.first().map(|f| f.id))
    }

    /// The title's official name, synopsis, poster and logo in `lang` (one request).
    pub async fn localize(&self, kind: &str, id: u64, lang: &Lang) -> Result<Localized> {
        let Some(media) = media(kind) else {
            return Ok(Localized::default());
        };
        let details: Details = self
            .get(
                &format!("/{media}/{id}"),
                &[
                    ("append_to_response", "translations,images"),
                    ("include_image_language", lang.language.as_str()),
                ],
            )
            .await?;
        Ok(pick(&details, lang))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn details(v: serde_json::Value) -> Details {
        serde_json::from_value(v).unwrap()
    }

    fn pt_br() -> Lang {
        Lang::from_locale("pt-BR").unwrap()
    }

    /// One odd field (a `null` vote, an item of the wrong shape) costs that image or item,
    /// not the whole title's answer (which would also count as TMDB failing).
    #[test]
    fn odd_fields_cost_only_their_own_item() {
        let d = details(json!({
            "translations": { "translations": [
                { "iso_639_1": "pt", "iso_3166_1": "BR", "data": null },
                "junk",
                { "iso_639_1": "pt", "iso_3166_1": "BR", "data": { "title": "Esqueceram de Mim" } },
            ]},
            "images": { "posters": [
                { "file_path": "/pt.jpg", "iso_639_1": "pt", "vote_average": null, "vote_count": null },
                7,
            ], "logos": null },
        }));
        let l = pick(&d, &pt_br());
        assert_eq!(l.name.as_deref(), Some("Esqueceram de Mim"));
        assert!(l.poster.as_deref().is_some_and(|p| p.ends_with("/pt.jpg")));
        let f: Found = serde_json::from_value(
            json!({ "movie_results": [{ "title": "no id" }, { "id": 771 }] }),
        )
        .unwrap();
        assert_eq!(f.movie_results.first().map(|f| f.id), Some(771));
    }

    #[test]
    fn locales_map_to_tmdb_tags() {
        assert_eq!(
            pt_br(),
            Lang {
                language: "pt".into(),
                region: "BR".into(),
                strict: true
            }
        );
        assert_eq!(
            Lang::from_locale("es"),
            Some(Lang {
                language: "es".into(),
                region: "ES".into(),
                strict: false
            })
        );
        assert_eq!(Lang::from_locale("en"), None);
        assert_eq!(Lang::from_locale("en-US"), None);
        assert_eq!(Lang::from_locale(""), None);
    }

    #[test]
    fn brazil_takes_its_own_title_never_portugals() {
        let d = details(json!({ "translations": { "translations": [
            { "iso_639_1": "pt", "iso_3166_1": "PT", "data": { "title": "Sozinho em Casa", "overview": "PT" } },
            { "iso_639_1": "pt", "iso_3166_1": "BR", "data": { "title": "Esqueceram de Mim", "overview": "BR" } },
            { "iso_639_1": "es", "iso_3166_1": "ES", "data": { "title": "Solo en casa" } },
        ]}}));
        let l = pick(&d, &pt_br());
        assert_eq!(l.name.as_deref(), Some("Esqueceram de Mim"));
        assert_eq!(l.description.as_deref(), Some("BR"));
        let only_portugal = details(json!({ "translations": { "translations": [
            { "iso_639_1": "pt", "iso_3166_1": "PT", "data": { "title": "Sozinho em Casa" } },
        ]}}));
        assert_eq!(pick(&only_portugal, &pt_br()), Localized::default());
    }

    #[test]
    fn an_empty_translated_title_keeps_the_original() {
        // Translations often carry only a synopsis.
        let d = details(json!({ "translations": { "translations": [
            { "iso_639_1": "pt", "iso_3166_1": "BR", "data": { "title": "  ", "overview": "Sinopse" } },
        ]}}));
        let l = pick(&d, &pt_br());
        assert_eq!(l.name, None);
        assert_eq!(l.description.as_deref(), Some("Sinopse"));
    }

    #[test]
    fn series_titles_come_from_name() {
        let d = details(json!({ "translations": { "translations": [
            { "iso_639_1": "de", "iso_3166_1": "DE", "data": { "name": "Haus des Geldes" } },
        ]}}));
        assert_eq!(
            pick(&d, &Lang::from_locale("de").unwrap()).name.as_deref(),
            Some("Haus des Geldes")
        );
    }

    #[test]
    fn spanish_prefers_spain_but_takes_latin_america() {
        let es = Lang::from_locale("es").unwrap();
        let both = details(json!({ "translations": { "translations": [
            { "iso_639_1": "es", "iso_3166_1": "MX", "data": { "title": "Mi pobre angelito" } },
            { "iso_639_1": "es", "iso_3166_1": "ES", "data": { "title": "Solo en casa" } },
        ]}}));
        assert_eq!(pick(&both, &es).name.as_deref(), Some("Solo en casa"));
        let mexico = details(json!({ "translations": { "translations": [
            { "iso_639_1": "es", "iso_3166_1": "MX", "data": { "title": "Mi pobre angelito" } },
        ]}}));
        assert_eq!(
            pick(&mexico, &es).name.as_deref(),
            Some("Mi pobre angelito")
        );
    }

    #[test]
    fn art_only_in_the_language_best_voted_first() {
        let d = details(json!({ "images": {
            "posters": [
                { "file_path": "/en.jpg", "iso_639_1": "en", "vote_average": 9.0 },
                { "file_path": "/none.jpg", "iso_639_1": null, "vote_average": 9.0 },
                { "file_path": "/pt-low.jpg", "iso_639_1": "pt", "vote_average": 5.0 },
                { "file_path": "/pt-high.jpg", "iso_639_1": "pt", "vote_average": 5.5 },
            ],
            "logos": [{ "file_path": "/en-logo.png", "iso_639_1": "en", "vote_average": 5.0 }],
        }}));
        let l = pick(&d, &pt_br());
        assert_eq!(
            l.poster.as_deref(),
            Some("https://image.tmdb.org/t/p/w500/pt-high.jpg")
        );
        assert_eq!(
            l.logo, None,
            "no logo in Portuguese: the original one stays"
        );
    }

    #[test]
    fn art_from_another_country_is_left_out_when_the_country_matters() {
        let d = details(json!({ "images": { "posters": [
            { "file_path": "/pt-pt.jpg", "iso_639_1": "pt", "iso_3166_1": "PT", "vote_average": 9.0 },
            { "file_path": "/pt.jpg", "iso_639_1": "pt", "vote_average": 1.0 },
        ]}}));
        assert_eq!(
            pick(&d, &pt_br()).poster.as_deref(),
            Some("https://image.tmdb.org/t/p/w500/pt.jpg")
        );
    }

    mod http {
        use super::*;
        use wiremock::matchers::{header, method, path, query_param};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        async fn client(server: &MockServer, token: &str) -> Tmdb {
            Tmdb::new(reqwest::Client::new(), token)
                .unwrap()
                .with_base(&server.uri())
        }

        #[tokio::test]
        async fn finds_then_localizes_with_a_bearer_token() {
            let server = MockServer::start().await;
            Mock::given(method("GET"))
                .and(path("/find/tt0099785"))
                .and(query_param("external_source", "imdb_id"))
                .and(header("authorization", "Bearer eyJ.token"))
                .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                    "movie_results": [{ "id": 771 }], "tv_results": []
                })))
                .expect(1)
                .mount(&server)
                .await;
            Mock::given(method("GET"))
                .and(path("/movie/771"))
                .and(query_param("append_to_response", "translations,images"))
                .and(query_param("include_image_language", "pt"))
                .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                    "translations": { "translations": [
                        { "iso_639_1": "pt", "iso_3166_1": "BR", "data": { "title": "Esqueceram de Mim" } }
                    ]},
                    "images": { "posters": [{ "file_path": "/br.jpg", "iso_639_1": "pt" }], "logos": [] }
                })))
                .expect(1)
                .mount(&server)
                .await;
            let tmdb = client(&server, "eyJ.token").await;
            let id = tmdb.find("movie", "tt0099785").await.unwrap();
            assert_eq!(id, Some(771));
            let l = tmdb.localize("movie", 771, &pt_br()).await.unwrap();
            assert_eq!(l.name.as_deref(), Some("Esqueceram de Mim"));
            assert_eq!(
                l.poster.as_deref(),
                Some("https://image.tmdb.org/t/p/w500/br.jpg")
            );
        }

        #[tokio::test]
        async fn a_legacy_api_key_goes_in_the_query() {
            let server = MockServer::start().await;
            let key = "0123456789abcdef0123456789abcdef";
            Mock::given(method("GET"))
                .and(path("/find/tt1"))
                .and(query_param("api_key", key))
                .respond_with(
                    ResponseTemplate::new(200)
                        .set_body_json(json!({ "tv_results": [{ "id": 5 }] })),
                )
                .expect(1)
                .mount(&server)
                .await;
            let tmdb = client(&server, key).await;
            assert_eq!(tmdb.find("series", "tt1").await.unwrap(), Some(5));
        }

        #[tokio::test]
        async fn unknown_kinds_and_ids_ask_nothing() {
            let server = MockServer::start().await;
            let tmdb = client(&server, "t").await;
            assert_eq!(tmdb.find("channel", "tt1").await.unwrap(), None);
            assert_eq!(tmdb.find("movie", "kitsu:1").await.unwrap(), None);
            assert_eq!(
                tmdb.localize("channel", 1, &pt_br()).await.unwrap(),
                Localized::default()
            );
            assert!(server.received_requests().await.unwrap().is_empty());
        }

        #[tokio::test]
        async fn a_refused_token_is_an_error_not_an_empty_answer() {
            let server = MockServer::start().await;
            Mock::given(method("GET"))
                .respond_with(ResponseTemplate::new(401))
                .mount(&server)
                .await;
            let tmdb = client(&server, "bad").await;
            assert!(tmdb.find("movie", "tt1").await.is_err());
        }

        #[test]
        fn no_token_no_client() {
            assert!(Tmdb::new(reqwest::Client::new(), "  ").is_none());
        }
    }

    /// Against the real TMDB: `TUTIO_TMDB_TOKEN=… cargo test -p tutio-core tmdb -- --ignored`.
    #[tokio::test]
    #[ignore]
    async fn live_home_alone_in_brazilian_portuguese() {
        let token = std::env::var("TUTIO_TMDB_TOKEN").expect("set TUTIO_TMDB_TOKEN");
        let tmdb = Tmdb::new(reqwest::Client::new(), &token).unwrap();
        let id = tmdb
            .find("movie", "tt0099785")
            .await
            .unwrap()
            .expect("known to TMDB");
        let l = tmdb.localize("movie", id, &pt_br()).await.unwrap();
        assert_eq!(l.name.as_deref(), Some("Esqueceram de Mim"));
        println!("{l:#?}");
    }
}
