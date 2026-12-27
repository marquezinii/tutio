//! Stremio addon protocol (v3) data types.
//!
//! Real-world addons are inconsistent, so every type here is deliberately lenient:
//! unknown fields are ignored, optional fields default, and list items that fail to
//! parse are skipped instead of failing the whole response.

use serde::{Deserialize, Deserializer, Serialize, de::DeserializeOwned};

/// Deserialize a list, silently dropping items that do not match `T`. A lone value counts as
/// a list of one (`"genres": "Drama"`), and `null` or anything else as an empty list.
pub(crate) fn lenient_vec<'de, D, T>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned,
{
    Ok(match serde_json::Value::deserialize(deserializer)? {
        serde_json::Value::Array(items) => items
            .into_iter()
            .filter_map(|v| serde_json::from_value(v).ok())
            .collect(),
        serde_json::Value::Null => Vec::new(),
        one => serde_json::from_value(one).ok().into_iter().collect(),
    })
}

/// People's names: [`lenient_vec`] of them, each as [`plain`] text, the blank ones left out.
fn names<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
where
    D: Deserializer<'de>,
{
    let mut names: Vec<String> = lenient_vec(deserializer)?;
    for name in &mut names {
        *name = plain(name);
    }
    names.retain(|n| !n.is_empty());
    Ok(names)
}

/// A person's name as text: Cinemeta sends some with HTML in them ("Josh O&apos;Connor"). It is
/// shown, searched for and compared with TMDB's.
fn plain(name: &str) -> String {
    let mut name = name.trim().to_owned();
    for (code, text) in [
        ("&apos;", "'"),
        ("&#39;", "'"),
        ("&quot;", "\""),
        ("&amp;", "&"),
    ] {
        if name.contains(code) {
            name = name.replace(code, text);
        }
    }
    name
}

/// Optional text: a string (empty counts as missing) or a number; `null`, objects and lists
/// are taken as missing instead of failing the whole item.
fn text<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(as_text(serde_json::Value::deserialize(deserializer)?))
}

/// A JSON value as text: a string that isn't blank, or a number.
fn as_text(value: serde_json::Value) -> Option<String> {
    match value {
        serde_json::Value::String(s) if !s.trim().is_empty() => Some(s),
        serde_json::Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

/// Text that must be there but may come as `null`.
fn text_or_empty<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(text(deserializer)?.unwrap_or_default())
}

/// An address or a torrent's hash, without the spaces some add-ons leave around it: what is
/// checked ([`is_web_url`]) is then exactly what the player gets.
fn address<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(text(deserializer)?.map(|s| s.trim().to_owned()))
}

/// [`address`], for one that must be there.
fn required_address<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(String::deserialize(deserializer)?.trim().to_owned())
}

/// `true`/`false`, `"true"`, `1`: anything else is `false`.
fn flag<'de, D>(deserializer: D) -> Result<bool, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(match serde_json::Value::deserialize(deserializer)? {
        serde_json::Value::Bool(b) => b,
        serde_json::Value::String(s) => s.eq_ignore_ascii_case("true") || s == "1",
        serde_json::Value::Number(n) => n.as_u64() == Some(1),
        _ => false,
    })
}

/// A nested object that falls back to its default when it doesn't parse.
pub(crate) fn or_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned + Default,
{
    Ok(serde_json::from_value(serde_json::Value::deserialize(deserializer)?).unwrap_or_default())
}

/// A count, however it was written: `2`, `2.0` (some languages write every number so). Not a
/// negative one.
fn count(n: &serde_json::Number) -> Option<u64> {
    let whole = || n.as_f64().filter(|f| *f >= 0.0).map(|f| f as u64);
    n.as_u64().or_else(whole)
}

fn u64_lenient<'de, D>(deserializer: D) -> Result<Option<u64>, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(match serde_json::Value::deserialize(deserializer)? {
        serde_json::Value::Number(n) => count(&n),
        serde_json::Value::String(s) => s.trim().parse().ok(),
        _ => None,
    })
}

/// Accept a string or a number (some addons send `imdbRating` / `season` as either).
fn string_or_number<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(
        match Option::<serde_json::Value>::deserialize(deserializer)? {
            Some(serde_json::Value::String(s)) if !s.is_empty() => Some(s),
            Some(serde_json::Value::Number(n)) => Some(n.to_string()),
            _ => None,
        },
    )
}

fn u32_lenient<'de, D>(deserializer: D) -> Result<Option<u32>, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(
        match Option::<serde_json::Value>::deserialize(deserializer)? {
            // Half an episode is no episode's number: 12.5 (a recap between two) stays unnumbered.
            Some(serde_json::Value::Number(n)) if n.as_f64().is_none_or(|f| f.fract() == 0.0) => {
                count(&n).and_then(|n| u32::try_from(n).ok())
            }
            Some(serde_json::Value::String(s)) => s.trim().parse().ok(),
            _ => None,
        },
    )
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    pub id: String,
    #[serde(default, deserialize_with = "text_or_empty")]
    pub version: String,
    pub name: String,
    #[serde(default, deserialize_with = "text")]
    pub description: Option<String>,
    #[serde(default, deserialize_with = "text")]
    pub logo: Option<String>,
    #[serde(default, deserialize_with = "text")]
    pub background: Option<String>,
    #[serde(default, deserialize_with = "lenient_vec")]
    pub types: Vec<String>,
    #[serde(default, deserialize_with = "lenient_vec")]
    pub resources: Vec<ManifestResource>,
    #[serde(default, deserialize_with = "lenient_vec")]
    pub catalogs: Vec<ManifestCatalog>,
    #[serde(default, deserialize_with = "text_list")]
    pub id_prefixes: Option<Vec<String>>,
    /// Hints are optional: `null` or odd values must not stop the add-on from installing.
    #[serde(default, deserialize_with = "or_default")]
    pub behavior_hints: ManifestBehaviorHints,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ManifestBehaviorHints {
    #[serde(default, deserialize_with = "flag")]
    pub adult: bool,
    #[serde(default, deserialize_with = "flag")]
    pub p2p: bool,
    #[serde(default, deserialize_with = "flag")]
    pub configurable: bool,
    #[serde(default, deserialize_with = "flag")]
    pub configuration_required: bool,
}

/// A list of options as text: numbers (years) count as text and other items are dropped. What
/// isn't a list of text at all (`null`, an object, a list of objects) is no list, like a missing
/// one: read as an empty list of types or id prefixes, it would say the add-on answers nothing.
fn text_list<'de, D>(deserializer: D) -> Result<Option<Vec<String>>, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(match serde_json::Value::deserialize(deserializer)? {
        serde_json::Value::Array(items) => {
            let sent = items.len();
            let texts: Vec<String> = items.into_iter().filter_map(as_text).collect();
            (sent == 0 || !texts.is_empty()).then_some(texts)
        }
        one => as_text(one).map(|text| vec![text]),
    })
}

/// Only web addresses can be played. A `file:` path, a Windows share or a relative path from
/// an add-on is no link at all (and would make the system open local files). To the letter: a
/// player given ` http://…` with a space in front reads it as a file's path.
pub fn is_web_url(url: &str) -> bool {
    starts_with_scheme(url, "http://") || starts_with_scheme(url, "https://")
}

/// Whether `url` starts with `scheme` (ASCII), in any case.
fn starts_with_scheme(url: &str, scheme: &str) -> bool {
    url.get(..scheme.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(scheme))
}

/// A resource is either a bare name (`"stream"`) or an object with its own filters.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(untagged)]
pub enum ManifestResource {
    Short(String),
    Full {
        name: String,
        #[serde(default, deserialize_with = "text_list")]
        types: Option<Vec<String>>,
        #[serde(default, rename = "idPrefixes", deserialize_with = "text_list")]
        id_prefixes: Option<Vec<String>>,
    },
}

impl ManifestResource {
    pub fn name(&self) -> &str {
        match self {
            Self::Short(name) | Self::Full { name, .. } => name,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ManifestCatalog {
    #[serde(rename = "type")]
    pub kind: String,
    pub id: String,
    #[serde(default, deserialize_with = "text")]
    pub name: Option<String>,
    #[serde(default, deserialize_with = "lenient_vec")]
    pub extra: Vec<ExtraProp>,
    /// Legacy (pre-`extra`) way of declaring required extras.
    #[serde(default, deserialize_with = "lenient_vec")]
    pub extra_required: Vec<String>,
    /// Legacy (pre-`extra`) way of declaring supported extras.
    #[serde(default, deserialize_with = "lenient_vec")]
    pub extra_supported: Vec<String>,
}

impl ManifestCatalog {
    /// Whether the catalog can be shown without any extra (e.g. on the home board).
    pub fn is_browsable(&self) -> bool {
        !self.extra.iter().any(|e| e.is_required) && self.extra_required.is_empty()
    }

    pub fn supports_extra(&self, name: &str) -> bool {
        self.extra.iter().any(|e| e.name == name) || self.extra_supported.iter().any(|e| e == name)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ExtraProp {
    pub name: String,
    /// Read leniently: an extra dropped for an odd value would make a catalog that needs a
    /// genre look browsable, and its row would fail on the home screen.
    #[serde(default, deserialize_with = "flag")]
    pub is_required: bool,
    #[serde(default, deserialize_with = "text_list")]
    pub options: Option<Vec<String>>,
    #[serde(default, deserialize_with = "u32_lenient")]
    pub options_limit: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", from = "MetaPreviewRaw")]
pub struct MetaPreview {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub name: String,
    pub poster: Option<String>,
    pub poster_shape: Option<String>,
    pub background: Option<String>,
    pub logo: Option<String>,
    pub description: Option<String>,
    pub release_info: Option<String>,
    pub imdb_rating: Option<String>,
    pub genres: Vec<String>,
    /// The title's TMDB id when the add-on sends it (Cinemeta does, as `moviedb_id`): it spares
    /// a lookup when showing the title in the app's language. Written as `moviedbId`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub moviedb_id: Option<String>,
}

/// Wire shape of a [`MetaPreview`]. The TMDB id comes as `moviedb_id` from Cinemeta and as
/// `moviedbId` from Tutio's own cache; an answer carrying both must not fail as a duplicate
/// field (that would cost a catalog item, or a whole title page), so each is read apart.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MetaPreviewRaw {
    id: String,
    #[serde(rename = "type")]
    kind: String,
    #[serde(default, deserialize_with = "text_or_empty")]
    name: String,
    #[serde(default, deserialize_with = "text")]
    poster: Option<String>,
    #[serde(default, deserialize_with = "text")]
    poster_shape: Option<String>,
    #[serde(default, deserialize_with = "text")]
    background: Option<String>,
    #[serde(default, deserialize_with = "text")]
    logo: Option<String>,
    #[serde(default, deserialize_with = "text")]
    description: Option<String>,
    #[serde(default, deserialize_with = "string_or_number")]
    release_info: Option<String>,
    #[serde(default, deserialize_with = "string_or_number")]
    imdb_rating: Option<String>,
    #[serde(default, deserialize_with = "lenient_vec")]
    genres: Vec<String>,
    #[serde(default, deserialize_with = "string_or_number")]
    moviedb_id: Option<String>,
    #[serde(default, rename = "moviedb_id", deserialize_with = "string_or_number")]
    moviedb_id_snake: Option<String>,
}

/// Whether a rating is one: the protocol's number up to 10. Some add-ons say "N/A", or "0.0" for
/// a title nobody voted on, which would read as a terrible score.
fn is_rating(text: &str) -> bool {
    let score = text.trim().replace(',', ".").parse::<f32>();
    score.is_ok_and(|score| score > 0.0 && score <= 10.0)
}

impl From<MetaPreviewRaw> for MetaPreview {
    fn from(r: MetaPreviewRaw) -> Self {
        Self {
            id: r.id,
            kind: r.kind,
            name: r.name,
            poster: r.poster,
            poster_shape: r.poster_shape,
            background: r.background,
            logo: r.logo,
            description: r.description,
            release_info: r.release_info,
            imdb_rating: r.imdb_rating.filter(|r| is_rating(r)),
            genres: r.genres,
            moviedb_id: r.moviedb_id.or(r.moviedb_id_snake),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Meta {
    #[serde(flatten)]
    pub preview: MetaPreview,
    #[serde(default, deserialize_with = "string_or_number")]
    pub runtime: Option<String>,
    #[serde(default, deserialize_with = "names")]
    pub cast: Vec<String>,
    #[serde(default, deserialize_with = "names")]
    pub director: Vec<String>,
    #[serde(default, deserialize_with = "lenient_vec")]
    pub videos: Vec<Video>,
    #[serde(default, deserialize_with = "lenient_vec")]
    pub trailer_streams: Vec<Stream>,
    /// Where it was made, as the add-on writes it ("South Korea", "Germany, United States").
    #[serde(
        default,
        deserialize_with = "text",
        skip_serializing_if = "Option::is_none"
    )]
    pub country: Option<String>,
    /// The day it came out or will, as the add-on writes it (Cinemeta's lists have it too).
    #[serde(
        default,
        deserialize_with = "text",
        skip_serializing_if = "Option::is_none"
    )]
    pub released: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", from = "VideoRaw")]
pub struct Video {
    pub id: String,
    pub title: Option<String>,
    pub released: Option<String>,
    pub season: Option<u32>,
    pub episode: Option<u32>,
    pub thumbnail: Option<String>,
    pub overview: Option<String>,
}

/// Wire shape of a video. Addons disagree on names and Cinemeta sends several of
/// them at once (`episode` *and* `number`, `overview` *and* `description`), so
/// every variant is read separately and merged.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct VideoRaw {
    id: String,
    #[serde(default, deserialize_with = "text")]
    title: Option<String>,
    #[serde(default, deserialize_with = "text")]
    name: Option<String>,
    #[serde(default, deserialize_with = "text")]
    released: Option<String>,
    #[serde(default, deserialize_with = "u32_lenient")]
    season: Option<u32>,
    #[serde(default, deserialize_with = "u32_lenient")]
    episode: Option<u32>,
    #[serde(default, deserialize_with = "u32_lenient")]
    number: Option<u32>,
    #[serde(default, deserialize_with = "text")]
    thumbnail: Option<String>,
    #[serde(default, deserialize_with = "text")]
    overview: Option<String>,
    #[serde(default, deserialize_with = "text")]
    description: Option<String>,
}

impl From<VideoRaw> for Video {
    fn from(r: VideoRaw) -> Self {
        Self {
            id: r.id,
            title: r.title.or(r.name),
            released: r.released,
            season: r.season,
            episode: r.episode.or(r.number),
            thumbnail: r.thumbnail,
            overview: r.overview.or(r.description),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Stream {
    #[serde(default, deserialize_with = "address")]
    pub url: Option<String>,
    #[serde(default, deserialize_with = "text")]
    pub yt_id: Option<String>,
    #[serde(default, deserialize_with = "address")]
    pub info_hash: Option<String>,
    #[serde(default, deserialize_with = "u32_lenient")]
    pub file_idx: Option<u32>,
    #[serde(default, deserialize_with = "text")]
    pub external_url: Option<String>,
    #[serde(default, deserialize_with = "text")]
    pub name: Option<String>,
    #[serde(default, deserialize_with = "text")]
    pub title: Option<String>,
    #[serde(default, deserialize_with = "text")]
    pub description: Option<String>,
    /// Extra trackers / DHT hints for torrent streams (`tracker:<url>`, `dht:<hash>`).
    #[serde(default, deserialize_with = "lenient_vec")]
    pub sources: Vec<String>,
    #[serde(default, deserialize_with = "lenient_vec")]
    pub subtitles: Vec<Subtitle>,
    #[serde(default, deserialize_with = "or_default")]
    pub behavior_hints: StreamBehaviorHints,
}

impl Stream {
    /// How the app has to handle this stream. A direct link wins over a torrent hash when an
    /// add-on sends both (debrid services do), as in Stremio.
    pub fn source(&self) -> StreamSource<'_> {
        let url = self.url.as_deref().filter(|u| !u.is_empty());
        if let Some(url) = url.filter(|u| !starts_with_scheme(u, "magnet:")) {
            StreamSource::Http(url)
        } else if let Some(hash) = self.info_hash.as_deref().filter(|h| !h.is_empty()) {
            StreamSource::Torrent {
                info_hash: hash,
                file_idx: self.file_idx,
            }
        } else if let Some(url) = url {
            StreamSource::Magnet(url)
        } else if let Some(id) = self.yt_id.as_deref() {
            StreamSource::YouTube(id)
        } else if let Some(url) = self.external_url.as_deref() {
            StreamSource::External(url)
        } else {
            StreamSource::Unsupported
        }
    }

    /// The file's name, or else what the add-on calls the source: either may tell a local dub
    /// apart ([`crate::subtitles::dubbed_hint`]).
    pub fn label(&self) -> Option<String> {
        self.behavior_hints.filename.clone().or_else(|| {
            let said = [self.name.as_deref(), self.title.as_deref()];
            let said: Vec<&str> = said.into_iter().flatten().collect();
            (!said.is_empty()).then(|| said.join(" "))
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamSource<'a> {
    Http(&'a str),
    Torrent {
        info_hash: &'a str,
        file_idx: Option<u32>,
    },
    Magnet(&'a str),
    YouTube(&'a str),
    External(&'a str),
    Unsupported,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StreamBehaviorHints {
    #[serde(default, deserialize_with = "flag")]
    pub not_web_ready: bool,
    #[serde(default, deserialize_with = "text")]
    pub binge_group: Option<String>,
    #[serde(default, deserialize_with = "text")]
    pub filename: Option<String>,
    #[serde(default, deserialize_with = "u64_lenient")]
    pub video_size: Option<u64>,
    #[serde(default)]
    pub proxy_headers: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Subtitle {
    #[serde(default, deserialize_with = "text")]
    pub id: Option<String>,
    #[serde(deserialize_with = "required_address")]
    pub url: String,
    #[serde(default, deserialize_with = "text_or_empty")]
    pub lang: String,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct CatalogResponse {
    #[serde(default, deserialize_with = "lenient_vec")]
    pub metas: Vec<MetaPreview>,
}

/// A catalog read with everything its items say (cast, country, episodes), for add-ons that send
/// whole titles in their lists as Cinemeta does.
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct FullCatalogResponse {
    #[serde(default, deserialize_with = "lenient_vec")]
    pub metas: Vec<Meta>,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct MetaResponse {
    /// `None`: the add-on doesn't have the title ([`known`]).
    #[serde(default, deserialize_with = "known")]
    pub meta: Option<TitlePage>,
}

/// A title's page as an add-on answers it.
#[derive(Debug, Clone)]
pub(crate) struct TitlePage {
    pub meta: Meta,
    /// The video whose sources the page is for (`behaviorHints.defaultVideoId`), when it says.
    pub default_video: Option<String>,
}

/// A title's page, unless it says nothing of the title: `null`, empty, or only the id sent back
/// (Cinemeta's answer for a film it doesn't know).
fn known<'de, D>(deserializer: D) -> Result<Option<TitlePage>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = match serde_json::Value::deserialize(deserializer)? {
        serde_json::Value::Null => return Ok(None),
        serde_json::Value::Object(o) if o.is_empty() => return Ok(None),
        serde_json::Value::Array(a) if a.is_empty() => return Ok(None),
        value => value,
    };
    let default_video = value.pointer("/behaviorHints/defaultVideoId");
    let default_video = default_video.and_then(|id| Some(id.as_str()?.to_owned()));
    let meta: Meta = serde_json::from_value(value).map_err(serde::de::Error::custom)?;
    let p = &meta.preview;
    let blank = p.name.is_empty()
        && meta.videos.is_empty()
        && [&p.poster, &p.background, &p.description]
            .iter()
            .all(|said| said.is_none());
    Ok((!blank).then_some(TitlePage {
        meta,
        default_video,
    }))
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct StreamsResponse {
    #[serde(default, deserialize_with = "lenient_vec")]
    pub streams: Vec<Stream>,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct SubtitlesResponse {
    #[serde(default, deserialize_with = "lenient_vec")]
    pub subtitles: Vec<Subtitle>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tmdb_id_is_read_from_cinemeta_and_kept_in_the_cache() {
        let m: MetaPreview = serde_json::from_value(serde_json::json!({
            "id": "tt0099785", "type": "movie", "name": "Home Alone", "moviedb_id": 771
        }))
        .unwrap();
        assert_eq!(m.moviedb_id.as_deref(), Some("771"));
        // The cache stores the serialized (camelCase) form and reads it back.
        let json = serde_json::to_value(&m).unwrap();
        assert_eq!(json["moviedbId"], "771");
        let back: MetaPreview = serde_json::from_value(json).unwrap();
        assert_eq!(back, m);
        // Title pages flatten the preview: the id comes through there too.
        let meta: Meta = serde_json::from_value(serde_json::json!({
            "id": "tt1", "type": "series", "name": "X", "moviedb_id": "42"
        }))
        .unwrap();
        assert_eq!(meta.preview.moviedb_id.as_deref(), Some("42"));
        // Both spellings at once (an add-on passing on Cinemeta's answer, plus its own).
        let meta: Meta = serde_json::from_value(serde_json::json!({
            "id": "tt1", "type": "series", "name": "X", "moviedb_id": 42, "moviedbId": "42"
        }))
        .unwrap();
        assert_eq!(meta.preview.moviedb_id.as_deref(), Some("42"));
    }

    /// Cinemeta sends some names with HTML in them. The page shows them, and asks TMDB for the
    /// person by them.
    #[test]
    fn peoples_names_are_plain_text() {
        let meta: Meta = serde_json::from_value(serde_json::json!({
            "id": "tt1", "type": "movie", "name": "X",
            "cast": ["Josh O&apos;Connor", " ", "Zoë Kravitz", {}], "director": "Tom &amp; Jerry"
        }))
        .unwrap();
        assert_eq!(meta.cast, ["Josh O'Connor", "Zoë Kravitz"]);
        assert_eq!(meta.director, ["Tom & Jerry"]);
    }

    #[test]
    fn a_direct_link_wins_over_a_torrent_hash() {
        let s: Stream = serde_json::from_value(serde_json::json!({
            "url": "https://debrid.example/file.mkv",
            "infoHash": "08ada5a7a6183aae1e09d831df6748d566095a10"
        }))
        .unwrap();
        assert_eq!(
            s.source(),
            StreamSource::Http("https://debrid.example/file.mkv")
        );
        let t: Stream = serde_json::from_value(serde_json::json!({
            "url": "magnet:?xt=urn:btih:08ada5a7a6183aae1e09d831df6748d566095a10",
            "infoHash": "08ada5a7a6183aae1e09d831df6748d566095a10"
        }))
        .unwrap();
        assert!(matches!(t.source(), StreamSource::Torrent { .. }));
    }

    #[test]
    fn parses_resources_in_both_shapes() {
        let m: Manifest = serde_json::from_str(
            r#"{"id":"a","name":"A","types":["movie"],
                "resources":["catalog",{"name":"stream","types":["movie"],"idPrefixes":["tt"]}],
                "catalogs":[]}"#,
        )
        .unwrap();
        assert_eq!(m.resources[0], ManifestResource::Short("catalog".into()));
        assert_eq!(m.resources[1].name(), "stream");
    }

    #[test]
    fn odd_manifests_still_install() {
        let m: Manifest = serde_json::from_str(
            r#"{"id":"a","name":"A","behaviorHints":null,
                "catalogs":[{"type":"movie","id":"legacy","extraRequired":null,"extraSupported":"skip"}]}"#,
        )
        .unwrap();
        assert_eq!(m.behavior_hints, ManifestBehaviorHints::default());
        assert!(m.catalogs[0].is_browsable());
        assert!(m.catalogs[0].supports_extra("skip"));

        let m: Manifest = serde_json::from_str(
            r#"{"id":"a","name":"A","behaviorHints":{"adult":"false","configurable":"true"}}"#,
        )
        .unwrap();
        assert!(!m.behavior_hints.adult && m.behavior_hints.configurable);

        // Details of the wrong kind cost the detail, never the add-on or what it answers.
        let m: Manifest = serde_json::from_str(
            r#"{"id":"a","name":"A","version":1,"description":{"en":"x"},"logo":{},
                "background":[],"idPrefixes":["tt",null],"types":"movie",
                "resources":[{"name":"stream","types":"movie","idPrefixes":"tt"}],
                "catalogs":[{"type":"movie","id":"top","name":2026}]}"#,
        )
        .unwrap();
        assert_eq!(m.version, "1");
        assert_eq!(
            (&m.description, &m.logo, &m.background),
            (&None, &None, &None)
        );
        assert_eq!(m.id_prefixes, Some(vec!["tt".into()]));
        assert_eq!(
            m.resources[0],
            ManifestResource::Full {
                name: "stream".into(),
                types: Some(vec!["movie".into()]),
                id_prefixes: Some(vec!["tt".into()]),
            }
        );
        assert_eq!(m.catalogs[0].name.as_deref(), Some("2026"));
        let m: Manifest =
            serde_json::from_str(r#"{"id":"a","name":"A","version":null,"idPrefixes":"tt"}"#)
                .unwrap();
        assert_eq!(m.version, "");
        assert_eq!(m.id_prefixes, Some(vec!["tt".into()]));

        // Years as numbers: the extra stays, so the catalog still needs a genre picked.
        let m: Manifest = serde_json::from_str(
            r#"{"id":"a","name":"A","catalogs":[{"type":"movie","id":"year",
                "extra":[{"name":"genre","isRequired":"true","options":[2024,"2023",null]}]}]}"#,
        )
        .unwrap();
        let c = &m.catalogs[0];
        assert!(!c.is_browsable());
        assert_eq!(
            c.extra[0].options.as_deref(),
            Some(&["2024".to_string(), "2023".into()][..])
        );
    }

    #[test]
    fn only_web_addresses_are_links() {
        assert!(is_web_url("https://debrid.example/f.mkv"));
        assert!(is_web_url("HTTP://127.0.0.1:1234/x"));
        // The players take what comes after a space as a path: the address is cleaned when it
        // is read, and nothing else gets by.
        assert!(!is_web_url(r" http://\..\..\Users\x.ts"));
        assert!(!is_web_url("http:/é"));
        assert!(!is_web_url("file:///C:/x.mkv"));
        assert!(!is_web_url("\\\\host\\share\\x.mkv"));
        assert!(!is_web_url("ytdl:abc"));
        assert!(!is_web_url("/relative/x.mkv"));
    }

    #[test]
    fn skips_broken_items_instead_of_failing() {
        let r: CatalogResponse = serde_json::from_str(
            r#"{"metas":[{"id":"tt1","type":"movie","name":"Ok"},{"broken":true},
                {"id":"tt2","type":"movie","name":"Rated","imdbRating":7.5,"releaseInfo":2020}]}"#,
        )
        .unwrap();
        assert_eq!(r.metas.len(), 2);
        assert_eq!(r.metas[1].imdb_rating.as_deref(), Some("7.5"));
        assert_eq!(r.metas[1].release_info.as_deref(), Some("2020"));
    }

    #[test]
    fn a_rating_that_is_no_score_is_no_rating() {
        let rating = |sent: serde_json::Value| {
            let title = serde_json::json!({"id":"tt1","type":"movie","name":"A","imdbRating":sent});
            let title: MetaPreview = serde_json::from_value(title).unwrap();
            title.imdb_rating
        };
        for sent in ["N/A", "0.0", "0", "-1", "NaN", "inf", "75", " ", ""] {
            assert_eq!(rating(sent.into()), None, "{sent:?}");
        }
        assert_eq!(rating(0.into()), None);
        for sent in ["7.5", "7,5", "10"] {
            assert_eq!(rating(sent.into()).as_deref(), Some(sent));
        }
        assert_eq!(rating(7.5.into()).as_deref(), Some("7.5"));
    }

    #[test]
    fn classifies_stream_sources() {
        let s: Stream = serde_json::from_str(r#"{"infoHash":"abc","fileIdx":"2"}"#).unwrap();
        assert_eq!(
            s.source(),
            StreamSource::Torrent {
                info_hash: "abc",
                file_idx: Some(2)
            }
        );
        let s: Stream = serde_json::from_str(r#"{"url":"magnet:?xt=urn:btih:abc"}"#).unwrap();
        assert!(matches!(s.source(), StreamSource::Magnet(_)));
        let s: Stream = serde_json::from_str(r#"{"url":"https://x/y.mkv"}"#).unwrap();
        assert_eq!(s.source(), StreamSource::Http("https://x/y.mkv"));
        let s: Stream = serde_json::from_str(r#"{}"#).unwrap();
        assert_eq!(s.source(), StreamSource::Unsupported);
    }

    #[test]
    fn spaces_around_an_address_are_not_part_of_it() {
        let s: Stream = serde_json::from_value(serde_json::json!({
            "url": " https://x/y.mkv\n", "infoHash": " abc ",
            "subtitles": [{ "url": " https://x/y.srt ", "lang": "en" }]
        }))
        .unwrap();
        assert_eq!(s.source(), StreamSource::Http("https://x/y.mkv"));
        assert_eq!(s.info_hash.as_deref(), Some("abc"));
        assert_eq!(s.subtitles[0].url, "https://x/y.srt");
        let s: Stream = serde_json::from_str(r#"{"url":" MAGNET:?xt=urn:btih:abc"}"#).unwrap();
        assert_eq!(s.source(), StreamSource::Magnet("MAGNET:?xt=urn:btih:abc"));
    }

    #[test]
    fn a_number_written_with_a_decimal_point_is_the_same_number() {
        let v: Video =
            serde_json::from_str(r#"{"id":"a","season":1.0,"episode":"2","number":3.0}"#).unwrap();
        assert_eq!((v.season, v.episode), (Some(1), Some(2)));
        for odd in ["12.5", "-1", "-1.0", "4294967296", "1e300"] {
            let v: Video =
                serde_json::from_str(&format!(r#"{{"id":"a","episode":{odd}}}"#)).unwrap();
            assert_eq!(v.episode, None, "{odd}");
        }
        let s: Stream = serde_json::from_str(r#"{"behaviorHints":{"videoSize":1.5e9}}"#).unwrap();
        assert_eq!(s.behavior_hints.video_size, Some(1_500_000_000));
        let s: Stream = serde_json::from_str(r#"{"behaviorHints":{"videoSize":-1}}"#).unwrap();
        assert_eq!(s.behavior_hints.video_size, None);
    }

    #[test]
    fn video_tolerates_duplicate_field_variants() {
        // Shape sent by Cinemeta: both `episode` and `number`, both `overview` and `description`.
        let v: Video = serde_json::from_str(
            r#"{"id":"tt1:1:2","name":"Pilot","title":"","season":1,"episode":2,"number":2,
                "overview":"o","description":"d"}"#,
        )
        .unwrap();
        assert_eq!(v.title.as_deref(), Some("Pilot"));
        assert_eq!(v.episode, Some(2));
        assert_eq!(v.overview.as_deref(), Some("o"));
    }

    #[test]
    fn video_accepts_name_and_number_aliases() {
        let v: Video =
            serde_json::from_str(r#"{"id":"tt1:1:2","name":"Pilot","season":1,"number":2}"#)
                .unwrap();
        assert_eq!(v.title.as_deref(), Some("Pilot"));
        assert_eq!(v.episode, Some(2));
    }

    #[test]
    fn odd_fields_do_not_drop_the_item() {
        let raw = serde_json::json!({ "metas": [
            { "id": "tt1", "type": "movie", "name": null, "poster": 123,
              "genres": "Drama", "description": { "en": "x" }, "releaseInfo": 1999 },
            { "id": "tt2", "type": "movie", "name": "Two", "genres": null, "logo": "" }
        ]});
        let r: CatalogResponse = serde_json::from_value(raw).unwrap();
        assert_eq!(r.metas.len(), 2);
        assert_eq!(r.metas[0].name, "");
        assert_eq!(r.metas[0].poster.as_deref(), Some("123"));
        assert_eq!(r.metas[0].genres, vec!["Drama".to_string()]);
        assert_eq!(r.metas[0].description, None);
        assert_eq!(r.metas[0].release_info.as_deref(), Some("1999"));
        assert!(r.metas[1].genres.is_empty());
        assert_eq!(r.metas[1].logo, None);

        let s: Stream = serde_json::from_value(serde_json::json!({
            "url": "https://cdn.example/f.mkv", "title": null, "sources": "tracker:udp://t",
            "behaviorHints": { "notWebReady": "true", "videoSize": "123", "filename": 5 },
            "subtitles": { "url": "https://s.example/a.srt", "lang": null }
        }))
        .unwrap();
        assert!(s.behavior_hints.not_web_ready);
        assert_eq!(s.behavior_hints.video_size, Some(123));
        assert_eq!(s.sources, vec!["tracker:udp://t".to_string()]);
        assert_eq!(s.subtitles.len(), 1);
        assert_eq!(s.subtitles[0].lang, "");
        let s: Stream = serde_json::from_value(serde_json::json!({
            "infoHash": "abc", "behaviorHints": "oops"
        }))
        .unwrap();
        assert!(!s.behavior_hints.not_web_ready);
    }
}
