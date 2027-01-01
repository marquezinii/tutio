//! Installed addons and the HTTP client that talks to them.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures::StreamExt;
use futures::stream::FuturesUnordered;
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::error::{Error, Result};
use crate::health::{Event, Log};
use crate::rt::Instant;
use crate::tmdb::is_imdb;
use crate::types::{
    CatalogResponse, FullCatalogResponse, Manifest, ManifestResource, Meta, MetaPreview,
    MetaResponse, Stream, StreamsResponse, Subtitle, SubtitlesResponse, TitlePage,
};

/// The default metadata addon. Tutio ships with metadata only, never with stream sources.
pub const CINEMETA_URL: &str = "https://v3-cinemeta.strem.io/manifest.json";
/// Subtitles for movies and series (installed with Cinemeta on first launch, as in Stremio).
pub const OPENSUBTITLES_URL: &str = "https://opensubtitles-v3.strem.io/manifest.json";
/// The add-ons Tutio installs by itself on a new device.
pub(crate) const STOCK_ADDONS: [&str; 2] = [CINEMETA_URL, OPENSUBTITLES_URL];

/// Same set as JavaScript's `encodeURIComponent`, which is what addon SDKs expect.
const URI_COMPONENT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'!')
    .remove(b'~')
    .remove(b'*')
    .remove(b'\'')
    .remove(b'(')
    .remove(b')');

fn enc(s: &str) -> String {
    utf8_percent_encode(s, URI_COMPONENT).to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Addon {
    /// The URL of the addon's `manifest.json`.
    pub transport_url: String,
    pub manifest: Manifest,
    /// Disabled addons stay installed but are never queried.
    #[serde(default = "enabled_by_default")]
    pub enabled: bool,
}

fn enabled_by_default() -> bool {
    true
}

/// Resources a client can request from an addon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Resource {
    Meta,
    Stream,
    Subtitles,
}

impl Resource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Meta => "meta",
            Self::Stream => "stream",
            Self::Subtitles => "subtitles",
        }
    }
}

impl Addon {
    /// Base URL with `/manifest.json` stripped.
    pub fn base_url(&self) -> &str {
        base_url(&self.transport_url)
    }

    /// Whether this addon can answer `resource` for an item of `kind` with `id`.
    pub fn supports(&self, resource: Resource, kind: &str, id: &str) -> bool {
        let m = &self.manifest;
        // An add-on may list a resource twice, with other ids for each type: any entry will do.
        let mut entries = (m.resources.iter()).filter(|r| r.name() == resource.as_str());
        entries.any(|entry| {
            // A resource without its own types or prefixes answers for the manifest's.
            let (types, prefixes) = match entry {
                ManifestResource::Short(_) => (&m.types, m.id_prefixes.as_ref()),
                ManifestResource::Full {
                    types, id_prefixes, ..
                } => (
                    types.as_ref().unwrap_or(&m.types),
                    id_prefixes.as_ref().or(m.id_prefixes.as_ref()),
                ),
            };
            let type_ok = types.iter().any(|t| t == kind);
            let prefix_ok = prefixes.is_none_or(|p| p.iter().any(|p| id.starts_with(p.as_str())));
            type_ok && prefix_ok
        })
    }

    fn resource_url(&self, resource: &str, kind: &str, id: &str, extra: &[(&str, &str)]) -> String {
        let mut url = format!("{}/{}/{}/{}", self.base_url(), resource, enc(kind), enc(id));
        if !extra.is_empty() {
            let joined = extra
                .iter()
                .map(|(k, v)| format!("{}={}", enc(k), enc(v)))
                .collect::<Vec<_>>()
                .join("&");
            url.push('/');
            url.push_str(&joined);
        }
        url.push_str(".json");
        // A configured add-on's query (`?key=...`) goes with every request, at the end.
        let without_fragment = self.transport_url.split('#').next().unwrap_or_default();
        if let Some((_, query)) = without_fragment.split_once('?') {
            url.push('?');
            url.push_str(query);
        }
        url
    }
}

/// The add-on's address without `/manifest.json`, its query and any `#fragment` (an address
/// saved before fragments were dropped on install would otherwise send every request to
/// the manifest).
pub(crate) fn base_url(transport_url: &str) -> &str {
    transport_url
        .split(['?', '#'])
        .next()
        .unwrap_or_default()
        .trim_end_matches('/')
        .trim_end_matches("/manifest.json")
        .trim_end_matches('/')
}

/// A response's body, read by chunks under `max` bytes: a huge answer is refused
/// ([`Error::TooLarge`]), not read whole.
pub(crate) async fn read_capped(res: reqwest::Response, url: &str, max: usize) -> Result<Vec<u8>> {
    if res.content_length().is_some_and(|n| n > max as u64) {
        return Err(Error::TooLarge(url.to_owned()));
    }
    let mut body = Vec::new();
    #[cfg(not(target_arch = "wasm32"))]
    {
        let mut res = res;
        while let Some(chunk) = res
            .chunk()
            .await
            .map_err(|e| Error::http(url.to_owned(), e))?
        {
            if body.len() + chunk.len() > max {
                return Err(Error::TooLarge(url.to_owned()));
            }
            body.extend_from_slice(&chunk);
        }
    }
    // A browser's fetch has no `chunk`: the same loop over its body stream.
    #[cfg(target_arch = "wasm32")]
    {
        use futures::StreamExt;
        let mut chunks = res.bytes_stream();
        while let Some(chunk) = chunks.next().await {
            let chunk = chunk.map_err(|e| Error::http(url.to_owned(), e))?;
            if body.len() + chunk.len() > max {
                return Err(Error::TooLarge(url.to_owned()));
            }
            body.extend_from_slice(&chunk);
        }
    }
    Ok(body)
}

/// An add-on's answer. A title cut in the middle of an emoji, a stray byte or a byte order mark
/// makes the whole answer invalid JSON, though every other item in it is fine: such an answer is
/// read again with only those characters replaced.
fn parse<T: DeserializeOwned>(body: &[u8]) -> serde_json::Result<T> {
    serde_json::from_slice(body).or_else(|e| {
        // Valid JSON of another shape stays wrong however it is cleaned.
        if !e.is_syntax() {
            return Err(e);
        }
        serde_json::from_str(&repaired(body)).map_err(|_| e)
    })
}

/// JSON text with what can't be a character replaced by U+FFFD: bytes that aren't UTF-8, and
/// half of a `\ud83c\udf1f` pair. A byte order mark in front is dropped.
fn repaired(body: &[u8]) -> String {
    /// The UTF-16 unit of the `\uXXXX` escape at `at`.
    fn unit(text: &str, at: usize) -> Option<u16> {
        let hex = text.get(at..at + 6)?.strip_prefix("\\u")?;
        u16::from_str_radix(hex, 16).ok()
    }
    let text = String::from_utf8_lossy(body);
    let mut rest = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let mut out = String::with_capacity(rest.len());
    while let Some(at) = rest.find('\\') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let (half, len) = match (unit(rest, 0), unit(rest, 6)) {
            (Some(0xD800..=0xDBFF), Some(0xDC00..=0xDFFF)) => (false, 12),
            (Some(0xD800..=0xDFFF), _) => (true, 6),
            (Some(_), _) => (false, 6),
            // Any other escape: the backslash and what follows it, itself a backslash maybe.
            (None, _) => (
                false,
                1 + rest[1..].chars().next().map_or(0, char::len_utf8),
            ),
        };
        out.push_str(if half { "\\ufffd" } else { &rest[..len] });
        rest = &rest[len..];
    }
    out.push_str(rest);
    out
}

/// HTTP client for the addon protocol. Cheap to clone.
#[derive(Debug, Clone)]
pub struct AddonClient {
    http: reqwest::Client,
    /// The limit of a request that sets none of its own. Each request carries it: a browser's
    /// fetch has no client-wide limit (a native client also enforces it itself).
    timeout: Duration,
    /// The catalogs that let a search wait to its limit ([`Self::catalog_within`]), and the
    /// add-ons that did it to a title's page ([`Self::hung_on_a_page`]): when, and the last thing
    /// they were asked and didn't answer.
    hung: Arc<Mutex<HashMap<String, (Instant, String)>>>,
    /// How add-ons answered when asked for sources, until it is written down
    /// ([`Self::take_heard`]).
    heard: Arc<Mutex<Log>>,
}

/// How long a catalog that hung is given less time to answer a search, and how much less.
const HUNG_FOR: Duration = Duration::from_secs(30);
const HUNG_SHARE: u32 = 4;
/// The same for a title's page: titles are opened further apart than letters are typed.
const PAGE_HUNG_FOR: Duration = Duration::from_secs(5 * 60);

impl Default for AddonClient {
    fn default() -> Self {
        Self::new(Duration::from_secs(8))
    }
}

/// How long an add-on may take over a title's streams. Debrid add-ons check their cache for
/// every release before they answer (Comet, MediaFusion, AIOStreams often take 10 s or more);
/// catalogs and title pages keep the client's shorter limit.
pub const STREAMS_TIMEOUT: Duration = Duration::from_secs(20);

/// How long [`AddonClient::any_answers`] waits before it calls the internet gone.
const ANYBODY_WITHIN: Duration = Duration::from_secs(4);

/// Largest add-on answer read: catalogs, metas and stream lists stay far below this.
pub const MAX_ADDON_BODY: usize = 16 * 1024 * 1024;

impl AddonClient {
    #[cfg(not(target_arch = "wasm32"))]
    pub fn new(timeout: Duration) -> Self {
        let http = reqwest::Client::builder()
            .timeout(timeout)
            .connect_timeout(Duration::from_secs(5))
            .user_agent(concat!("Tutio/", env!("CARGO_PKG_VERSION")))
            .build()
            .expect("static reqwest configuration is valid");
        Self {
            http,
            timeout,
            hung: Arc::default(),
            heard: Arc::default(),
        }
    }

    /// In a browser: no client-wide or connect limit (fetch has neither; each request gets
    /// `timeout` instead) and no User-Agent, which belongs to the browser.
    #[cfg(target_arch = "wasm32")]
    pub fn new(timeout: Duration) -> Self {
        let http = reqwest::Client::builder()
            .build()
            .expect("static reqwest configuration is valid");
        Self {
            http,
            timeout,
            hung: Arc::default(),
            heard: Arc::default(),
        }
    }

    /// The shared HTTP client (connection pool), for other API calls such as imports.
    pub fn http(&self) -> &reqwest::Client {
        &self.http
    }

    async fn get_json<T: DeserializeOwned>(&self, url: &str) -> Result<T> {
        self.get_json_within(url, None).await
    }

    /// [`Self::get_json`], with its own time limit instead of the client's.
    async fn get_json_within<T: DeserializeOwned>(
        &self,
        url: &str,
        limit: Option<Duration>,
    ) -> Result<T> {
        self.read_json(self.http.get(url), url, limit.unwrap_or(self.timeout))
            .await
    }

    async fn read_json<T: DeserializeOwned>(
        &self,
        request: reqwest::RequestBuilder,
        url: &str,
        limit: Duration,
    ) -> Result<T> {
        let res = request
            .timeout(limit)
            .send()
            .await
            .map_err(|e| Error::http(url.to_owned(), e))?;
        let status = res.status();
        if !status.is_success() {
            return Err(Error::Status(url.to_owned(), status.as_u16()));
        }
        let bytes = read_capped(res, url, MAX_ADDON_BODY).await?;
        let answer = parse(&bytes).map_err(|e| Error::Parse(url.to_owned(), e))?;
        self.heard.lock().unwrap().reached(Instant::now());
        Ok(answer)
    }

    /// Whether the internet answers: a device on a Wi-Fi with nothing behind it (a hotel's login
    /// page, a dead line) says that it is online, and every source would be blamed for that. Any
    /// add-on's manifest will do, and nothing else: a login page answers 200 to everything.
    /// With nobody to ask, yes.
    pub async fn any_answers(&self, addons: &[Addon]) -> bool {
        let mut asked = addons
            .iter()
            .map(|a| async move {
                let request = self.http.get(&a.transport_url);
                // A browser would answer from its cache, internet or not.
                #[cfg(target_arch = "wasm32")]
                let request = request.fetch_cache_no_store();
                self.read_json::<Manifest>(request, &a.transport_url, ANYBODY_WITHIN)
                    .await
                    .is_ok()
            })
            .collect::<FuturesUnordered<_>>();
        while let Some(answers) = asked.next().await {
            if answers {
                return true;
            }
        }
        addons.is_empty()
    }

    /// Fetch and validate a manifest, returning an installable [`Addon`].
    pub async fn install(&self, transport_url: &str) -> Result<Addon> {
        let transport_url = normalize_transport_url(transport_url)?;
        let manifest: Manifest = self.get_json(&transport_url).await?;
        Ok(Addon {
            transport_url,
            manifest,
            enabled: true,
        })
    }

    /// The add-on at an address a person typed or pasted (R-ADD-2). One that still has to be set
    /// up on its own page is refused (`addon_needs_setup`, R-ADD-11): it would find nothing, and
    /// take the place of the copy that was set up (R-ADD-8). What was already in use somewhere
    /// (an import, a backup, the account) comes through [`Self::install`], as it is.
    pub async fn install_typed(&self, address: &str) -> Result<Addon> {
        let addon = self.install(&typed_address(address)?).await?;
        if addon.manifest.behavior_hints.configuration_required {
            return Err(needs_setup());
        }
        Ok(addon)
    }

    pub async fn catalog(
        &self,
        addon: &Addon,
        kind: &str,
        id: &str,
        extra: &[(&str, &str)],
    ) -> Result<Vec<MetaPreview>> {
        let url = addon.resource_url("catalog", kind, id, extra);
        // Repeats are kept: the next page's `skip` is the number of items the add-on sent, and
        // counting only the unique ones would ask for (part of) the same page again. Whoever
        // shows the list drops the repeats.
        Ok(self.get_json::<CatalogResponse>(&url).await?.metas)
    }

    /// [`Self::catalog`] with its own time limit, for searches that fan out to many catalogs:
    /// one slow add-on mustn't hold back every row. One that hangs (free hosting asleep) takes
    /// the whole limit once, not at every letter: for the next [`HUNG_FOR`] it gets a quarter of
    /// it, until it answers in time again. Asked for the same thing once more ("Try again") it
    /// gets all of it: the person is waiting for that answer, and a quarter just wasn't enough.
    pub async fn catalog_within(
        &self,
        addon: &Addon,
        kind: &str,
        id: &str,
        extra: &[(&str, &str)],
        limit: Duration,
    ) -> Result<Vec<MetaPreview>> {
        let key = format!("{}|{kind}|{id}", addon.transport_url);
        let asked = format!("{extra:?}");
        let hurried = (self.hung.lock().unwrap().get(&key))
            .is_some_and(|(at, last)| at.elapsed() < HUNG_FOR && *last != asked);
        let given = if hurried { limit / HUNG_SHARE } else { limit };
        if let Ok(answer) = crate::rt::timeout(given, self.catalog(addon, kind, id, extra)).await {
            self.hung.lock().unwrap().remove(&key);
            return answer;
        }
        let mut hung = self.hung.lock().unwrap();
        if !hurried {
            hung.insert(key, (Instant::now(), asked));
        } else if let Some((_, last)) = hung.get_mut(&key) {
            *last = asked;
        }
        Err(Error::Invalid(format!(
            "request_failed: {} took too long to answer",
            crate::error::redact(&addon.transport_url)
        )))
    }

    /// A catalog with everything its items say (cast, country, episodes), for the Discover page's
    /// taste. One time limit for the whole answer: it is asked of many catalogs at once.
    pub async fn catalog_full(
        &self,
        addon: &Addon,
        kind: &str,
        id: &str,
        extra: &[(&str, &str)],
        limit: Duration,
    ) -> Result<Vec<Meta>> {
        let url = addon.resource_url("catalog", kind, id, extra);
        Ok(self
            .get_json_within::<FullCatalogResponse>(&url, Some(limit))
            .await?
            .metas)
    }

    /// A title's page. An add-on that answers without having the title didn't fail: that is
    /// `no_details`, and not a connection to check.
    pub async fn meta(&self, addon: &Addon, kind: &str, id: &str) -> Result<Meta> {
        let url = addon.resource_url("meta", kind, id, &[]);
        let since = Instant::now();
        let answer = match self.get_json::<MetaResponse>(&url).await {
            Err(Error::Status(_, 404)) => Ok(None),
            answer => answer.map(|a| a.meta),
        };
        {
            let mut hung = self.hung.lock().unwrap();
            if answer.is_err() && since.elapsed() > self.page_grace() {
                hung.insert(addon.transport_url.clone(), (Instant::now(), id.to_owned()));
            } else {
                hung.remove(&addon.transport_url);
            }
        }
        let Some(TitlePage {
            mut meta,
            default_video,
        }) = answer?
        else {
            return Err(Error::no_details(id));
        };
        // The title is the one asked for, whatever the add-on calls it: everything kept about it
        // (library, seen marks, progress) goes by that id. But an IMDb id takes the place of any
        // other kind: it's the one most add-ons give sources by.
        if is_imdb(id) || !is_imdb(&meta.preview.id) {
            meta.preview.id = id.to_owned();
        }
        // A film may keep its own id on the page and name the IMDb one as what to play (TMDB's
        // add-on does).
        if !is_imdb(id)
            && !is_imdb(&meta.preview.id)
            && meta.videos.is_empty()
            && let Some(film) = default_video.filter(|video| is_imdb(video))
        {
            meta.preview.id = film;
        }
        // Repeated episode ids (seen in anime add-ons) would show the same episode twice.
        let mut seen = std::collections::HashSet::new();
        meta.videos.retain(|v| seen.insert(v.id.clone()));
        Ok(meta)
    }

    /// Whether the add-on held up a title's page to no use in the last minutes, and hasn't
    /// answered for one since.
    pub(crate) fn hung_on_a_page(&self, addon: &Addon) -> bool {
        (self.hung.lock().unwrap().get(&addon.transport_url))
            .is_some_and(|(at, _)| at.elapsed() < PAGE_HUNG_FOR)
    }

    /// How long such an add-on may still hold up a page that another one gave.
    pub(crate) fn page_grace(&self) -> Duration {
        self.timeout / HUNG_SHARE
    }

    pub async fn streams(&self, addon: &Addon, kind: &str, id: &str) -> Result<Vec<Stream>> {
        let url = addon.resource_url("stream", kind, id, &[]);
        let since = Instant::now();
        let answer = self
            .get_json_within::<StreamsResponse>(&url, Some(STREAMS_TIMEOUT))
            .await
            .map(|a| a.streams);
        let (now, mut heard) = (Instant::now(), self.heard.lock().unwrap());
        heard.answered(&addon.transport_url, &answer, now - since, now);
        answer
    }

    /// What was heard of the add-ons' answers since the last time, for their health
    /// ([`crate::health`]).
    pub(crate) fn take_heard(&self) -> Vec<Event> {
        self.heard.lock().unwrap().take(Instant::now())
    }

    pub async fn subtitles(
        &self,
        addon: &Addon,
        kind: &str,
        id: &str,
        extra: &[(&str, &str)],
    ) -> Result<Vec<Subtitle>> {
        let url = addon.resource_url("subtitles", kind, id, extra);
        Ok(self.get_json::<SubtitlesResponse>(&url).await?.subtitles)
    }
}

fn needs_setup() -> Error {
    Error::Invalid("addon_needs_setup".into())
}

/// What a person typed or pasted, as [`normalize_transport_url`] reads it: a site's name without
/// `https://` gets it (not `localhost`, an IP or a single word, which may mean anything). An
/// add-on's settings page isn't its address: the choices made there are in the address the page
/// gives, so taking the page's own would install the add-on without them.
fn typed_address(input: &str) -> Result<String> {
    let typed = input.trim();
    let host = typed.split(['/', '?', '#', ':']).next().unwrap_or_default();
    let is_site = host.rsplit_once('.').is_some_and(|(name, end)| {
        let named = name
            .chars()
            .all(|c| c.is_alphanumeric() || "-.".contains(c));
        !name.is_empty() && named && end.len() > 1 && end.chars().all(char::is_alphabetic)
    });
    let address = if is_site && !typed.contains("://") {
        format!("https://{typed}")
    } else {
        typed.to_owned()
    };
    if (address.split(['?', '#']).next())
        .is_some_and(|path| path.trim_end_matches('/').ends_with("/configure"))
    {
        return Err(needs_setup());
    }
    Ok(address)
}

/// Accepts `stremio://`, missing `/manifest.json`, and surrounding whitespace. An add-on's
/// identity in the store and in sync: what only helps someone typing goes in [`typed_address`].
pub fn normalize_transport_url(input: &str) -> Result<String> {
    let mut s = input.trim().to_owned();
    if let Some(rest) = s.strip_prefix("stremio://") {
        s = format!("https://{rest}");
    }
    let mut parsed = url::Url::parse(&s).map_err(|_| Error::InvalidUrl(input.to_owned()))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(Error::InvalidUrl(input.to_owned()));
    }
    // A fragment never reaches the server, and left in place it would end up between the
    // manifest name and every resource path.
    parsed.set_fragment(None);
    // The manifest name goes on the path; a query (?key=...) stays where it is.
    let path = parsed.path().trim_end_matches('/').to_owned();
    if path.ends_with("/manifest.json") {
        parsed.set_path(&path);
    } else {
        parsed.set_path(&format!("{path}/manifest.json"));
    }
    Ok(parsed.to_string())
}

/// The add-on an "Install" button on the web names: a `stremio://` link to a manifest, as the
/// system hands it to the app that opens those. Any page can send one, so it only ever fills in
/// an address for the person to confirm, and nothing but the plain address of a manifest passes.
pub fn install_link(link: &str) -> Option<String> {
    const SCHEME: &str = "stremio://";
    /// Room for every option an add-on writes in its address, and not for a page of text.
    const MAX: usize = 8 * 1024;
    let link = link.trim();
    if link.len() > MAX {
        return None;
    }
    let (scheme, rest) = link.split_at_checked(SCHEME.len())?;
    // Stremio's links to its own screens name no host (`stremio:///detail/…`); a URL parser would
    // take the first word of the path for one.
    if !scheme.eq_ignore_ascii_case(SCHEME) || rest.starts_with(['/', '\\']) {
        return None;
    }
    let url = url::Url::parse(&format!("https://{rest}")).ok()?;
    // `known.site@other.site` reads as the first and goes to the second.
    let plain = url.username().is_empty() && url.password().is_none();
    // The site is what the person reads to decide: a name that exists, not `https` read out of
    // `stremio://https://…`.
    let host = url.host_str()?;
    let named = host.len() <= 253 && !matches!(host, "http" | "https");
    let manifest = url.path().trim_end_matches('/').ends_with("/manifest.json");
    (plain && named && manifest).then(|| normalize_transport_url(url.as_str()).ok())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_install_link_gives_the_address_of_its_manifest() {
        for (link, address) in [
            (
                "stremio://example.com/manifest.json",
                "https://example.com/manifest.json",
            ),
            // Its options, a port and a query stay as they are.
            (
                "stremio://example.com:7000/quality=1080p%7Ckey=abc/manifest.json?v=2",
                "https://example.com:7000/quality=1080p%7Ckey=abc/manifest.json?v=2",
            ),
            (
                " STREMIO://Example.com/manifest.json/#top ",
                "https://example.com/manifest.json",
            ),
        ] {
            assert_eq!(install_link(link).as_deref(), Some(address), "{link}");
        }
    }

    #[test]
    fn a_link_to_anything_else_is_no_install_link() {
        for link in [
            "",
            "stremio://",
            "--after-update",
            r"C:\Program Files\Tutio\Tutio.exe",
            // Stremio's own screens: no host at all, or one read out of the path.
            "stremio:///detail/movie/tt0111161",
            "stremio:///addons/manifest.json",
            r"stremio://\example.com/manifest.json",
            // Pasted, these are completed or accepted. From a page they are not a manifest.
            "stremio://example.com",
            "stremio://example.com/configure",
            "https://example.com/manifest.json",
            "http://example.com/manifest.json",
            "file:///C:/manifest.json",
            // Reads as one site and is another.
            "stremio://example.com@evil.example/manifest.json",
            "stremio://example.com:pass@evil.example/manifest.json",
            // Another address in the place of the site: "https" would be the one named.
            "stremio://https://example.com/manifest.json",
            "stremio://http://example.com/manifest.json",
        ] {
            assert_eq!(install_link(link), None, "{link}");
        }
    }

    #[test]
    fn a_hostile_link_never_reads_as_something_else() {
        let path = |n: usize| format!("stremio://example.com/{}/manifest.json", "a".repeat(n));
        assert!(install_link(&path(4000)).is_some(), "options take room");
        assert_eq!(install_link(&path(16 * 1024)), None);
        let host = "a.".repeat(200);
        assert_eq!(
            install_link(&format!("stremio://{host}com/manifest.json")),
            None
        );
        // What is shown is what is asked for: plain characters, whatever was sent.
        for (link, address) in [
            (
                "stremio://exam\tple.com/a\r\nb/\u{202e}\u{0}/manifest.json",
                "https://example.com/ab/%E2%80%AE%00/manifest.json",
            ),
            (
                "stremio://ex\u{0430}mple.com/manifest.json",
                "https://xn--exmple-4nf.com/manifest.json",
            ),
            (
                r"stremio://example.com\@evil.example/manifest.json",
                "https://example.com/@evil.example/manifest.json",
            ),
        ] {
            assert_eq!(install_link(link).as_deref(), Some(address), "{link:?}");
        }
    }

    fn addon(manifest: &str) -> Addon {
        Addon {
            transport_url: "https://example.com/cfg/manifest.json".into(),
            manifest: serde_json::from_str(manifest).unwrap(),
            enabled: true,
        }
    }

    #[test]
    fn builds_resource_urls_like_the_sdk() {
        let a = addon(r#"{"id":"a","name":"A"}"#);
        assert_eq!(
            a.resource_url("catalog", "movie", "top", &[("search", "the office & co")]),
            "https://example.com/cfg/catalog/movie/top/search=the%20office%20%26%20co.json"
        );
        assert_eq!(
            a.resource_url("stream", "series", "tt0386676:1:2", &[]),
            "https://example.com/cfg/stream/series/tt0386676%3A1%3A2.json"
        );
    }

    #[test]
    fn supports_respects_types_and_prefixes() {
        let a = addon(
            r#"{"id":"a","name":"A","types":["movie","series"],"idPrefixes":["tt"],
                "resources":["meta",{"name":"stream","types":["movie"]}]}"#,
        );
        assert!(a.supports(Resource::Meta, "series", "tt1"));
        assert!(!a.supports(Resource::Meta, "series", "kitsu:1"));
        assert!(a.supports(Resource::Stream, "movie", "tt1"));
        assert!(!a.supports(Resource::Stream, "series", "tt1"));
        assert!(!a.supports(Resource::Subtitles, "movie", "tt1"));
    }

    /// Listed twice, with other ids for each type: the second entry counts as much as the first.
    #[test]
    fn supports_reads_every_entry_of_a_resource() {
        let a = addon(
            r#"{"id":"a","name":"A","resources":[
                {"name":"stream","types":["movie"],"idPrefixes":["tt"]},
                {"name":"stream","types":["series"],"idPrefixes":["kitsu:"]}]}"#,
        );
        assert!(a.supports(Resource::Stream, "movie", "tt1"));
        assert!(a.supports(Resource::Stream, "series", "kitsu:1"));
        assert!(!a.supports(Resource::Stream, "series", "tt1"));
    }

    /// Types or prefixes that can't be read are no restriction: taken as an empty list, the
    /// add-on stayed installed and was never asked anything. A list sent empty still means none.
    #[test]
    fn unreadable_types_and_prefixes_do_not_silence_an_addon() {
        for odd in ["{}", "[{}]", "[null]", "true", "\"\"", "null"] {
            let a = addon(&format!(
                r#"{{"id":"a","name":"A","types":["movie"],"idPrefixes":{odd},
                    "resources":["meta",{{"name":"stream","types":{odd},"idPrefixes":{odd}}}]}}"#
            ));
            assert!(a.supports(Resource::Meta, "movie", "tt1"), "{odd}");
            assert!(a.supports(Resource::Stream, "movie", "tt1"), "{odd}");
            assert!(!a.supports(Resource::Stream, "series", "tt1"), "{odd}");
        }
        let none = addon(
            r#"{"id":"a","name":"A","types":["movie"],"idPrefixes":[],
                "resources":["meta",{"name":"stream","types":[]}]}"#,
        );
        assert!(!none.supports(Resource::Meta, "movie", "tt1"));
        assert!(!none.supports(Resource::Stream, "movie", "tt1"));
    }

    #[test]
    fn a_broken_character_does_not_cost_the_whole_answer() {
        let titles = |body: &[u8]| -> serde_json::Result<Vec<String>> { parse(body) };
        // Half an emoji, as a title cut by its length leaves it; the whole ones stay.
        assert_eq!(
            titles(br#"["\ud83c", "\ud83c\udf1f", "\udf1f!", "\ud83c\n", "\\ud83c", "\u00e9"]"#)
                .unwrap(),
            [
                "\u{fffd}",
                "\u{1f31f}",
                "\u{fffd}!",
                "\u{fffd}\n",
                r"\ud83c",
                "é"
            ]
        );
        assert_eq!(titles(b"\xef\xbb\xbf[\"a\"]").unwrap(), ["a"]);
        assert_eq!(titles(b"[\"caf\xe9\"]").unwrap(), ["caf\u{fffd}"]);
        // Still an error, and the one the answer itself gave.
        for broken in [
            &b"<html>busy</html>"[..],
            b"[\"a\"",
            b"",
            b"[\"a\\",
            b"[\"\\ud83",
        ] {
            let e = titles(broken).unwrap_err();
            assert_eq!(
                e.to_string(),
                serde_json::from_slice::<Vec<String>>(broken)
                    .unwrap_err()
                    .to_string()
            );
        }
    }

    #[test]
    fn a_configured_addon_keeps_its_query_on_every_request() {
        let mut a = addon(
            r#"{"id":"x","version":"1","name":"X","resources":["stream"],"types":["movie"]}"#,
        );
        a.transport_url = normalize_transport_url("https://addon.example/cfg?key=1").unwrap();
        assert_eq!(a.base_url(), "https://addon.example/cfg");
        assert_eq!(
            a.resource_url("stream", "movie", "tt1", &[]),
            "https://addon.example/cfg/stream/movie/tt1.json?key=1"
        );
        assert_eq!(
            a.resource_url("catalog", "movie", "top", &[("skip", "20")]),
            "https://addon.example/cfg/catalog/movie/top/skip=20.json?key=1"
        );
        // Saved before install dropped fragments: requests still go to the right paths.
        a.transport_url = "https://addon.example/cfg/manifest.json?key=1#a".into();
        assert_eq!(
            a.resource_url("stream", "movie", "tt1", &[]),
            "https://addon.example/cfg/stream/movie/tt1.json?key=1"
        );
        a.transport_url = "https://addon.example/cfg/manifest.json#a".into();
        assert_eq!(a.base_url(), "https://addon.example/cfg");
    }

    #[test]
    fn normalizes_transport_urls() {
        assert_eq!(
            normalize_transport_url(" stremio://addon.example/abc/ ").unwrap(),
            "https://addon.example/abc/manifest.json"
        );
        assert_eq!(
            normalize_transport_url("https://addon.example/cfg?key=1").unwrap(),
            "https://addon.example/cfg/manifest.json?key=1"
        );
        assert_eq!(
            normalize_transport_url("https://addon.example/cfg/manifest.json?key=1").unwrap(),
            "https://addon.example/cfg/manifest.json?key=1"
        );
        assert_eq!(
            normalize_transport_url("https://addon.example/manifest.json/").unwrap(),
            "https://addon.example/manifest.json"
        );
        assert_eq!(
            normalize_transport_url("https://x/cfg?key=1#a").unwrap(),
            "https://x/cfg/manifest.json?key=1"
        );
        assert_eq!(
            normalize_transport_url("https://x/cfg#a").unwrap(),
            "https://x/cfg/manifest.json"
        );
        assert!(normalize_transport_url("ftp://x/manifest.json").is_err());
        assert!(normalize_transport_url("not a url").is_err());
    }

    #[test]
    fn a_typed_address_needs_no_https_and_is_never_the_settings_page() {
        let address = |typed: &str| typed_address(typed).and_then(|a| normalize_transport_url(&a));
        for (typed, means) in [
            (
                " addon.example/abc/manifest.json ",
                "https://addon.example/abc/manifest.json",
            ),
            ("addon.example", "https://addon.example/manifest.json"),
            (
                "my-addon.example.com:7000/k=1",
                "https://my-addon.example.com:7000/k=1/manifest.json",
            ),
            // One that says how to reach it is taken as it is.
            (
                "http://localhost:7000/manifest.json",
                "http://localhost:7000/manifest.json",
            ),
            (
                "stremio://addon.example/manifest.json",
                "https://addon.example/manifest.json",
            ),
            (
                "https://addon.example/configure/x/manifest.json",
                "https://addon.example/configure/x/manifest.json",
            ),
        ] {
            assert_eq!(address(typed).unwrap(), means);
        }
        for refused in [
            "localhost:7000/manifest.json",
            "127.0.0.1:7000/manifest.json",
            "192.168.0.2/manifest.json",
            "cinemeta",
            "me@addon.example",
            "an add-on. please",
            "ftp://addon.example/manifest.json",
            "",
        ] {
            let e = address(refused).unwrap_err().to_string();
            assert!(e.starts_with("invalid_addon_url: "), "{refused}: {e}");
        }
        for page in [
            "https://addon.example/configure",
            "addon.example/cfg/configure/",
            "stremio://addon.example/configure?lang=en",
        ] {
            let e = address(page).unwrap_err().to_string();
            assert_eq!(e, "addon_needs_setup", "{page}");
        }
    }

    /// A resource listed in full without its own types or prefixes falls back to the
    /// manifest's; a manifest with no `types` answers nothing; no prefixes means any id.
    #[test]
    fn supports_falls_back_to_the_manifest() {
        let a = addon(
            r#"{"id":"a","name":"A","types":["series"],"idPrefixes":["kitsu:"],
                "resources":[{"name":"meta"},{"name":"stream","idPrefixes":["tt"]}]}"#,
        );
        assert!(a.supports(Resource::Meta, "series", "kitsu:1"));
        assert!(!a.supports(Resource::Meta, "movie", "kitsu:1"));
        assert!(
            !a.supports(Resource::Meta, "series", "tt1"),
            "the manifest's prefixes apply"
        );
        assert!(a.supports(Resource::Stream, "series", "tt1"));
        assert!(!a.supports(Resource::Stream, "series", "kitsu:1"));

        let any_id = addon(r#"{"id":"b","name":"B","types":["movie"],"resources":["stream"]}"#);
        assert!(any_id.supports(Resource::Stream, "movie", "whatever:1"));

        let no_types = addon(r#"{"id":"c","name":"C","resources":["stream"]}"#);
        assert!(!no_types.supports(Resource::Stream, "movie", "tt1"));
    }

    /// Ids and extras are encoded like `encodeURIComponent`: a slash or an accent in an id
    /// can't turn into another path.
    #[test]
    fn ids_cannot_escape_their_path() {
        let a = addon(r#"{"id":"a","name":"A"}"#);
        assert_eq!(
            a.resource_url("meta", "movie", "a/../b", &[]),
            "https://example.com/cfg/meta/movie/a%2F..%2Fb.json"
        );
        assert_eq!(
            a.resource_url(
                "catalog",
                "movie",
                "top",
                &[("genre", "Ação"), ("skip", "20")]
            ),
            "https://example.com/cfg/catalog/movie/top/genre=A%C3%A7%C3%A3o&skip=20.json"
        );
        assert_eq!(
            a.resource_url("stream", "movie", "it's(1)!~*", &[]),
            "https://example.com/cfg/stream/movie/it's(1)!~*.json"
        );
    }
}
