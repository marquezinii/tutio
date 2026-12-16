//! Stremio addon protocol (v3) data types.
//!
//! Real-world addons are inconsistent, so every type here is deliberately lenient:
//! unknown fields are ignored, optional fields default, and list items that fail to
//! parse are skipped instead of failing the whole response.

use serde::{Deserialize, Deserializer, Serialize, de::DeserializeOwned};

/// Deserialize a list, silently dropping items that do not match `T`.
pub(crate) fn lenient_vec<'de, D, T>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned,
{
    let raw = Option::<Vec<serde_json::Value>>::deserialize(deserializer)?.unwrap_or_default();
    Ok(raw
        .into_iter()
        .filter_map(|v| serde_json::from_value(v).ok())
        .collect())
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
            Some(serde_json::Value::Number(n)) => n.as_u64().and_then(|n| u32::try_from(n).ok()),
            Some(serde_json::Value::String(s)) => s.trim().parse().ok(),
            _ => None,
        },
    )
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    pub id: String,
    #[serde(default)]
    pub version: String,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub logo: Option<String>,
    #[serde(default)]
    pub background: Option<String>,
    #[serde(default, deserialize_with = "lenient_vec")]
    pub types: Vec<String>,
    #[serde(default, deserialize_with = "lenient_vec")]
    pub resources: Vec<ManifestResource>,
    #[serde(default, deserialize_with = "lenient_vec")]
    pub catalogs: Vec<ManifestCatalog>,
    #[serde(default)]
    pub id_prefixes: Option<Vec<String>>,
    #[serde(default)]
    pub behavior_hints: ManifestBehaviorHints,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ManifestBehaviorHints {
    #[serde(default)]
    pub adult: bool,
    #[serde(default)]
    pub p2p: bool,
    #[serde(default)]
    pub configurable: bool,
    #[serde(default)]
    pub configuration_required: bool,
}

/// A resource is either a bare name (`"stream"`) or an object with its own filters.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(untagged)]
pub enum ManifestResource {
    Short(String),
    Full {
        name: String,
        #[serde(default)]
        types: Option<Vec<String>>,
        #[serde(default, rename = "idPrefixes")]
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
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default, deserialize_with = "lenient_vec")]
    pub extra: Vec<ExtraProp>,
    /// Legacy (pre-`extra`) way of declaring required extras.
    #[serde(default)]
    pub extra_required: Vec<String>,
    /// Legacy (pre-`extra`) way of declaring supported extras.
    #[serde(default)]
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
    #[serde(default)]
    pub is_required: bool,
    #[serde(default)]
    pub options: Option<Vec<String>>,
    #[serde(default)]
    pub options_limit: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MetaPreview {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub poster: Option<String>,
    #[serde(default)]
    pub poster_shape: Option<String>,
    #[serde(default)]
    pub background: Option<String>,
    #[serde(default)]
    pub logo: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default, deserialize_with = "string_or_number")]
    pub release_info: Option<String>,
    #[serde(default, deserialize_with = "string_or_number")]
    pub imdb_rating: Option<String>,
    #[serde(default, deserialize_with = "lenient_vec")]
    pub genres: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Meta {
    #[serde(flatten)]
    pub preview: MetaPreview,
    #[serde(default, deserialize_with = "string_or_number")]
    pub runtime: Option<String>,
    #[serde(default, deserialize_with = "lenient_vec")]
    pub cast: Vec<String>,
    #[serde(default, deserialize_with = "lenient_vec")]
    pub director: Vec<String>,
    #[serde(default, deserialize_with = "lenient_vec")]
    pub videos: Vec<Video>,
    #[serde(default, deserialize_with = "lenient_vec")]
    pub trailer_streams: Vec<Stream>,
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
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    released: Option<String>,
    #[serde(default, deserialize_with = "u32_lenient")]
    season: Option<u32>,
    #[serde(default, deserialize_with = "u32_lenient")]
    episode: Option<u32>,
    #[serde(default, deserialize_with = "u32_lenient")]
    number: Option<u32>,
    #[serde(default)]
    thumbnail: Option<String>,
    #[serde(default)]
    overview: Option<String>,
    #[serde(default)]
    description: Option<String>,
}

impl From<VideoRaw> for Video {
    fn from(r: VideoRaw) -> Self {
        let non_empty = |s: Option<String>| s.filter(|s| !s.trim().is_empty());
        Self {
            id: r.id,
            title: non_empty(r.title).or(non_empty(r.name)),
            released: r.released,
            season: r.season,
            episode: r.episode.or(r.number),
            thumbnail: r.thumbnail,
            overview: non_empty(r.overview).or(non_empty(r.description)),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Stream {
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub yt_id: Option<String>,
    #[serde(default)]
    pub info_hash: Option<String>,
    #[serde(default, deserialize_with = "u32_lenient")]
    pub file_idx: Option<u32>,
    #[serde(default)]
    pub external_url: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    /// Extra trackers / DHT hints for torrent streams (`tracker:<url>`, `dht:<hash>`).
    #[serde(default, deserialize_with = "lenient_vec")]
    pub sources: Vec<String>,
    #[serde(default, deserialize_with = "lenient_vec")]
    pub subtitles: Vec<Subtitle>,
    #[serde(default)]
    pub behavior_hints: StreamBehaviorHints,
}

impl Stream {
    /// How the app has to handle this stream. A direct link wins over a torrent hash when an
    /// add-on sends both (debrid services do), as in Stremio.
    pub fn source(&self) -> StreamSource<'_> {
        let url = self.url.as_deref().filter(|u| !u.is_empty());
        if let Some(url) = url.filter(|u| !u.starts_with("magnet:")) {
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
    #[serde(default)]
    pub not_web_ready: bool,
    #[serde(default)]
    pub binge_group: Option<String>,
    #[serde(default)]
    pub filename: Option<String>,
    #[serde(default)]
    pub video_size: Option<u64>,
    #[serde(default)]
    pub proxy_headers: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Subtitle {
    #[serde(default)]
    pub id: Option<String>,
    pub url: String,
    #[serde(default)]
    pub lang: String,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct CatalogResponse {
    #[serde(default, deserialize_with = "lenient_vec")]
    pub metas: Vec<MetaPreview>,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct MetaResponse {
    pub meta: Meta,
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
}
