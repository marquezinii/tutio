//! Titles, synopses, posters and logos in the app's language, from TMDB (themoviedb.org).
//!
//! Only official data in that language is taken: a title or synopsis from TMDB's translation for
//! the language (and for the country, when the app's language names one: pt-BR never takes
//! Portugal's titles), a poster or logo tagged with that language. A translation that leaves
//! the title blank means the original one, when the title was made in that language. Whatever
//! is missing stays `None`, and the app keeps the add-on's own value: never TMDB's English art
//! in its place.
//!
//! Needs an API token (TMDB account → Settings → API). Without one Tutio shows the add-ons' data.

use serde::{Deserialize, Serialize};

use crate::clock::date_secs;
use crate::error::{Error, Result, redact};
use crate::rt::Limited;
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

/// A title's trailers on YouTube (their video keys), best first.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Trailers {
    /// In the app's language (dubbed or subtitled; English when the app speaks it).
    pub local: Vec<String>,
    /// In English, for an app in another language: what plays when the title has nothing in
    /// that language and its add-on sent no trailer of its own.
    pub other: Vec<String>,
}

/// Trailers kept per language: the first plays, the next ones stand in when YouTube refuses it
/// (some can't be played outside YouTube).
const MAX_TRAILERS: usize = 3;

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

/// `movie` → TMDB's `movie`, `series` → `tv`; nothing else has TMDB data (Stremio's own `tv`
/// type is live channels).
pub fn media(kind: &str) -> Option<&'static str> {
    match kind {
        "movie" => Some("movie"),
        "series" => Some("tv"),
        _ => None,
    }
}

/// Whether `id` is an IMDb title id (`tt` and digits), the only outside id TMDB is asked about.
pub fn is_imdb(id: &str) -> bool {
    id.strip_prefix("tt")
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

// ---- wire shapes (only what is read; an odd field costs its own item, never the answer) ---------------------------------------------------------

#[derive(Debug, Default, Deserialize)]
pub struct Details {
    /// ISO 639-1.
    #[serde(default, deserialize_with = "or_default")]
    pub original_language: Option<String>,
    /// Movies.
    #[serde(default, deserialize_with = "or_default")]
    pub original_title: Option<String>,
    /// Series.
    #[serde(default, deserialize_with = "or_default")]
    pub original_name: Option<String>,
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

#[derive(Debug, Default, Deserialize)]
pub struct Videos {
    #[serde(default, deserialize_with = "lenient_vec")]
    pub results: Vec<VideoItem>,
}

#[derive(Debug, Default, Deserialize)]
pub struct VideoItem {
    #[serde(default)]
    pub iso_639_1: Option<String>,
    #[serde(default)]
    pub iso_3166_1: Option<String>,
    #[serde(default)]
    pub key: Option<String>,
    #[serde(default)]
    pub site: Option<String>,
    #[serde(default, rename = "type")]
    pub kind: Option<String>,
    #[serde(default, deserialize_with = "or_default")]
    pub official: bool,
}

fn clean(s: Option<&str>) -> Option<String> {
    s.map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

/// The best translation field for `lang` (first by country fit, then TMDB's order).
fn best_text<'a>(
    list: &'a [Translation],
    lang: &Lang,
    field: impl Fn(&'a TranslationData) -> Option<&'a str>,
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
    // TMDB's editors leave a translated title blank when it is the original one. In another
    // language than the title's own, blank can also mean "never translated".
    let original = [&details.original_title, &details.original_name]
        .into_iter()
        .find_map(|n| n.as_deref())
        .filter(|_| details.original_language.as_deref() == Some(lang.language.as_str()));
    Localized {
        name: best_text(t, lang, |d| {
            [&d.title, &d.name]
                .into_iter()
                .filter_map(|n| n.as_deref())
                .find(|n| !n.trim().is_empty())
                .or(original)
        }),
        description: best_text(t, lang, |d| d.overview.as_deref()),
        poster: best_image(&details.images.posters, lang, POSTER),
        logo: best_image(&details.images.logos, lang, LOGO),
    }
}

/// A YouTube video id as YouTube writes them (it goes into an address: nothing else passes).
fn youtube_key(key: Option<&str>) -> Option<&str> {
    key.filter(|k| {
        (6..=20).contains(&k.len())
            && k.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    })
}

/// Trailers in `lang` (`None`: the app speaks English), then English ones: YouTube only,
/// trailers before teasers, the country's own and official ones first, otherwise TMDB's order.
pub fn pick_trailers(list: &[VideoItem], lang: Option<&Lang>) -> Trailers {
    let english = Lang {
        language: "en".into(),
        region: "US".into(),
        strict: false,
    };
    let best = |lang: &Lang, skip: &[String]| -> Vec<String> {
        let mut found: Vec<((u8, u8, bool), &str)> = list
            .iter()
            .filter(|v| {
                v.site
                    .as_deref()
                    .is_some_and(|s| s.eq_ignore_ascii_case("youtube"))
            })
            .filter_map(|v| {
                let fit = lang.fit(v.iso_639_1.as_deref(), v.iso_3166_1.as_deref())?;
                let kind = match v.kind.as_deref()? {
                    "Trailer" => 2,
                    "Teaser" => 1,
                    _ => return None,
                };
                let key = youtube_key(v.key.as_deref())?;
                Some(((kind, fit, v.official), key))
            })
            .filter(|(_, key)| !skip.iter().any(|s| s == key))
            .collect();
        // Stable: equal ones keep TMDB's order.
        found.sort_by_key(|f| std::cmp::Reverse(f.0));
        let mut keys: Vec<String> = Vec::new();
        for (_, key) in found {
            if !keys.iter().any(|k| k == key) && keys.len() < MAX_TRAILERS {
                keys.push(key.to_owned());
            }
        }
        keys
    };
    match lang {
        Some(lang) => {
            let local = best(lang, &[]);
            let other = best(&english, &local);
            Trailers { local, other }
        }
        None => Trailers {
            local: best(&english, &[]),
            other: Vec::new(),
        },
    }
}

// ---- people (cast and directors) -------------------------------------------------------------

/// Photos on a person's page.
const PHOTO: &str = "https://image.tmdb.org/t/p/w342";
/// Titles kept from a person's filmography: each costs a lookup of its IMDb id the first time.
pub const MAX_CREDITS: usize = 24;
/// TMDB genres that are people appearing as themselves: news, reality and talk shows.
const NOT_A_ROLE: [u32; 3] = [10763, 10764, 10767];

/// A name as compared across add-ons and TMDB: lower case, without accents, spaces or
/// punctuation ("J.J. Abrams" and "J. J. Abrams" are the same person).
pub fn same_name_key(name: &str) -> String {
    name.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' => 'a',
            'ç' | 'ć' | 'č' => 'c',
            'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ę' | 'ě' => 'e',
            'ì' | 'í' | 'î' | 'ï' | 'ī' | 'ı' => 'i',
            'ñ' | 'ń' | 'ň' => 'n',
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ő' => 'o',
            'ù' | 'ú' | 'û' | 'ü' | 'ū' | 'ů' | 'ű' => 'u',
            'ý' | 'ÿ' => 'y',
            'ś' | 'š' | 'ş' => 's',
            'ź' | 'ż' | 'ž' => 'z',
            'ł' => 'l',
            'ř' => 'r',
            'ď' => 'd',
            'ť' => 't',
            c => c,
        })
        .filter(|c| c.is_alphanumeric())
        .collect()
}

/// Someone credited on a title (`credits`, `aggregate_credits`, an episode's `guest_stars`)
/// or found by name.
#[derive(Debug, Deserialize)]
struct Credited {
    id: u64,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    original_name: Option<String>,
    /// Who they play in a movie, a season or an episode.
    #[serde(default, deserialize_with = "or_default")]
    character: Option<String>,
    /// Who they play across a whole series (`aggregate_credits`), and in how many episodes.
    #[serde(default, deserialize_with = "lenient_vec")]
    roles: Vec<Role>,
    #[serde(default, deserialize_with = "or_default")]
    total_episode_count: u32,
    #[serde(default, deserialize_with = "or_default")]
    profile_path: Option<String>,
    /// Their place in the billing: the lead is 0.
    #[serde(default, deserialize_with = "or_default")]
    order: Option<u32>,
}

#[derive(Debug, Default, Deserialize)]
struct Role {
    #[serde(default, deserialize_with = "or_default")]
    character: Option<String>,
    #[serde(default, deserialize_with = "or_default")]
    episode_count: u32,
}

/// A title's cast and crew: who plays whom, and finding a person by name.
#[derive(Debug, Default, Deserialize)]
pub struct Credits {
    #[serde(default, deserialize_with = "lenient_vec")]
    cast: Vec<Credited>,
    #[serde(default, deserialize_with = "lenient_vec")]
    crew: Vec<Credited>,
}

#[derive(Debug, Default, Deserialize)]
struct PeopleFound {
    #[serde(default, deserialize_with = "lenient_vec")]
    results: Vec<Credited>,
}

fn named<'a>(people: impl IntoIterator<Item = &'a Credited>, name: &str) -> Option<u64> {
    let key = same_name_key(name);
    if key.is_empty() {
        return None;
    }
    people.into_iter().find_map(|p| {
        [&p.name, &p.original_name]
            .into_iter()
            .flatten()
            .any(|n| same_name_key(n) == key)
            .then_some(p.id)
    })
}

/// TMDB's id for the person called `name` on a title: the cast first, then the crew.
pub fn find_person(credits: &Credits, name: &str) -> Option<u64> {
    named(credits.cast.iter().chain(&credits.crew), name)
}

/// A person's page as TMDB answers it (`/person/{id}` with its credits and translations).
#[derive(Debug, Default, Deserialize)]
pub struct PersonDetails {
    #[serde(default, deserialize_with = "or_default")]
    pub id: u64,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub biography: Option<String>,
    #[serde(default)]
    pub profile_path: Option<String>,
    #[serde(default)]
    pub known_for_department: Option<String>,
    #[serde(default)]
    pub birthday: Option<String>,
    #[serde(default)]
    pub deathday: Option<String>,
    #[serde(default)]
    pub place_of_birth: Option<String>,
    #[serde(default, deserialize_with = "or_default")]
    pub translations: PersonTranslations,
    #[serde(default, deserialize_with = "or_default")]
    pub combined_credits: CombinedCredits,
}

#[derive(Debug, Default, Deserialize)]
pub struct PersonTranslations {
    #[serde(default, deserialize_with = "lenient_vec")]
    pub translations: Vec<PersonTranslation>,
}

#[derive(Debug, Default, Deserialize)]
pub struct PersonTranslation {
    #[serde(default)]
    pub iso_639_1: Option<String>,
    #[serde(default)]
    pub iso_3166_1: Option<String>,
    #[serde(default, deserialize_with = "or_default")]
    pub data: PersonText,
}

#[derive(Debug, Default, Deserialize)]
pub struct PersonText {
    #[serde(default)]
    pub biography: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
pub struct CombinedCredits {
    #[serde(default, deserialize_with = "lenient_vec")]
    pub cast: Vec<CreditItem>,
    #[serde(default, deserialize_with = "lenient_vec")]
    pub crew: Vec<CreditItem>,
}

/// One title in a person's filmography.
#[derive(Debug, Default, Deserialize)]
pub struct CreditItem {
    pub id: u64,
    #[serde(default)]
    pub media_type: Option<String>,
    /// Movies.
    #[serde(default)]
    pub title: Option<String>,
    /// Series.
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub poster_path: Option<String>,
    #[serde(default)]
    pub release_date: Option<String>,
    #[serde(default)]
    pub first_air_date: Option<String>,
    #[serde(default)]
    pub character: Option<String>,
    #[serde(default)]
    pub job: Option<String>,
    #[serde(default, deserialize_with = "or_default")]
    pub vote_count: u64,
    #[serde(default, deserialize_with = "or_default")]
    pub popularity: f64,
    #[serde(default, deserialize_with = "lenient_vec")]
    pub genre_ids: Vec<u32>,
    #[serde(default, deserialize_with = "or_default")]
    pub adult: bool,
}

/// A person's page in the app: who they are and the titles they are known for, each known by
/// the IMDb id the add-ons use (a title without one is left out, never given a made-up id).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Person {
    pub id: u64,
    pub name: String,
    pub photo: Option<String>,
    /// In the app's language when TMDB has it, else in English: there is no add-on text to
    /// fall back to.
    pub bio: Option<String>,
    /// TMDB's `known_for_department` (`Acting`, `Directing`…).
    pub department: Option<String>,
    pub birthday: Option<String>,
    pub deathday: Option<String>,
    pub place_of_birth: Option<String>,
    pub credits: Vec<PersonCredit>,
}

/// One title of a person's filmography.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonCredit {
    /// The IMDb id (`tt…`), the one the add-ons know.
    pub id: String,
    /// `movie` or `series`, as the add-ons say.
    pub kind: String,
    pub tmdb_id: u64,
    pub name: String,
    pub poster: Option<String>,
    pub year: Option<String>,
}

/// A filmography title before its IMDb id is known.
#[derive(Debug, Clone, PartialEq)]
pub struct CreditCandidate {
    /// TMDB's `movie` or `tv`.
    pub media: &'static str,
    pub tmdb_id: u64,
    pub name: String,
    pub poster: Option<String>,
    pub year: Option<String>,
}

impl CreditCandidate {
    pub fn with_imdb(self, imdb: String) -> PersonCredit {
        PersonCredit {
            id: imdb,
            kind: if self.media == "tv" {
                "series"
            } else {
                "movie"
            }
            .to_owned(),
            tmdb_id: self.tmdb_id,
            name: self.name,
            poster: self.poster,
            year: self.year,
        }
    }
}

/// An IMDb id as IMDb writes them: anything else is no id.
pub fn imdb_id(s: Option<&str>) -> Option<String> {
    let s = s?.trim();
    is_imdb(s).then(|| s.to_owned())
}

/// Playing themselves (a talk show guest, a documentary's interviewee) isn't a role.
fn as_themselves(character: Option<&str>) -> bool {
    let c = character.unwrap_or("").trim().to_lowercase();
    ["self", "himself", "herself", "themselves"]
        .iter()
        .any(|w| c == *w || c.starts_with(&format!("{w} ")) || c.starts_with(&format!("{w},")))
}

/// What a person's page shows: the person, and the titles to look up (their roles and the
/// titles they directed or created, best known first, at most [`MAX_CREDITS`]). `lang`: the
/// app's language when it isn't English and titles are shown in it.
pub fn pick_person(details: &PersonDetails, lang: Option<&Lang>) -> (Person, Vec<CreditCandidate>) {
    let local_bio = lang.and_then(|lang| {
        let t = &details.translations.translations;
        t.iter()
            .filter_map(|t| {
                let fit = lang.fit(t.iso_639_1.as_deref(), t.iso_3166_1.as_deref())?;
                Some((fit, clean(t.data.biography.as_deref())?))
            })
            .fold(None::<(u8, String)>, |best, (fit, text)| match best {
                Some((b, _)) if b >= fit => best,
                _ => Some((fit, text)),
            })
            .map(|(_, text)| text)
    });
    let person = Person {
        id: details.id,
        name: clean(details.name.as_deref()).unwrap_or_default(),
        photo: details
            .profile_path
            .as_deref()
            .filter(|p| p.starts_with('/'))
            .map(|p| format!("{PHOTO}{p}")),
        bio: local_bio.or_else(|| clean(details.biography.as_deref())),
        department: clean(details.known_for_department.as_deref()),
        birthday: clean(details.birthday.as_deref()),
        deathday: clean(details.deathday.as_deref()),
        place_of_birth: clean(details.place_of_birth.as_deref()),
        credits: Vec::new(),
    };
    let roles = details
        .combined_credits
        .cast
        .iter()
        .filter(|c| !as_themselves(c.character.as_deref()));
    let made = details
        .combined_credits
        .crew
        .iter()
        .filter(|c| matches!(c.job.as_deref(), Some("Director" | "Creator")));
    let mut seen = std::collections::HashSet::new();
    let mut found: Vec<(&CreditItem, CreditCandidate)> = roles
        .chain(made)
        .filter(|c| !c.adult && !c.genre_ids.iter().any(|g| NOT_A_ROLE.contains(g)))
        .filter_map(|c| {
            let media = match c.media_type.as_deref()? {
                "movie" => "movie",
                "tv" => "tv",
                _ => return None,
            };
            seen.insert((media, c.id)).then_some(())?;
            let year = c
                .release_date
                .as_deref()
                .or(c.first_air_date.as_deref())
                .and_then(|d| d.get(..4))
                .filter(|y| y.bytes().all(|b| b.is_ascii_digit()))
                .map(str::to_owned);
            Some((
                c,
                CreditCandidate {
                    media,
                    tmdb_id: c.id,
                    name: clean(c.title.as_deref().or(c.name.as_deref()))?,
                    poster: c
                        .poster_path
                        .as_deref()
                        .filter(|p| p.starts_with('/'))
                        .map(|p| format!("{POSTER}{p}")),
                    year,
                },
            ))
        })
        .collect();
    // Best known first: most votes, then popularity; equal ones keep TMDB's order.
    found.sort_by(|(a, _), (b, _)| {
        b.vote_count.cmp(&a.vote_count).then(
            b.popularity
                .partial_cmp(&a.popularity)
                .unwrap_or(std::cmp::Ordering::Equal),
        )
    });
    let list = found
        .into_iter()
        .take(MAX_CREDITS)
        .map(|(_, c)| c)
        .collect();
    (person, list)
}

// ---- who is in a title (R-DESC-6) --------------------------------------------------------------

/// Faces in a list: drawn up to 64 px wide, so this holds on dense screens too.
const FACE: &str = "https://image.tmdb.org/t/p/w185";
/// People kept of a title's cast, and of an episode's guests: past these come the extras.
pub const MAX_CAST: usize = 30;
pub const MAX_GUESTS: usize = 20;

/// Someone in a title's cast.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CastMember {
    /// TMDB's id for the person: their page needs no search by name.
    pub id: u64,
    pub name: String,
    /// As TMDB writes it, in whatever language that is. `None`: playing themselves, or not
    /// filled in.
    pub character: Option<String>,
    pub photo: Option<String>,
}

/// Whose cast an answer lists: the title's (a movie, a whole series), or one season's.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CastOf {
    #[default]
    Title,
    Season,
}

/// Who is in a movie, a series or one of its episodes. Never who is on screen: nobody
/// publishes that.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TitleCast {
    /// This very episode's guests.
    pub guests: Vec<CastMember>,
    /// Everyone else, the leads first.
    pub cast: Vec<CastMember>,
    pub of: CastOf,
}

impl TitleCast {
    /// An episode's guests over its season's (or series') cast: nobody is listed twice.
    pub fn new(guests: &[CastMember], mut cast: Vec<CastMember>, of: CastOf) -> Self {
        cast.retain(|c| !guests.iter().any(|g| g.id == c.id));
        Self {
            guests: guests.to_vec(),
            cast,
            of,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.guests.is_empty() && self.cast.is_empty()
    }
}

/// An episode as the add-on numbers and dates it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EpisodeRef {
    pub season: u32,
    pub episode: u32,
    #[serde(default)]
    pub released: Option<String>,
}

/// A season as TMDB answers it with its credits (`append_to_response=credits`).
#[derive(Debug, Default, Deserialize)]
pub struct SeasonDetails {
    #[serde(default, deserialize_with = "lenient_vec")]
    episodes: Vec<EpisodeDetails>,
    #[serde(default, deserialize_with = "or_default")]
    credits: Credits,
}

#[derive(Debug, Deserialize)]
struct EpisodeDetails {
    episode_number: u32,
    #[serde(default, deserialize_with = "or_default")]
    air_date: Option<String>,
    #[serde(default, deserialize_with = "lenient_vec")]
    guest_stars: Vec<Credited>,
}

/// A season's cast and each episode's guests, as kept: one request serves the whole season.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SeasonCast {
    pub cast: Vec<CastMember>,
    pub episodes: Vec<EpisodeGuests>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct EpisodeGuests {
    pub episode: u32,
    /// The day it aired, where it aired (`2008-01-20`).
    pub aired: Option<String>,
    pub guests: Vec<CastMember>,
}

impl SeasonCast {
    /// TMDB lists guests for this episode number (they arrive days after it airs).
    pub fn has_guests(&self, episode: u32) -> bool {
        self.episodes
            .iter()
            .any(|e| e.episode == episode && !e.guests.is_empty())
    }

    /// The guests of the add-on's `episode`. Add-ons and TMDB don't always number alike, and
    /// the wrong episode's guests are worse than none: they show only when both date that
    /// number alike, and no other episode of the season fits the add-on's date better.
    pub fn guests(&self, episode: &EpisodeRef) -> &[CastMember] {
        let aired = |e: &EpisodeGuests| date_secs(e.aired.as_deref()?);
        let found = self.episodes.iter().find(|e| e.episode == episode.episode);
        let released = episode.released.as_deref().and_then(date_secs);
        let (Some(found), Some(released)) = (found, released) else {
            return &[];
        };
        let Some(day) = aired(found) else {
            return &[];
        };
        let off = |day: i64| (released - day).abs();
        let another_fits_better = self
            .episodes
            .iter()
            .filter_map(aired)
            .any(|other| off(other) < off(day));
        if same_airing(day, released) && !another_fits_better {
            &found.guests
        } else {
            &[]
        }
    }
}

/// Whether an add-on's date can be the day TMDB says it aired. TMDB has the day in the country
/// it aired in; add-ons have that day, or the moment in UTC: from 14 h before the day begins
/// there (Japan's evening) to 12 h after it ends (a night in the United States).
fn same_airing(day: i64, released: i64) -> bool {
    const HOUR: i64 = 3600;
    (-14 * HOUR..=36 * HOUR).contains(&(released - day))
}

/// What TMDB adds to a character in English: the name alone is right in every language.
const CHARACTER_NOTES: [&str; 5] = [
    "voice",
    "singing voice",
    "uncredited",
    "archive",
    "credit only",
];

/// "Woody (voice)" is Woody; "Self" is nobody's character.
fn character_name(raw: Option<&str>) -> Option<String> {
    let mut name = raw?.trim();
    while let Some((before, note)) = name.strip_suffix(')').and_then(|s| s.rsplit_once('(')) {
        let note = note.trim().to_lowercase();
        if !CHARACTER_NOTES.iter().any(|n| note.starts_with(n)) {
            break;
        }
        name = before.trim_end();
    }
    if as_themselves(Some(name)) {
        return None;
    }
    clean(Some(name))
}

/// At most `max` people, the best known on it first: across a series those in the most
/// episodes, otherwise (and among equals) in billing order. Each person once: someone credited
/// for two characters goes by the first.
fn faces(people: &[Credited], max: usize) -> Vec<CastMember> {
    let mut ranked: Vec<&Credited> = people.iter().collect();
    // Stable: equal ones keep TMDB's order.
    ranked.sort_by_key(|p| {
        (
            std::cmp::Reverse(p.total_episode_count),
            p.order.unwrap_or(u32::MAX),
        )
    });
    let mut list: Vec<CastMember> = Vec::new();
    for p in ranked {
        let Some(name) = clean(p.name.as_deref()).or_else(|| clean(p.original_name.as_deref()))
        else {
            continue;
        };
        // The character they played the longest (the first of equals).
        let main = p
            .roles
            .iter()
            .rev()
            .max_by_key(|r| r.episode_count)
            .and_then(|r| r.character.as_deref());
        let character = character_name(p.character.as_deref().or(main));
        if let Some(known) = list.iter_mut().find(|m| m.id == p.id) {
            known.character = known.character.take().or(character);
        } else if list.len() < max {
            list.push(CastMember {
                id: p.id,
                name,
                character,
                photo: p
                    .profile_path
                    .as_deref()
                    .filter(|p| p.starts_with('/'))
                    .map(|p| format!("{FACE}{p}")),
            });
        }
    }
    list
}

/// Who is in a movie or a whole series.
pub fn pick_cast(credits: &Credits) -> Vec<CastMember> {
    faces(&credits.cast, MAX_CAST)
}

/// A season's cast, and who came as a guest in each of its episodes.
pub fn pick_season(details: &SeasonDetails) -> SeasonCast {
    SeasonCast {
        cast: pick_cast(&details.credits),
        episodes: details
            .episodes
            .iter()
            .map(|e| EpisodeGuests {
                episode: e.episode_number,
                aired: clean(e.air_date.as_deref()),
                guests: faces(&e.guest_stars, MAX_GUESTS),
            })
            .collect(),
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
        // The address without its query, for errors: the query may carry the key.
        let url = format!("{}{path}", self.base);
        let mut full = url::Url::parse(&url).map_err(|_| Error::InvalidUrl(redact(&self.base)))?;
        {
            let mut pairs = full.query_pairs_mut();
            pairs.extend_pairs(query);
            if legacy_key {
                pairs.append_pair("api_key", &self.token);
            }
        }
        let mut req = self.http.get(full);
        if !legacy_key {
            req = req.bearer_auth(&self.token);
        }
        let res = req
            .limited()
            .send()
            .await
            .map_err(|e| Error::http(url.clone(), e))?;
        let status = res.status();
        if !status.is_success() {
            return Err(Error::Status(url, status.as_u16()));
        }
        let bytes = crate::addon::read_capped(res, &url, crate::addon::MAX_ADDON_BODY).await?;
        serde_json::from_slice(&bytes).map_err(|e| Error::Parse(url, e))
    }

    /// TMDB's id for an IMDb id ([`is_imdb`]) of this kind; `None` when TMDB doesn't know it.
    pub async fn find(&self, kind: &str, imdb: &str) -> Result<Option<u64>> {
        let Some(media) = media(kind) else {
            return Ok(None);
        };
        if !is_imdb(imdb) {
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

    /// The ratings TMDB knows for the title, in every country (one request): a movie's
    /// release certifications, a series' content ratings (`kids::for_children` reads them).
    pub async fn ratings(&self, kind: &str, id: u64) -> Result<crate::kids::Ratings> {
        Ok(match media(kind) {
            Some("movie") => crate::kids::Ratings::from_release_dates(
                &self.get(&format!("/movie/{id}/release_dates"), &[]).await?,
            ),
            Some(media) => crate::kids::Ratings::from_content_ratings(
                &self
                    .get(&format!("/{media}/{id}/content_ratings"), &[])
                    .await?,
            ),
            None => crate::kids::Ratings::default(),
        })
    }

    /// The title's trailers in `lang` (`None`: English) and in English (one request).
    pub async fn trailers(&self, kind: &str, id: u64, lang: Option<&Lang>) -> Result<Trailers> {
        let Some(media) = media(kind) else {
            return Ok(Trailers::default());
        };
        // A bare language means its home country to TMDB ("pt" is Portugal's videos only):
        // the country goes along, then the language's other countries, then English.
        let (language, languages) = match lang {
            Some(l) => (
                format!("{}-{}", l.language, l.region),
                format!("{}-{},{},en", l.language, l.region, l.language),
            ),
            None => ("en-US".to_owned(), "en".to_owned()),
        };
        let videos: Videos = self
            .get(
                &format!("/{media}/{id}/videos"),
                &[
                    ("language", language.as_str()),
                    ("include_video_language", languages.as_str()),
                ],
            )
            .await?;
        Ok(pick_trailers(&videos.results, lang))
    }

    /// Who is credited on a title (TMDB's `movie` or `series` id): `aggregate_credits` for a
    /// series, so every season's cast is there.
    pub async fn credits(&self, kind: &str, id: u64) -> Result<Credits> {
        match media(kind) {
            Some("movie") => self.get(&format!("/movie/{id}/credits"), &[]).await,
            Some(_) => self.get(&format!("/tv/{id}/aggregate_credits"), &[]).await,
            None => Ok(Credits::default()),
        }
    }

    /// A series' season with its cast and every episode's guests (one request).
    pub async fn season(&self, id: u64, season: u32) -> Result<SeasonDetails> {
        self.get(
            &format!("/tv/{id}/season/{season}"),
            &[("append_to_response", "credits")],
        )
        .await
    }

    /// TMDB's id for someone called `name`, when the title's credits don't have them: the best
    /// known person with exactly that name.
    pub async fn search_person(&self, name: &str) -> Result<Option<u64>> {
        if same_name_key(name).is_empty() {
            return Ok(None);
        }
        let found: PeopleFound = self
            .get(
                "/search/person",
                &[("query", name.trim()), ("include_adult", "false")],
            )
            .await?;
        Ok(named(&found.results, name))
    }

    /// A person's page with their filmography and the translations of their biography, in
    /// English (titles are shown in the app's language card by card, like everywhere else).
    pub async fn person(&self, id: u64) -> Result<PersonDetails> {
        self.get(
            &format!("/person/{id}"),
            &[
                ("language", "en-US"),
                ("append_to_response", "combined_credits,translations"),
            ],
        )
        .await
    }

    /// The IMDb id of TMDB's `movie` or `tv` title `id`; `None` when TMDB has none.
    pub async fn imdb_of(&self, media: &str, id: u64) -> Result<Option<String>> {
        #[derive(Default, Deserialize)]
        struct External {
            #[serde(default)]
            imdb_id: Option<String>,
        }
        if !matches!(media, "movie" | "tv") {
            return Ok(None);
        }
        let found: External = self
            .get(&format!("/{media}/{id}/external_ids"), &[])
            .await?;
        Ok(imdb_id(found.imdb_id.as_deref()))
    }
}

// ---- suggestions (the Discover page, R-DESC-5) ------------------------------------------------

/// Wide artwork behind the page's best match.
#[cfg(not(target_os = "android"))]
const BACKDROP: &str = "https://image.tmdb.org/t/p/w1280";
#[cfg(target_os = "android")]
const BACKDROP: &str = "https://image.tmdb.org/t/p/w780";

/// Titles read of a person's filmography, best known first.
const MAX_FILMOGRAPHY: usize = 40;

/// A title in one of TMDB's lists: recommendations, "discover", a person's credits.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Listed {
    pub id: u64,
    /// Movies.
    #[serde(default)]
    pub title: Option<String>,
    /// Series.
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub overview: Option<String>,
    #[serde(default)]
    pub poster_path: Option<String>,
    #[serde(default)]
    pub backdrop_path: Option<String>,
    #[serde(default, deserialize_with = "lenient_vec")]
    pub genre_ids: Vec<u32>,
    #[serde(default)]
    pub original_language: Option<String>,
    /// Read, not kept: only what is made of an answer needs it ([`Tmdb::collection`]).
    #[serde(default, skip_serializing)]
    pub original_title: Option<String>,
    #[serde(default)]
    pub release_date: Option<String>,
    #[serde(default)]
    pub first_air_date: Option<String>,
    #[serde(default, deserialize_with = "or_default")]
    pub vote_count: u64,
    #[serde(default, deserialize_with = "or_default")]
    pub adult: bool,
    /// `movie` or `tv`, in lists that mix them.
    #[serde(default)]
    pub media_type: Option<String>,
    /// In a person's credits: the role, or the job behind the camera.
    #[serde(default)]
    pub character: Option<String>,
    #[serde(default)]
    pub job: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct ListedPage {
    #[serde(default, deserialize_with = "lenient_vec")]
    results: Vec<Listed>,
}

#[derive(Debug, Default, Deserialize)]
struct ListedCredits {
    #[serde(default, deserialize_with = "lenient_vec")]
    cast: Vec<Listed>,
    #[serde(default, deserialize_with = "lenient_vec")]
    crew: Vec<Listed>,
}

impl Listed {
    /// The day it came out, as TMDB writes it (`2017-12-01`).
    pub fn released(&self) -> Option<&str> {
        let date = |d: &'_ Option<String>| d.as_deref().is_some_and(|d| !d.is_empty());
        if date(&self.release_date) {
            self.release_date.as_deref()
        } else {
            self.first_air_date.as_deref().filter(|d| !d.is_empty())
        }
    }

    /// The title as the add-ons describe theirs, known by `id`. TMDB's own score is left out:
    /// the cards show IMDb's; so are its genres, which are numbers here.
    pub fn preview(&self, media: &str, id: &str) -> Option<crate::types::MetaPreview> {
        let art = |path: &Option<String>, base: &str| {
            path.as_deref()
                .filter(|p| p.starts_with('/'))
                .map(|p| format!("{base}{p}"))
        };
        Some(crate::types::MetaPreview {
            id: id.to_owned(),
            kind: if media == "tv" { "series" } else { "movie" }.to_owned(),
            name: clean(self.title.as_deref().or(self.name.as_deref()))?,
            poster: art(&self.poster_path, POSTER),
            poster_shape: None,
            background: art(&self.backdrop_path, BACKDROP),
            logo: None,
            description: clean(self.overview.as_deref()),
            release_info: self.released().and_then(|d| d.get(..4)).map(str::to_owned),
            imdb_rating: None,
            genres: Vec::new(),
            moviedb_id: Some(self.id.to_string()),
        })
    }
}

/// What to ask TMDB's "discover" for: a kind of title, its genres, a decade, a language, how
/// long it may be.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Mix {
    /// `movie` or `series`.
    pub kind: String,
    /// TMDB's numbers; a title must have all of them.
    pub genres: Vec<u32>,
    /// Its first year (2010).
    pub decade: Option<u16>,
    /// ISO 639-1.
    pub language: Option<String>,
    /// No longer than this, in minutes, and no short either.
    pub max_minutes: Option<u32>,
}

/// Films shorter than this are shorts: nobody means one by "a film of at most 1h30".
const SHORT: &str = "50";

impl Tmdb {
    /// What TMDB recommends after a title.
    pub async fn recommendations(&self, kind: &str, id: u64) -> Result<Vec<Listed>> {
        let Some(media) = media(kind) else {
            return Ok(Vec::new());
        };
        let page: ListedPage = self
            .get(
                &format!("/{media}/{id}/recommendations"),
                &[("language", "en-US")],
            )
            .await?;
        Ok(page.results.into_iter().filter(|l| !l.adult).collect())
    }

    /// The best known titles of a mix.
    pub async fn discover(&self, mix: &Mix) -> Result<Vec<Listed>> {
        let Some(media) = media(&mix.kind) else {
            return Ok(Vec::new());
        };
        let genres: Vec<String> = mix.genres.iter().map(u32::to_string).collect();
        let genres = genres.join(",");
        let (from, to) = match media {
            "movie" => ("primary_release_date.gte", "primary_release_date.lte"),
            _ => ("first_air_date.gte", "first_air_date.lte"),
        };
        let years = mix
            .decade
            .map(|d| (format!("{d}-01-01"), format!("{}-12-31", d + 9)));
        let mut query = vec![
            ("language", "en-US"),
            ("include_adult", "false"),
            ("sort_by", "vote_count.desc"),
        ];
        if !genres.is_empty() {
            query.push(("with_genres", genres.as_str()));
        }
        if let Some((first, last)) = &years {
            query.push((from, first.as_str()));
            query.push((to, last.as_str()));
        }
        if let Some(language) = &mix.language {
            query.push(("with_original_language", language.as_str()));
        }
        let longest = mix.max_minutes.map(|m| m.to_string());
        if let Some(longest) = &longest {
            query.push(("with_runtime.gte", SHORT));
            query.push(("with_runtime.lte", longest.as_str()));
        }
        let page: ListedPage = self.get(&format!("/discover/{media}"), &query).await?;
        Ok(page.results.into_iter().filter(|l| !l.adult).collect())
    }

    /// The titles someone acts in, directed or created, best known first, with TMDB's kind of
    /// each: one entry per title, with the `character` when they are in it and the `job` when they
    /// are behind it. Shows where people are themselves are left out, as on the person's page.
    pub async fn filmography(&self, person: u64) -> Result<Vec<(String, Listed)>> {
        let credits: ListedCredits = self
            .get(
                &format!("/person/{person}/combined_credits"),
                &[("language", "en-US")],
            )
            .await?;
        let roles = credits
            .cast
            .into_iter()
            .filter(|c| !as_themselves(c.character.as_deref()));
        let made = credits
            .crew
            .into_iter()
            .filter(|c| matches!(c.job.as_deref(), Some("Director" | "Creator")));
        let mut all: Vec<(String, Listed)> = Vec::new();
        for c in roles
            .chain(made)
            .filter(|c| !c.adult && !c.genre_ids.iter().any(|g| NOT_A_ROLE.contains(g)))
        {
            let Some(media) = c.media_type.clone().filter(|m| m == "movie" || m == "tv") else {
                continue;
            };
            match all.iter_mut().find(|(m, l)| *m == media && l.id == c.id) {
                // In it and behind it, or twice behind it: one title that says so.
                Some((_, l)) if l.job.as_deref() != Some("Director") => {
                    l.job = c.job.or(l.job.take())
                }
                Some(_) => {}
                None => all.push((media, c)),
            }
        }
        all.sort_by_key(|(_, c)| std::cmp::Reverse(c.vote_count));
        all.truncate(MAX_FILMOGRAPHY);
        Ok(all)
    }
}

// ---- sagas (R-DESC-12) ------------------------------------------------------------------------

/// The language of the add-ons' own names, as TMDB writes it.
pub const ENGLISH: &str = "en-US";

/// Films under one name, as TMDB keeps them (the rules on them are [`crate::saga`]'s).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Collection {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default, deserialize_with = "lenient_vec")]
    pub parts: Vec<Listed>,
}

impl Tmdb {
    /// The collection the film is part of; `None` for a film on its own.
    pub async fn collection_of(&self, movie: u64) -> Result<Option<u64>> {
        #[derive(Deserialize)]
        struct Belongs {
            id: u64,
        }
        #[derive(Default, Deserialize)]
        struct Film {
            #[serde(default, deserialize_with = "or_default")]
            belongs_to_collection: Option<Belongs>,
        }
        let film: Film = self.get(&format!("/movie/{movie}"), &[]).await?;
        Ok(film.belongs_to_collection.map(|c| c.id))
    }

    /// A collection's films, in no order, named in `language` (`pt-BR`). Where TMDB has no name in
    /// it, a film comes with its original one ("ゴジラ"): the English names stand in (one more
    /// request), as add-ons have them.
    pub async fn collection(&self, id: u64, language: &str) -> Result<Collection> {
        let mut found = self.collection_in(id, language).await?;
        let nameless = |film: &Listed| {
            film.title == film.original_title
                && film
                    .original_language
                    .as_deref()
                    .is_some_and(|l| l != "en" && !language.starts_with(l))
        };
        if language == ENGLISH || (found.name.is_some() && !found.parts.iter().any(nameless)) {
            return Ok(found);
        }
        let english = self.collection_in(id, ENGLISH).await?;
        found.name = found.name.or(english.name);
        for film in found.parts.iter_mut().filter(|film| nameless(film)) {
            let same = english.parts.iter().find(|e| e.id == film.id);
            film.title = same.and_then(|e| e.title.clone()).or(film.title.take());
        }
        Ok(found)
    }

    async fn collection_in(&self, id: u64, language: &str) -> Result<Collection> {
        let mut found: Collection = self
            .get(&format!("/collection/{id}"), &[("language", language)])
            .await?;
        found.name = clean(found.name.as_deref());
        found.parts.retain(|film| !film.adult);
        Ok(found)
    }
}

// ---- how well known a title is (search) ------------------------------------------------------

/// What Search asks about a title, to put first the one most people mean.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Renown {
    /// TMDB's popularity (0: TMDB doesn't know the title).
    pub popularity: f64,
    /// Its name in the app's language and its original one: "la casa de papel" is Money Heist.
    pub names: Vec<String>,
}

/// A title in one of TMDB's lists, or its own page, as far as [`Renown`] needs.
#[derive(Debug, Default, Deserialize)]
struct RenownItem {
    id: u64,
    #[serde(default, deserialize_with = "or_default")]
    popularity: f64,
    /// Movies.
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    original_title: Option<String>,
    /// Series.
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    original_name: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct RenownFound {
    #[serde(default, deserialize_with = "lenient_vec")]
    movie_results: Vec<RenownItem>,
    #[serde(default, deserialize_with = "lenient_vec")]
    tv_results: Vec<RenownItem>,
}

impl From<RenownItem> for Renown {
    fn from(i: RenownItem) -> Self {
        let mut names: Vec<String> = Vec::new();
        for name in [i.title, i.name, i.original_title, i.original_name] {
            if let Some(name) = clean(name.as_deref())
                && !names.contains(&name)
            {
                names.push(name);
            }
        }
        Renown {
            popularity: i.popularity,
            names,
        }
    }
}

impl Tmdb {
    /// How well known the title with this IMDb id (`tt…`) is, and TMDB's id for it. TMDB gets
    /// the title's code and the language, like for its translated name: never what was typed.
    /// `None` when TMDB doesn't know the title.
    pub async fn renown_by_imdb(
        &self,
        kind: &str,
        imdb: &str,
        locale: &str,
    ) -> Result<Option<(u64, Renown)>> {
        let (Some(media), Some(imdb)) = (media(kind), imdb_id(Some(imdb))) else {
            return Ok(None);
        };
        let found: RenownFound = self
            .get(
                &format!("/find/{imdb}"),
                &[("external_source", "imdb_id"), ("language", locale)],
            )
            .await?;
        let list = if media == "movie" {
            found.movie_results
        } else {
            found.tv_results
        };
        Ok(list.into_iter().next().map(|i| (i.id, i.into())))
    }

    /// The same for TMDB's own id, as add-ons that use TMDB's ids send it.
    pub async fn renown(&self, kind: &str, id: u64, locale: &str) -> Result<Renown> {
        let Some(media) = media(kind) else {
            return Ok(Renown::default());
        };
        let item: RenownItem = self
            .get(&format!("/{media}/{id}"), &[("language", locale)])
            .await?;
        Ok(item.into())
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

    fn videos(v: serde_json::Value) -> Vec<VideoItem> {
        serde_json::from_value::<Videos>(v).unwrap().results
    }

    /// Brazil's own trailers first (trailers before teasers, official first), Portugal's never;
    /// English ones after, for when the add-on has none.
    #[test]
    fn trailers_in_the_apps_language_come_first() {
        let list = videos(json!({ "results": [
            { "iso_639_1": "en", "iso_3166_1": "US", "key": "enTrailer01", "site": "YouTube", "type": "Trailer", "official": true },
            { "iso_639_1": "pt", "iso_3166_1": "BR", "key": "ptTeaser001", "site": "YouTube", "type": "Teaser", "official": true },
            { "iso_639_1": "pt", "iso_3166_1": "PT", "key": "ptPortugal1", "site": "YouTube", "type": "Trailer", "official": true },
            { "iso_639_1": "pt", "iso_3166_1": "BR", "key": "ptFanMade01", "site": "YouTube", "type": "Trailer", "official": false },
            { "iso_639_1": "pt", "iso_3166_1": "BR", "key": "ptDublado01", "site": "YouTube", "type": "Trailer", "official": true },
            { "iso_639_1": "pt", "iso_3166_1": "BR", "key": "ptClip00001", "site": "YouTube", "type": "Clip", "official": true },
            { "iso_639_1": "pt", "iso_3166_1": "BR", "key": "vimeo123456", "site": "Vimeo", "type": "Trailer", "official": true },
            { "iso_639_1": "pt", "iso_3166_1": "BR", "key": "bad key&x=1", "site": "YouTube", "type": "Trailer", "official": true },
            "junk",
        ]}));
        let t = pick_trailers(&list, Some(&pt_br()));
        assert_eq!(t.local, ["ptDublado01", "ptFanMade01", "ptTeaser001"]);
        assert_eq!(t.other, ["enTrailer01"]);
        // An app in English gets the English ones as its own.
        let t = pick_trailers(&list, None);
        assert_eq!(t.local, ["enTrailer01"]);
        assert!(t.other.is_empty());
        assert_eq!(pick_trailers(&[], Some(&pt_br())), Trailers::default());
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

    /// TMDB's editors leave a translation's title blank when it is the original one: a film
    /// made in the app's language has its name in `original_title` alone.
    #[test]
    fn a_blank_title_in_the_titles_own_language_is_the_original_one() {
        let city = |translations: serde_json::Value| {
            details(json!({
                "original_language": "pt", "original_title": "Cidade de Deus",
                "translations": { "translations": translations },
            }))
        };
        let blank_in = |country: &str| json!({ "iso_639_1": "pt", "iso_3166_1": country, "data": { "title": "", "overview": "Sinopse" } });
        let l = pick(&city(json!([blank_in("BR")])), &pt_br());
        assert_eq!(l.name.as_deref(), Some("Cidade de Deus"));
        assert_eq!(l.description.as_deref(), Some("Sinopse"));
        // Nothing for Brazil: a film from Portugal keeps the add-on's name.
        assert_eq!(pick(&city(json!([blank_in("PT")])), &pt_br()).name, None);
        // Another original language: blank may mean "no official translation".
        let es = Lang::from_locale("es").unwrap();
        let spanish = json!([{ "iso_639_1": "es", "iso_3166_1": "ES", "data": { "title": "" } }]);
        assert_eq!(pick(&city(spanish), &es).name, None);
    }

    /// Spain's blank title is the original one, not a reason to take Mexico's.
    #[test]
    fn the_original_title_comes_before_another_countrys() {
        let show = details(json!({
            "original_language": "es", "original_name": "La casa de papel",
            "translations": { "translations": [
                { "iso_639_1": "es", "iso_3166_1": "MX", "data": { "name": "El gran atraco" } },
                { "iso_639_1": "es", "iso_3166_1": "ES", "data": { "name": "" } },
            ]},
        }));
        let es = Lang::from_locale("es").unwrap();
        assert_eq!(pick(&show, &es).name.as_deref(), Some("La casa de papel"));
        // An odd field costs only itself.
        let odd = details(json!({
            "original_language": 5, "original_title": ["x"],
            "translations": { "translations": [
                { "iso_639_1": "es", "iso_3166_1": "ES", "data": { "title": "Solo en casa" } },
            ]},
        }));
        assert_eq!(pick(&odd, &es).name.as_deref(), Some("Solo en casa"));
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

    /// Names match across add-ons and TMDB whatever the case, accents or initials' dots:
    /// the cast first, then the crew, by the credited or the original name.
    #[test]
    fn a_name_finds_its_person_in_the_credits() {
        let c: Credits = serde_json::from_value(json!({
            "cast": [
                { "id": 1, "name": "Penélope Cruz" },
                { "id": 2, "name": "Ken Watanabe", "original_name": "渡辺謙" },
                { "name": "no id" },
            ],
            "crew": [{ "id": 3, "name": "J. J. Abrams", "job": "Director" }],
        }))
        .unwrap();
        assert_eq!(find_person(&c, "Penelope Cruz"), Some(1));
        assert_eq!(find_person(&c, " penélope  CRUZ "), Some(1));
        assert_eq!(find_person(&c, "渡辺謙"), Some(2));
        assert_eq!(find_person(&c, "J.J. Abrams"), Some(3));
        assert_eq!(find_person(&c, "Someone Else"), None);
        assert_eq!(find_person(&c, " . "), None);
    }

    fn person_details(v: serde_json::Value) -> PersonDetails {
        serde_json::from_value(v).unwrap()
    }

    /// The filmography: roles and what they directed, best known first, without talk shows,
    /// playing themselves, adult titles, people or duplicates; series become `series`.
    #[test]
    fn the_filmography_keeps_roles_and_directing_best_known_first() {
        let d = person_details(json!({
            "id": 31, "name": "Tom Hanks", "profile_path": "/th.jpg",
            "biography": "Thomas Jeffrey Hanks is an actor.", "known_for_department": "Acting",
            "birthday": "1956-07-09", "place_of_birth": "Concord, California, USA",
            "combined_credits": {
                "cast": [
                    { "id": 13, "media_type": "movie", "title": "Forrest Gump", "poster_path": "/fg.jpg", "release_date": "1994-06-23", "character": "Forrest Gump", "vote_count": 27000 },
                    { "id": 862, "media_type": "movie", "title": "Toy Story", "release_date": "1995-10-30", "character": "Woody (voice)", "vote_count": 18000 },
                    { "id": 1, "media_type": "tv", "name": "The Late Show", "genre_ids": [10767], "character": "Guest", "vote_count": 99999 },
                    { "id": 2, "media_type": "movie", "title": "A Documentary", "character": "Self", "vote_count": 99998 },
                    { "id": 3, "media_type": "movie", "title": "Adult", "adult": true, "vote_count": 99997 },
                    { "id": 4, "media_type": "person", "name": "Nobody" },
                    { "id": 13, "media_type": "movie", "title": "Forrest Gump", "character": "Again", "vote_count": 27000 },
                    { "id": 4613, "media_type": "tv", "name": "Band of Brothers", "first_air_date": "2001-09-09", "character": "Narrator", "vote_count": 5000 },
                    "junk",
                ],
                "crew": [
                    { "id": 9591, "media_type": "movie", "title": "That Thing You Do!", "job": "Director", "release_date": "1996-10-04", "vote_count": 900 },
                    { "id": 13, "media_type": "movie", "title": "Forrest Gump", "job": "Director", "vote_count": 27000 },
                    { "id": 5, "media_type": "movie", "title": "Produced", "job": "Producer", "vote_count": 99996 },
                ],
            },
        }));
        let (p, list) = pick_person(&d, None);
        assert_eq!(p.name, "Tom Hanks");
        assert_eq!(
            p.photo.as_deref(),
            Some("https://image.tmdb.org/t/p/w342/th.jpg")
        );
        assert_eq!(p.bio.as_deref(), Some("Thomas Jeffrey Hanks is an actor."));
        assert_eq!(p.department.as_deref(), Some("Acting"));
        assert_eq!(p.birthday.as_deref(), Some("1956-07-09"));
        let names: Vec<&str> = list.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "Forrest Gump",
                "Toy Story",
                "Band of Brothers",
                "That Thing You Do!"
            ]
        );
        assert_eq!(list[0].year.as_deref(), Some("1994"));
        assert!(
            list[0]
                .poster
                .as_deref()
                .is_some_and(|p| p.ends_with("/fg.jpg"))
        );
        assert_eq!(list[2].media, "tv");
        let credit = list[2].clone().with_imdb("tt0185906".into());
        assert_eq!(
            (credit.kind.as_str(), credit.id.as_str()),
            ("series", "tt0185906")
        );
    }

    /// The biography in the app's language when TMDB has one (Brazil's, never Portugal's),
    /// else the English one.
    #[test]
    fn the_biography_is_in_the_apps_language_or_english() {
        let d = person_details(json!({
            "id": 1, "name": "Fernanda Montenegro", "biography": "A Brazilian actress.",
            "translations": { "translations": [
                { "iso_639_1": "pt", "iso_3166_1": "PT", "data": { "biography": "Uma atriz (PT)." } },
                { "iso_639_1": "pt", "iso_3166_1": "BR", "data": { "biography": "Uma atriz brasileira." } },
                { "iso_639_1": "de", "iso_3166_1": "DE", "data": { "biography": "  " } },
            ]},
        }));
        let bio = |lang: Option<Lang>| pick_person(&d, lang.as_ref()).0.bio;
        assert_eq!(bio(Some(pt_br())).as_deref(), Some("Uma atriz brasileira."));
        assert_eq!(
            bio(Lang::from_locale("de")).as_deref(),
            Some("A Brazilian actress.")
        );
        assert_eq!(bio(None).as_deref(), Some("A Brazilian actress."));
        assert_eq!(
            pick_person(&PersonDetails::default(), None).0,
            Person::default()
        );
    }

    fn credits(v: serde_json::Value) -> Credits {
        serde_json::from_value(v).unwrap()
    }

    fn names(list: &[CastMember]) -> Vec<&str> {
        list.iter().map(|m| m.name.as_str()).collect()
    }

    fn characters(list: &[CastMember]) -> Vec<Option<&str>> {
        list.iter().map(|m| m.character.as_deref()).collect()
    }

    /// A movie's cast is in billing order, each person once, with the character's name alone
    /// (TMDB's notes are in English) and nothing for people as themselves.
    #[test]
    fn a_movies_cast_is_in_billing_order_with_its_characters() {
        let c = credits(json!({
            "id": 862,
            "cast": [
                { "id": 12898, "name": "Tim Allen", "character": "Buzz Lightyear (voice)", "order": 1, "profile_path": null },
                { "id": 31, "name": "Tom Hanks", "character": "Woody (voice)", "order": 0, "profile_path": "/th.jpg" },
                { "id": 5, "name": "Unplaced", "character": "Man (with a hat)" },
                { "id": 7167, "name": "Don Rickles", "character": "  ", "order": 2 },
                { "id": 31, "name": "Tom Hanks", "character": "Another toy", "order": 3 },
                { "id": 8, "name": "John Ratzenberger", "character": "Self (archive footage)", "order": 4 },
                { "id": 9, "name": "", "original_name": "渡辺謙", "character": 7, "order": "5" },
                { "id": 10, "name": " " },
                { "name": "No id", "order": 0 },
                "junk",
            ],
            "crew": [{ "id": 7879, "name": "John Lasseter", "job": "Director" }],
        }));
        let list = pick_cast(&c);
        assert_eq!(
            names(&list),
            [
                "Tom Hanks",
                "Tim Allen",
                "Don Rickles",
                "John Ratzenberger",
                "Unplaced",
                "渡辺謙"
            ]
        );
        assert_eq!(
            characters(&list),
            [
                Some("Woody"),
                Some("Buzz Lightyear"),
                None,
                None,
                Some("Man (with a hat)"),
                None
            ]
        );
        assert_eq!(
            list[0].photo.as_deref(),
            Some("https://image.tmdb.org/t/p/w185/th.jpg")
        );
        assert_eq!(list[1].photo, None);
        assert_eq!(list[0].id, 31);
        // Finding a person by name still reads the same answer.
        assert_eq!(find_person(&c, "John Lasseter"), Some(7879));
    }

    /// Someone credited twice, first without a character, takes the other one's.
    #[test]
    fn a_person_credited_twice_is_listed_once() {
        let list = pick_cast(&credits(json!({ "cast": [
            { "id": 1, "name": "Ann", "character": "", "order": 0 },
            { "id": 2, "name": "Bo", "character": "Kit", "order": 1 },
            { "id": 1, "name": "Ann", "character": "Queen", "order": 2 },
        ]})));
        assert_eq!(names(&list), ["Ann", "Bo"]);
        assert_eq!(characters(&list), [Some("Queen"), Some("Kit")]);
    }

    /// Across a series, those in the most episodes come first (each season has its own
    /// billing), as the character they played the longest.
    #[test]
    fn a_series_cast_goes_by_episodes() {
        let list = pick_cast(&credits(json!({ "cast": [
            { "id": 1, "name": "One Night Lead", "order": 0, "total_episode_count": 1,
              "roles": [{ "character": "Stranger", "episode_count": 1 }] },
            { "id": 2, "name": "Iwan Rheon", "order": 9, "total_episode_count": 38, "roles": [
                { "character": "Ramsay Bolton", "episode_count": 18 },
                { "character": "Ramsay Snow", "episode_count": 20 },
            ]},
            { "id": 3, "name": "Emilia Clarke", "order": 6, "total_episode_count": 78,
              "roles": [{ "character": "Daenerys Targaryen", "episode_count": 78 }] },
            { "id": 4, "name": "Kit Harington", "order": 5, "total_episode_count": 78, "roles": null },
        ]})));
        assert_eq!(
            names(&list),
            [
                "Kit Harington",
                "Emilia Clarke",
                "Iwan Rheon",
                "One Night Lead"
            ]
        );
        assert_eq!(
            characters(&list),
            [
                None,
                Some("Daenerys Targaryen"),
                Some("Ramsay Snow"),
                Some("Stranger")
            ]
        );
    }

    #[test]
    fn a_cast_stops_at_its_limit() {
        let crowd: Vec<_> = (0..200u32)
            .map(|i| json!({ "id": i + 1, "name": format!("P{i}"), "order": i }))
            .collect();
        let season: SeasonDetails = serde_json::from_value(json!({
            "credits": { "cast": crowd },
            "episodes": [{ "episode_number": 1, "guest_stars": crowd }],
        }))
        .unwrap();
        let season = pick_season(&season);
        assert_eq!(season.cast.len(), MAX_CAST);
        assert_eq!(season.cast.last().unwrap().name, "P29");
        assert_eq!(season.episodes[0].guests.len(), MAX_GUESTS);
    }

    /// TMDB's season as its documentation shows it: the season's cast, and each episode's
    /// guests with the day it aired.
    fn a_season() -> SeasonCast {
        let details: SeasonDetails = serde_json::from_value(json!({
            "_id": "5256c89f19c2956ff6046d47", "air_date": "2011-04-17",
            "episodes": [
                { "air_date": "2011-04-17", "episode_number": 1, "season_number": 1, "crew": [], "guest_stars": [
                    { "character": "Benjen Stark", "credit_id": "5256c8b919c2956ff604836a", "order": 61,
                      "id": 119783, "name": "Joseph Mawle", "profile_path": "/1Ocb9v3h54beGVoJMm4w50UQhLf.jpg" },
                    { "character": "Waymar Royce", "order": 3, "id": 1223, "name": "Rob Ostlere", "profile_path": null },
                ]},
                { "air_date": "2011-04-24", "episode_number": 2, "guest_stars": [
                    { "character": "Mycah", "order": 1, "id": 77, "name": "Rhodri Hosking" },
                ]},
                { "air_date": null, "episode_number": 3, "guest_stars": [{ "id": 78, "name": "Undated" }] },
                { "air_date": "2011-05-08", "episode_number": 4, "guest_stars": null },
                { "air_date": "2011-05-15", "guest_stars": [] },
            ],
            "credits": { "cast": [
                { "character": "Tyrion Lannister", "order": 0, "id": 22970, "name": "Peter Dinklage" },
            ], "crew": [] },
        }))
        .unwrap();
        pick_season(&details)
    }

    fn episode(episode: u32, released: Option<&str>) -> EpisodeRef {
        EpisodeRef {
            season: 1,
            episode,
            released: released.map(str::to_owned),
        }
    }

    #[test]
    fn a_season_keeps_each_episodes_guests() {
        let s = a_season();
        assert_eq!(names(&s.cast), ["Peter Dinklage"]);
        // The episode without a number is left out.
        assert_eq!(s.episodes.len(), 4);
        assert!(s.has_guests(1));
        assert!(!s.has_guests(4), "aired, nobody listed yet");
        assert!(!s.has_guests(9), "not on TMDB yet");
        // As Cinemeta dates it: the night in the United States, in UTC.
        let guests = s.guests(&episode(1, Some("2011-04-18T05:00:00.000Z")));
        assert_eq!(names(guests), ["Rob Ostlere", "Joseph Mawle"]);
        assert_eq!(guests[1].character.as_deref(), Some("Benjen Stark"));
    }

    /// Add-ons don't always number as TMDB does: without the same date, no guests.
    #[test]
    fn guests_show_only_when_the_dates_agree() {
        let s = a_season();
        let shown = |n: u32, released: Option<&str>| !s.guests(&episode(n, released)).is_empty();
        assert!(shown(1, Some("2011-04-17")));
        assert!(shown(1, Some("2011-04-17T01:00:00Z")));
        // Japan's evening is still the day before in UTC.
        assert!(shown(2, Some("2011-04-23T15:30:00.000Z")));
        // A week off (a double first episode counted as one), another year, no date at all.
        assert!(!shown(2, Some("2011-04-17T05:00:00.000Z")));
        assert!(!shown(1, Some("2011-04-25T05:00:00.000Z")));
        assert!(!shown(1, Some("2001-01-31T22:00:00.000Z")));
        assert!(!shown(1, None));
        assert!(!shown(1, Some("soon")));
        assert!(!shown(3, Some("2011-05-01")), "TMDB has no date for it");
        assert!(!shown(9, Some("2011-04-17")));
    }

    /// A daily show one number off is a day off, which a time zone could explain: the episode
    /// that fits the date better says it is another numbering.
    #[test]
    fn a_daily_shows_other_numbering_is_noticed() {
        let guest = |id: u64| CastMember {
            id,
            name: format!("G{id}"),
            ..CastMember::default()
        };
        let s = SeasonCast {
            cast: vec![],
            episodes: (1..=5)
                .map(|n| EpisodeGuests {
                    episode: n,
                    aired: Some(format!("2024-03-0{n}")),
                    guests: vec![guest(u64::from(n))],
                })
                .collect(),
        };
        assert_eq!(names(s.guests(&episode(3, Some("2024-03-03")))), ["G3"]);
        assert!(s.guests(&episode(2, Some("2024-03-03"))).is_empty());
        assert!(s.guests(&episode(4, Some("2024-03-03"))).is_empty());
        // A season released in one day: the date fits them all, so the number decides.
        let mut at_once = s;
        for e in &mut at_once.episodes {
            e.aired = Some("2021-09-17".into());
        }
        let released = Some("2021-09-17T17:00:00.000Z");
        assert_eq!(names(at_once.guests(&episode(4, released))), ["G4"]);
    }

    /// Nobody is in both lists: a regular TMDB also counts as this episode's guest is a guest.
    #[test]
    fn nobody_is_listed_twice() {
        let person = |id: u64| CastMember {
            id,
            name: format!("P{id}"),
            ..CastMember::default()
        };
        let c = TitleCast::new(
            &[person(2)],
            vec![person(1), person(2), person(3)],
            CastOf::Season,
        );
        assert_eq!(names(&c.guests), ["P2"]);
        assert_eq!(names(&c.cast), ["P1", "P3"]);
        assert!(TitleCast::default().is_empty());
        // As the interface reads it.
        assert_eq!(
            serde_json::to_value(&c).unwrap()["of"],
            json!("season"),
            "types.ts names it so"
        );
    }

    #[test]
    fn imdb_ids_are_checked() {
        assert_eq!(imdb_id(Some(" tt0109830 ")).as_deref(), Some("tt0109830"));
        for bad in [None, Some(""), Some("tt"), Some("nm0000158"), Some("tt12a")] {
            assert_eq!(imdb_id(bad), None, "{bad:?}");
        }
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

        /// Series ask TMDB's `tv` videos, in the app's language and English at once.
        #[tokio::test]
        async fn trailers_ask_for_both_languages_in_one_request() {
            let server = MockServer::start().await;
            Mock::given(method("GET"))
                .and(path("/tv/1396/videos"))
                .and(query_param("language", "pt-BR"))
                .and(query_param("include_video_language", "pt-BR,pt,en"))
                .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "results": [
                    { "iso_639_1": "pt", "iso_3166_1": "BR", "key": "ptTrailer01", "site": "YouTube", "type": "Trailer" },
                    { "iso_639_1": "en", "iso_3166_1": "US", "key": "enTrailer01", "site": "YouTube", "type": "Trailer" },
                ]})))
                .expect(1)
                .mount(&server)
                .await;
            let tmdb = client(&server, "eyJ.token").await;
            let t = tmdb.trailers("series", 1396, Some(&pt_br())).await.unwrap();
            assert_eq!(t.local, ["ptTrailer01"]);
            assert_eq!(t.other, ["enTrailer01"]);
            // Nothing for kinds TMDB doesn't have, without asking.
            assert_eq!(
                tmdb.trailers("channel", 1, None).await.unwrap(),
                Trailers::default()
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

        /// A person: found in a series' credits (every season's), then their page in English
        /// with credits and translations in one request, then a title's IMDb id.
        #[tokio::test]
        async fn a_person_is_found_and_read() {
            let server = MockServer::start().await;
            Mock::given(method("GET"))
                .and(path("/tv/1396/aggregate_credits"))
                .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                    "cast": [{ "id": 17419, "name": "Bryan Cranston" }], "crew": []
                })))
                .expect(1)
                .mount(&server)
                .await;
            Mock::given(method("GET"))
                .and(path("/person/17419"))
                .and(query_param("language", "en-US"))
                .and(query_param("append_to_response", "combined_credits,translations"))
                .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                    "id": 17419, "name": "Bryan Cranston", "combined_credits": { "cast": [
                        { "id": 1396, "media_type": "tv", "name": "Breaking Bad", "character": "Walter White" }
                    ]}
                })))
                .expect(1)
                .mount(&server)
                .await;
            Mock::given(method("GET"))
                .and(path("/tv/1396/external_ids"))
                .respond_with(
                    ResponseTemplate::new(200).set_body_json(json!({ "imdb_id": "tt0903747" })),
                )
                .expect(1)
                .mount(&server)
                .await;
            Mock::given(method("GET"))
                .and(path("/search/person"))
                .and(query_param("query", "Aaron Paul"))
                .respond_with(
                    ResponseTemplate::new(200).set_body_json(json!({ "results": [
                        { "id": 9, "name": "Aaron Paulson" }, { "id": 84497, "name": "Aaron Paul" }
                    ]})),
                )
                .expect(1)
                .mount(&server)
                .await;
            let tmdb = client(&server, "eyJ.token").await;
            let credits = tmdb.credits("series", 1396).await.unwrap();
            let id = find_person(&credits, "Bryan Cranston").unwrap();
            let (p, list) = pick_person(&tmdb.person(id).await.unwrap(), None);
            assert_eq!(p.name, "Bryan Cranston");
            assert_eq!(list[0].media, "tv");
            assert_eq!(
                tmdb.imdb_of("tv", 1396).await.unwrap().as_deref(),
                Some("tt0903747")
            );
            assert_eq!(tmdb.search_person("Aaron Paul").await.unwrap(), Some(84497));
            // Nothing asked for what can't have an answer.
            assert_eq!(tmdb.imdb_of("person", 1).await.unwrap(), None);
            assert_eq!(tmdb.search_person(" ").await.unwrap(), None);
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
        // Made in Portuguese: TMDB leaves the Brazilian title blank.
        let l = tmdb.localize("movie", 598, &pt_br()).await.unwrap();
        assert_eq!(l.name.as_deref(), Some("Cidade de Deus"));
    }

    /// A big recent release has its trailer dubbed or subtitled for Brazil, and English ones.
    #[tokio::test]
    #[ignore]
    async fn live_trailers_in_brazilian_portuguese() {
        let token = std::env::var("TUTIO_TMDB_TOKEN").expect("set TUTIO_TMDB_TOKEN");
        let tmdb = Tmdb::new(reqwest::Client::new(), &token).unwrap();
        // Dune: Part Two.
        let id = tmdb
            .find("movie", "tt15239678")
            .await
            .unwrap()
            .expect("known to TMDB");
        let t = tmdb.trailers("movie", id, Some(&pt_br())).await.unwrap();
        println!("{t:#?}");
        // Its three Brazilian trailers (dubbed and subtitled), never Portugal's.
        assert!(!t.local.is_empty(), "no Brazilian trailer");
        assert!(!t.other.is_empty(), "no English trailer");
    }

    /// Real faces and characters, for a whole series and for one season with its episodes'
    /// guests: also that a season answers with its credits in the same request.
    #[tokio::test]
    #[ignore]
    async fn live_the_cast_of_a_series_and_of_its_first_season() {
        let token = std::env::var("TUTIO_TMDB_TOKEN").expect("set TUTIO_TMDB_TOKEN");
        let tmdb = Tmdb::new(reqwest::Client::new(), &token).unwrap();
        let id = tmdb
            .find("series", "tt0903747")
            .await
            .unwrap()
            .expect("Breaking Bad is known to TMDB");
        let season = pick_season(&tmdb.season(id, 1).await.unwrap());
        let whole = pick_cast(&tmdb.credits("series", id).await.unwrap());
        for cast in [&season.cast, &whole] {
            let lead = cast
                .iter()
                .find(|m| m.name == "Bryan Cranston")
                .expect("the lead is in the cast");
            println!("{lead:#?}");
            assert!(
                lead.character
                    .as_deref()
                    .is_some_and(|c| c.contains("Walter White"))
            );
            assert!(lead.photo.is_some(), "no photo");
        }
        assert!(season.has_guests(1), "no guests in the first episode");
    }

    /// What orders a search: how well known a title is, with its names.
    #[tokio::test]
    #[ignore]
    async fn live_how_well_known_a_series_is() {
        let token = std::env::var("TUTIO_TMDB_TOKEN").expect("set TUTIO_TMDB_TOKEN");
        let tmdb = Tmdb::new(reqwest::Client::new(), &token).unwrap();
        let (_, renown) = tmdb
            .renown_by_imdb("series", "tt0903747", "pt-BR")
            .await
            .unwrap()
            .expect("known to TMDB");
        println!("{renown:#?}");
        assert!(renown.popularity > 0.0);
        assert!(renown.names.iter().any(|n| n == "Breaking Bad"));
    }

    /// What Discover asks: titles like one, a list by genre and decade or language, and a
    /// person's titles.
    #[tokio::test]
    #[ignore]
    async fn live_what_discover_asks() {
        let token = std::env::var("TUTIO_TMDB_TOKEN").expect("set TUTIO_TMDB_TOKEN");
        let tmdb = Tmdb::new(reqwest::Client::new(), &token).unwrap();
        let id = tmdb.find("series", "tt0903747").await.unwrap();
        let id = id.expect("Breaking Bad is known to TMDB");
        let named = |l: &Listed| l.id > 0 && (l.title.is_some() || l.name.is_some());

        let alike = tmdb.recommendations("series", id).await.unwrap();
        assert!(!alike.is_empty() && alike.iter().all(named));
        assert!(alike.iter().any(|l| !l.genre_ids.is_empty()));

        let horror_of_the_80s = Mix {
            kind: "movie".into(),
            genres: vec![27],
            decade: Some(1980),
            ..Mix::default()
        };
        let list = tmdb.discover(&horror_of_the_80s).await.unwrap();
        println!("{:#?}", list.first());
        assert!(!list.is_empty() && list.iter().all(named));
        assert!(list.iter().all(|l| l.genre_ids.contains(&27)));
        let year = |l: &Listed| l.release_date.clone().unwrap_or_default();
        assert!(list.iter().all(|l| year(l).starts_with("198")));

        let in_korean = Mix {
            kind: "series".into(),
            language: Some("ko".into()),
            ..Mix::default()
        };
        let list = tmdb.discover(&in_korean).await.unwrap();
        assert!(!list.is_empty());
        assert!(
            list.iter()
                .all(|l| l.original_language.as_deref() == Some("ko"))
        );

        let cast = pick_cast(&tmdb.credits("series", id).await.unwrap());
        let lead = cast.iter().find(|m| m.name == "Bryan Cranston").unwrap();
        let theirs = tmdb.filmography(lead.id).await.unwrap();
        assert!(theirs.iter().any(|(media, l)| media == "tv" && l.id == id));
    }
}
