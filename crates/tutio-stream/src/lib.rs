//! In-process torrent streaming for Tutio.
//!
//! A [`StreamEngine`] owns a librqbit session plus a tiny HTTP server bound to
//! `127.0.0.1` on a random port. Every URL carries a random per-session token, so
//! web pages and other local processes cannot drive or read from it.
//! The player (mpv) consumes the returned URL and seeks with HTTP `Range` requests;
//! librqbit prioritises the pieces around the current read position.

use std::collections::{HashMap, HashSet, VecDeque};
use std::io::SeekFrom;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result, bail};
use axum::Router;
use axum::body::Body;
use axum::extract::{Path as UrlPath, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use librqbit::api::TorrentIdOrHash;
use librqbit::dht::Id20;
use librqbit::{AddTorrent, AddTorrentOptions, Session, SessionOptions};
use serde::Serialize;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncSeekExt};
use tokio_stream::StreamExt;
use tokio_util::io::ReaderStream;
use tokio_util::sync::CancellationToken;

/// How long to wait for a torrent's metadata before giving up.
const METADATA_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

/// Free space a stream must leave on the disk. Phones are often nearly full, and filling one
/// up breaks the rest of the system; a source that doesn't fit is skipped like a dead one.
const DISK_RESERVE: u64 = 1 << 30;

/// Whether a file of `len` bytes can be streamed with `available` bytes free on the disk.
fn fits_on_disk(len: u64, available: u64) -> bool {
    len.checked_add(DISK_RESERVE)
        .is_some_and(|need| need <= available)
}

/// Streams served at once. librqbit gives each open file stream one of its 8 blocking permits
/// and needs the same permits to write downloaded pieces: with every permit held by readers,
/// nothing is written and every reader waits forever. Players drop old connections after a
/// seek, but not always at once, so the oldest is cut when a new one would pass this.
const MAX_STREAMS: usize = 4;

const VIDEO_EXTENSIONS: &[&str] = &[
    "mkv", "mp4", "m4v", "avi", "webm", "mov", "ts", "m2ts", "wmv", "flv", "mpg", "mpeg",
];

/// A torrent the app wants to play.
#[derive(Debug, Clone)]
pub enum TorrentSource {
    /// Stremio-style stream: info hash, optional file index and `sources` hints.
    InfoHash {
        info_hash: String,
        file_idx: Option<u32>,
        sources: Vec<String>,
    },
    Magnet(String),
}

impl TorrentSource {
    fn to_magnet(&self) -> String {
        match self {
            Self::Magnet(m) => m.clone(),
            Self::InfoHash {
                info_hash, sources, ..
            } => {
                let mut m = format!("magnet:?xt=urn:btih:{}", info_hash.to_lowercase());
                for tracker in sources.iter().filter_map(|s| s.strip_prefix("tracker:")) {
                    m.push_str("&tr=");
                    m.push_str(&encode_query_value(tracker));
                }
                m
            }
        }
    }

    fn file_idx(&self) -> Option<usize> {
        match self {
            Self::InfoHash { file_idx, .. } => file_idx.map(|i| i as usize),
            // `so=` (select only) names the file a magnet is meant for.
            Self::Magnet(m) => {
                magnet_param(m, "so").and_then(|v| v.split([',', '-']).next()?.trim().parse().ok())
            }
        }
    }

    /// The info hash, when it can be read without asking the network.
    fn info_hash(&self) -> Option<String> {
        let hash = match self {
            Self::InfoHash { info_hash, .. } => info_hash.as_str(),
            Self::Magnet(m) => magnet_param(m, "xt")?.strip_prefix("urn:btih:")?,
        };
        (hash.len() == 40 && hash.bytes().all(|b| b.is_ascii_hexdigit()))
            .then(|| hash.to_ascii_lowercase())
    }
}

fn magnet_param<'a>(magnet: &'a str, key: &str) -> Option<&'a str> {
    let query = magnet.split_once('?')?.1;
    query
        .split('&')
        .filter_map(|kv| kv.split_once('='))
        .find(|(k, _)| k.eq_ignore_ascii_case(key))
        .map(|(_, v)| v)
}

/// What the add-on and the app know about the file to play, for torrents holding several
/// (season packs).
#[derive(Debug, Clone, Default)]
pub struct FileHint {
    /// `behaviorHints.filename` from the add-on.
    pub name: Option<String>,
    /// Season and episode being played.
    pub episode: Option<(u32, u32)>,
}

fn encode_query_value(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// What the player needs to start playback.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenedStream {
    pub url: String,
    pub info_hash: String,
    pub file_idx: usize,
    pub file_name: String,
    pub file_len: u64,
}

#[derive(Clone)]
struct ServerState {
    session: Arc<Session>,
    token: Arc<str>,
    /// Streams being served, oldest first.
    live: Arc<Mutex<VecDeque<CancellationToken>>>,
}

pub struct StreamEngine {
    state: ServerState,
    addr: SocketAddr,
    cache_dir: PathBuf,
    server: tokio::task::JoinHandle<()>,
    /// How many `open` calls hold each torrent (by info hash): one attempt closing a torrent
    /// must not pull it from under another one playing the same pack.
    holders: Mutex<Holders>,
}

/// Who holds each torrent (by info hash), and which ones a close is deleting right now.
#[derive(Default)]
struct Holders {
    count: HashMap<String, usize>,
    closing: HashSet<String>,
}

impl Holders {
    /// Take a hold; false while a close is still deleting this torrent (try again shortly).
    fn hold(&mut self, key: &str) -> bool {
        if self.closing.contains(key) {
            return false;
        }
        *self.count.entry(key.to_owned()).or_default() += 1;
        true
    }

    /// Let go of a hold. True when nothing holds the torrent any more: the caller deletes it,
    /// then calls [`closed`](Self::closed); opens of the same torrent wait until then.
    fn release(&mut self, key: &str) -> bool {
        match self.count.get_mut(key) {
            Some(n) if *n > 1 => {
                *n -= 1;
                false
            }
            _ => {
                self.count.remove(key);
                self.closing.insert(key.to_owned());
                true
            }
        }
    }

    fn closed(&mut self, key: &str) {
        self.closing.remove(key);
    }
}

/// The "closing" mark of one delete in progress, ended when this is dropped: also when the
/// close's future is cancelled half-way, so later opens never wait on a delete that is gone.
struct Closing<'a> {
    holders: &'a Mutex<Holders>,
    key: &'a str,
}

impl<'a> Closing<'a> {
    fn new(holders: &'a Mutex<Holders>, key: &'a str) -> Self {
        Self { holders, key }
    }
}

impl Drop for Closing<'_> {
    fn drop(&mut self) {
        if let Ok(mut h) = self.holders.lock() {
            h.closed(self.key);
        }
    }
}

/// How long an open waits for a close of the same torrent to finish deleting it.
const CLOSE_WAIT: std::time::Duration = std::time::Duration::from_secs(30);

/// Wait until no close of this torrent is still deleting it, then hold it. Returns whether it
/// had to wait (the torrent seen before may be gone); gives up after `limit`.
async fn wait_and_hold(
    holders: &Mutex<Holders>,
    key: &str,
    limit: std::time::Duration,
) -> Result<bool> {
    let started = std::time::Instant::now();
    let mut waited = false;
    while !holders.lock().unwrap().hold(key) {
        if started.elapsed() >= limit {
            tracing::warn!(key, "torrent still closing, open gave up");
            anyhow::bail!("torrent_busy");
        }
        waited = true;
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    Ok(waited)
}

impl StreamEngine {
    /// Start the torrent session and the local HTTP server.
    ///
    /// `cache_dir` is wiped on start: Tutio streams, it does not archive downloads.
    pub async fn start(cache_dir: impl AsRef<Path>) -> Result<Self> {
        let cache_dir = cache_dir.as_ref().to_path_buf();
        if cache_dir.exists() {
            tokio::fs::remove_dir_all(&cache_dir).await.ok();
        }
        tokio::fs::create_dir_all(&cache_dir)
            .await
            .context("creating torrent cache directory")?;

        let session = Session::new_with_opts(
            cache_dir.clone(),
            SessionOptions {
                client_name_and_version: Some(format!("Tutio {}", env!("CARGO_PKG_VERSION"))),
                // The DHT remembers good nodes between runs (faster peer discovery). Its file
                // sits next to the cache, in the app's own folder: librqbit's default is an OS
                // config folder that doesn't exist on Android.
                dht: Some(librqbit::DhtSessionConfig {
                    persistence: Some(librqbit::dht::DhtPersistenceConfig {
                        config_filename: Some(cache_dir.with_file_name("dht.json")),
                        ..Default::default()
                    }),
                    ..Default::default()
                }),
                ..Default::default()
            },
        )
        .await
        .context("starting torrent session")?;

        let token: Arc<str> = format!("{:032x}", rand::random::<u128>()).into();
        let state = ServerState {
            session,
            token,
            live: Default::default(),
        };

        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .context("binding local stream server")?;
        let addr = listener.local_addr()?;
        let app = Router::new()
            .route("/{token}/{info_hash}/{file_idx}", get(serve_file))
            .with_state(state.clone());
        let server = tokio::spawn(async move {
            if let Err(e) = axum::serve(listener, app).await {
                tracing::error!(error = %e, "stream server stopped");
            }
        });

        tracing::info!(%addr, "stream engine ready");
        Ok(Self {
            state,
            addr,
            cache_dir,
            server,
            holders: Default::default(),
        })
    }

    /// Add the torrent (or reuse it), select the file to play and return its local URL.
    /// Every successful call must be matched by one [`close`](Self::close).
    pub async fn open(&self, source: &TorrentSource, hint: &FileHint) -> Result<OpenedStream> {
        let session = &self.state.session;
        // Held before the session is touched: a close of the same torrent that is still
        // deleting it finishes first, so this open never gets a stream pulled away from it.
        let wanted = source.info_hash().and_then(|h| Id20::from_str(&h).ok());
        if let Some(id) = wanted {
            wait_and_hold(&self.holders, &id.as_string(), CLOSE_WAIT).await?;
        }
        // A torrent already in the session (the next episode of the same pack) needs no new
        // metadata round trip.
        let existing = wanted.and_then(|id| session.get(TorrentIdOrHash::Hash(id)));
        let (mut handle, mut added) = match existing {
            Some(handle) => (handle, false),
            None => match self.add(source).await {
                Ok(added) => added,
                Err(e) => {
                    if let Some(id) = wanted {
                        self.let_go(&id.as_string(), None).await;
                    }
                    return Err(e);
                }
            },
        };
        let info_hash = handle.info_hash().as_string();
        // No hash known up front (a link without one): held only now. If a close of the same
        // torrent was deleting it meanwhile, the handle above may be the one that went: add
        // it again.
        if wanted.is_none() && wait_and_hold(&self.holders, &info_hash, CLOSE_WAIT).await? {
            match self.add(source).await {
                Ok(again) => (handle, added) = again,
                Err(e) => {
                    self.let_go(&info_hash, None).await;
                    return Err(e);
                }
            }
        }
        match self.prepare(&handle, source, hint).await {
            Ok((file_idx, file_name, file_len)) => Ok(OpenedStream {
                url: format!(
                    "http://{}/{}/{}/{}",
                    self.addr, self.state.token, info_hash, file_idx
                ),
                info_hash,
                file_idx,
                file_name,
                file_len,
            }),
            Err(e) => {
                // Take out only what this call put in, and only if nobody else holds it.
                self.let_go(&info_hash, added.then_some(&handle)).await;
                Err(e)
            }
        }
    }

    async fn add(&self, source: &TorrentSource) -> Result<(Arc<librqbit::ManagedTorrent>, bool)> {
        // Resolving a magnet's metadata waits for peers; without a bound a dead torrent would
        // leave the player spinning forever.
        let response = tokio::time::timeout(
            METADATA_TIMEOUT,
            self.state.session.add_torrent(
                AddTorrent::from_url(source.to_magnet()),
                Some(AddTorrentOptions {
                    paused: true,
                    overwrite: true,
                    ..Default::default()
                }),
            ),
        )
        .await
        // Stable code the UI translates; the timeout is in the log line below.
        .map_err(|_| {
            tracing::warn!(timeout = ?METADATA_TIMEOUT, "torrent metadata timed out");
            anyhow::anyhow!("no_peers")
        })?
        .context("adding torrent")?;
        let added = matches!(response, librqbit::AddTorrentResponse::Added(..));
        let handle = response
            .into_handle()
            .context("torrent was not added to the session")?;
        Ok((handle, added))
    }

    /// Drop the hold of an open that failed. The torrent goes only when this call added it
    /// and nothing else holds it.
    async fn let_go(&self, key: &str, added: Option<&Arc<librqbit::ManagedTorrent>>) {
        if !self.holders.lock().unwrap().release(key) {
            return;
        }
        let _closing = Closing::new(&self.holders, key);
        if let Some(handle) = added {
            self.state
                .session
                .delete(handle.id().into(), true)
                .await
                .ok();
        }
    }

    async fn prepare(
        &self,
        handle: &Arc<librqbit::ManagedTorrent>,
        source: &TorrentSource,
        hint: &FileHint,
    ) -> Result<(usize, String, u64)> {
        let session = &self.state.session;
        let files: Vec<(String, u64)> = handle.with_metadata(|m| {
            m.file_infos
                .iter()
                .map(|f| (f.relative_filename.to_string_lossy().into_owned(), f.len))
                .collect()
        })?;
        let file_idx = match source.file_idx() {
            Some(i) if i < files.len() => i,
            Some(i) => bail!("file index {i} out of range ({} files)", files.len()),
            None => pick_file(&files, hint).context("torrent has no files")?,
        };

        // Checked before any byte is written. When the disk can't be read, try anyway.
        if let Ok(available) = fs4::available_space(&self.cache_dir) {
            let len = files[file_idx].1;
            if !fits_on_disk(len, available) {
                tracing::warn!(len, available, "not enough free space for this torrent");
                bail!("no_space");
            }
        }

        handle
            .wait_until_initialized()
            .await
            .context("checking torrent data")?;
        session
            .update_only_files(handle, &HashSet::from([file_idx]))
            .await
            .context("selecting file")?;
        if handle.is_paused() {
            session.unpause(handle).await.context("starting torrent")?;
        }
        let (file_name, file_len) = files[file_idx].clone();
        Ok((file_idx, file_name, file_len))
    }

    /// Live statistics (speed, peers, progress) as JSON for the UI.
    pub fn stats(&self, info_hash: &str) -> Option<serde_json::Value> {
        let id = Id20::from_str(info_hash).ok()?;
        let handle = self.state.session.get(TorrentIdOrHash::Hash(id))?;
        serde_json::to_value(handle.stats()).ok()
    }

    /// Let go of one [`open`](Self::open). The torrent stops and its data is deleted once
    /// nothing holds it.
    pub async fn close(&self, info_hash: &str) -> Result<()> {
        let id = Id20::from_str(info_hash).context("invalid info hash")?;
        let key = id.as_string();
        if !self.holders.lock().unwrap().release(&key) {
            return Ok(());
        }
        let _closing = Closing::new(&self.holders, &key);
        self.state
            .session
            .delete(TorrentIdOrHash::Hash(id), true)
            .await
    }

    /// Stop every torrent and the HTTP server, then delete the cache. Called on app exit.
    pub async fn shutdown(&self) {
        self.state.session.stop().await;
        self.server.abort();
        tokio::fs::remove_dir_all(&self.cache_dir).await.ok();
    }
}

/// The file to play when the add-on gave no index: the one it named, else the episode being
/// played, else the largest video.
fn pick_file(files: &[(String, u64)], hint: &FileHint) -> Option<usize> {
    let base = |name: &str| {
        name.rsplit(['/', '\\'])
            .next()
            .unwrap_or(name)
            .to_lowercase()
    };
    if let Some(wanted) = hint.name.as_deref().map(base)
        && let Some(i) = files.iter().position(|(n, _)| base(n) == wanted)
    {
        return Some(i);
    }
    if let Some((season, episode)) = hint.episode {
        let best = files
            .iter()
            .enumerate()
            .filter(|(_, (n, _))| is_video(n) && names_episode(&base(n), season, episode))
            .max_by_key(|(_, (_, len))| *len)
            .map(|(i, _)| i);
        if best.is_some() {
            return best;
        }
    }
    pick_video_file(files)
}

fn is_video(name: &str) -> bool {
    Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| VIDEO_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

/// Whether a (lowercase) file name carries this episode: `s01e02`, `s1.e2`, `1x02`, and files
/// holding several episodes (`s01e02e03`, `s01e02-e03`, `s01e02-03`).
fn names_episode(name: &str, season: u32, episode: u32) -> bool {
    let b = name.as_bytes();
    // A run of 1 to 4 digits starting at `from`: its value and where it ends.
    let number = |from: usize| -> Option<(u32, usize)> {
        let end = (from..b.len())
            .find(|&i| !b[i].is_ascii_digit())
            .unwrap_or(b.len());
        if end == from || end - from > 4 {
            return None;
        }
        Some((name[from..end].parse().ok()?, end))
    };
    let starts_word = |i: usize| i == 0 || !b[i - 1].is_ascii_alphanumeric();
    let ends_word = |i: usize| i == b.len() || !b[i].is_ascii_alphanumeric();
    (0..b.len()).any(|i| {
        if !starts_word(i) {
            return false;
        }
        // sNNeNN, with an optional separator before the e.
        if b[i] == b's'
            && let Some((s, mut j)) = number(i + 1)
        {
            if j < b.len() && matches!(b[j], b'.' | b' ' | b'_' | b'-') {
                j += 1;
            }
            if s == season && j < b.len() && b[j] == b'e' {
                let mut k = j + 1;
                let mut found = false;
                while let Some((e, end)) = number(k) {
                    found |= e == episode;
                    if found && ends_word(end) {
                        return true;
                    }
                    // Another episode of the same file: `e03`, `-e03` or `-03`.
                    let mut next = end;
                    if next < b.len() && b[next] == b'-' {
                        next += 1;
                    }
                    if next < b.len() && b[next] == b'e' {
                        next += 1;
                    }
                    if next == end {
                        break;
                    }
                    k = next;
                }
            }
        }
        // NxNN
        if let Some((s, j)) = number(i)
            && s == season
            && j < b.len()
            && b[j] == b'x'
            && let Some((e, k)) = number(j + 1)
        {
            return e == episode && ends_word(k);
        }
        false
    })
}

/// Prefer the largest video file; fall back to the largest file of any kind.
fn pick_video_file(files: &[(String, u64)]) -> Option<usize> {
    let largest = |videos_only: bool| {
        files
            .iter()
            .enumerate()
            .filter(|(_, (name, _))| !videos_only || is_video(name))
            .max_by_key(|(_, (_, len))| *len)
            .map(|(i, _)| i)
    };
    largest(true).or_else(|| largest(false))
}

fn content_type(name: &str) -> &'static str {
    match Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .as_deref()
    {
        Some("mp4" | "m4v") => "video/mp4",
        Some("webm") => "video/webm",
        Some("mkv") => "video/x-matroska",
        Some("avi") => "video/x-msvideo",
        Some("mov") => "video/quicktime",
        Some("ts" | "m2ts") => "video/mp2t",
        _ => "application/octet-stream",
    }
}

#[derive(Debug, PartialEq)]
enum Range {
    /// No range, or one this server answers with the whole file (several ranges, another
    /// unit, a malformed header: all allowed by RFC 9110).
    Full,
    Part(u64, u64),
    /// A byte range outside the file.
    Unsatisfiable,
}

/// Parse a single `bytes=start-end` range.
fn parse_range(headers: &HeaderMap, len: u64) -> Range {
    let Some(value) = headers.get(header::RANGE).and_then(|v| v.to_str().ok()) else {
        return Range::Full;
    };
    let Some(spec) = value.trim().strip_prefix("bytes=") else {
        return Range::Full;
    };
    if spec.contains(',') {
        return Range::Full;
    }
    let Some((start, end)) = spec.split_once('-') else {
        return Range::Full;
    };
    let last = len.saturating_sub(1);
    let parsed = match (start.trim(), end.trim()) {
        ("", suffix) => match suffix.parse::<u64>() {
            Ok(0) => return Range::Unsatisfiable,
            Ok(n) => Some((len.saturating_sub(n), last)),
            Err(_) => None,
        },
        (s, "") => s.parse().ok().map(|s| (s, last)),
        (s, e) => match (s.parse::<u64>(), e.parse::<u64>()) {
            (Ok(s), Ok(e)) if s <= e => Some((s, e.min(last))),
            _ => None,
        },
    };
    match parsed {
        None => Range::Full,
        Some((start, end)) if len > 0 && start < len && start <= end => Range::Part(start, end),
        Some(_) => Range::Unsatisfiable,
    }
}

/// Serve `reader` from a task of its own, so a stream past the limit is cut (and its
/// librqbit permit freed) even while the player isn't reading from it: a connection the
/// player left open but stopped reading is never polled, so a cut checked on read would wait.
fn serve_in_task<R>(reader: R, token: CancellationToken) -> Body
where
    R: AsyncRead + Unpin + Send + 'static,
{
    let (tx, rx) = tokio::sync::mpsc::channel(4);
    tokio::spawn(async move {
        // Ending, for any reason, frees the place in the live list.
        let _done = token.clone().drop_guard();
        let mut chunks = ReaderStream::with_capacity(reader, 64 * 1024);
        loop {
            let chunk = tokio::select! {
                _ = token.cancelled() => break,
                _ = tx.closed() => break,
                chunk = chunks.next() => chunk,
            };
            let Some(chunk) = chunk else { break };
            let failed = chunk.is_err();
            tokio::select! {
                _ = token.cancelled() => break,
                sent = tx.send(chunk) => if sent.is_err() { break },
            }
            if failed {
                break;
            }
        }
    });
    Body::from_stream(tokio_stream::wrappers::ReceiverStream::new(rx))
}

/// Register a new stream, cutting the oldest ones past the limit.
fn admit(live: &Mutex<VecDeque<CancellationToken>>) -> CancellationToken {
    let token = CancellationToken::new();
    let mut live = live.lock().unwrap();
    live.retain(|t| !t.is_cancelled());
    while live.len() >= MAX_STREAMS {
        if let Some(old) = live.pop_front() {
            old.cancel();
        }
    }
    live.push_back(token.clone());
    token
}

async fn serve_file(
    State(state): State<ServerState>,
    UrlPath((token, info_hash, file_idx)): UrlPath<(String, String, usize)>,
    headers: HeaderMap,
) -> Response {
    if token.as_str() != &*state.token {
        return StatusCode::NOT_FOUND.into_response();
    }
    match stream_response(&state, &info_hash, file_idx, &headers).await {
        Ok(r) => r,
        Err(e) => {
            tracing::warn!(error = %e, %info_hash, file_idx, "stream request failed");
            (StatusCode::NOT_FOUND, e.to_string()).into_response()
        }
    }
}

async fn stream_response(
    state: &ServerState,
    info_hash: &str,
    file_idx: usize,
    headers: &HeaderMap,
) -> Result<Response> {
    let id = Id20::from_str(info_hash).context("invalid info hash")?;
    let handle = state
        .session
        .get(TorrentIdOrHash::Hash(id))
        .context("unknown torrent")?;
    let name = handle
        .with_metadata(|m| {
            m.file_infos
                .get(file_idx)
                .map(|f| f.relative_filename.to_string_lossy().into_owned())
        })?
        .context("unknown file")?;
    // Admitted before asking librqbit for the stream: that waits for a permit an older
    // stream may still hold.
    // Any early return frees the place; serving hands it to the serving task.
    let place = admit(&state.live).drop_guard();
    let mut stream = handle.stream(file_idx).await?;
    let len = stream.len();

    let mut builder = Response::builder()
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_TYPE, content_type(&name));

    let body = match parse_range(headers, len) {
        Range::Part(start, end) => {
            stream.seek(SeekFrom::Start(start)).await?;
            let count = end - start + 1;
            builder = builder
                .status(StatusCode::PARTIAL_CONTENT)
                .header(header::CONTENT_LENGTH, count)
                .header(
                    header::CONTENT_RANGE,
                    HeaderValue::from_str(&format!("bytes {start}-{end}/{len}"))?,
                );
            serve_in_task(stream.take(count), place.disarm())
        }
        Range::Unsatisfiable => {
            return Ok(Response::builder()
                .status(StatusCode::RANGE_NOT_SATISFIABLE)
                .header(header::CONTENT_RANGE, format!("bytes */{len}"))
                .body(Body::empty())?);
        }
        Range::Full => {
            builder = builder
                .status(StatusCode::OK)
                .header(header::CONTENT_LENGTH, len);
            serve_in_task(stream.take(len), place.disarm())
        }
    };
    Ok(builder.body(body)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A close whose future is dropped half-way (cancelled) still ends its "closing" mark:
    /// otherwise every later open of that torrent would wait forever.
    #[test]
    fn a_dropped_close_does_not_block_opens() {
        let holders = Mutex::new(Holders::default());
        assert!(holders.lock().unwrap().hold("abc"));
        assert!(holders.lock().unwrap().release("abc"));
        {
            let _closing = Closing::new(&holders, "abc");
            assert!(!holders.lock().unwrap().hold("abc"));
        } // dropped here, as a cancelled close would be
        assert!(holders.lock().unwrap().hold("abc"));
    }

    /// A delete that never ends gives a clear error after a while, not an endless spinner.
    #[tokio::test]
    async fn waiting_for_a_stuck_close_gives_up() {
        let holders = Mutex::new(Holders::default());
        assert!(holders.lock().unwrap().hold("abc"));
        assert!(holders.lock().unwrap().release("abc")); // closing, never closed
        let started = std::time::Instant::now();
        let r = wait_and_hold(&holders, "abc", std::time::Duration::from_millis(200)).await;
        assert!(r.is_err());
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
        holders.lock().unwrap().closed("abc");
        let waited = wait_and_hold(&holders, "abc", std::time::Duration::from_millis(200))
            .await
            .unwrap();
        assert!(!waited, "no wait needed");
    }

    /// A close that started (it will delete the torrent) and an open of the same torrent
    /// arriving meanwhile: the open waits for the delete to finish and then holds a fresh
    /// copy, instead of getting a stream the delete pulls away a moment later.
    #[test]
    fn open_while_closing_keeps_the_new_holder() {
        let mut h = Holders::default();
        assert!(h.hold("abc"));
        assert!(h.hold("abc"));
        assert!(!h.release("abc"), "another attempt still holds it");
        assert!(h.release("abc"), "the last one deletes it");
        assert!(!h.hold("abc"), "an open during the delete waits");
        h.closed("abc");
        assert!(h.hold("abc"));
        assert!(h.release("abc"));
        // A torrent nobody held (left over) is deleted by its close, as before.
        assert!(h.release("def"));
    }

    #[test]
    fn keeps_a_reserve_free() {
        let gb = 1u64 << 30;
        assert!(fits_on_disk(2 * gb, 4 * gb));
        assert!(fits_on_disk(3 * gb, 4 * gb));
        assert!(!fits_on_disk(3 * gb + 1, 4 * gb));
        assert!(!fits_on_disk(u64::MAX, u64::MAX));
    }

    fn range(v: &str, len: u64) -> Range {
        let mut h = HeaderMap::new();
        h.insert(header::RANGE, HeaderValue::from_str(v).unwrap());
        parse_range(&h, len)
    }

    #[test]
    fn parses_byte_ranges() {
        use Range::*;
        assert_eq!(parse_range(&HeaderMap::new(), 100), Full);
        assert_eq!(range("bytes=0-", 100), Part(0, 99));
        assert_eq!(range("bytes=10-19", 100), Part(10, 19));
        assert_eq!(range("bytes=90-500", 100), Part(90, 99));
        assert_eq!(range("bytes=-10", 100), Part(90, 99));
        assert_eq!(range("bytes=-500", 100), Part(0, 99));
        assert_eq!(range("bytes=100-", 100), Unsatisfiable);
        assert_eq!(range("bytes=-0", 100), Unsatisfiable);
        assert_eq!(range("bytes=0-", 0), Unsatisfiable);
        // Answered with the whole file, as the RFC allows, instead of an error.
        assert_eq!(range("bytes=5-1", 100), Full);
        assert_eq!(range("bytes=0-1,5-6", 100), Full);
        assert_eq!(range("items=0-1", 100), Full);
        assert_eq!(range("bytes=abc", 100), Full);
    }

    #[test]
    fn old_streams_make_room_for_new_ones() {
        let live = Mutex::new(VecDeque::new());
        let tokens: Vec<_> = (0..MAX_STREAMS + 2).map(|_| admit(&live)).collect();
        assert!(tokens[0].is_cancelled() && tokens[1].is_cancelled());
        assert!(tokens[2..].iter().all(|t| !t.is_cancelled()));
        // A finished stream frees its place without cutting anyone.
        tokens[2].cancel();
        let next = admit(&live);
        assert!(!next.is_cancelled() && !tokens[3].is_cancelled());
    }

    #[test]
    fn picks_the_episode_in_a_season_pack() {
        let pack = vec![
            ("Show S01/Show.S01E01.1080p.mkv".to_string(), 900),
            ("Show S01/Show.S01E02.1080p.mkv".to_string(), 800),
            ("Show S01/Show.S01E10.1080p.mkv".to_string(), 950),
            ("Show S01/sample.mkv".to_string(), 10),
        ];
        let ep = |s, e| FileHint {
            name: None,
            episode: Some((s, e)),
        };
        assert_eq!(pick_file(&pack, &ep(1, 2)), Some(1));
        assert_eq!(pick_file(&pack, &ep(1, 1)), Some(0));
        assert_eq!(pick_file(&pack, &ep(1, 10)), Some(2));
        // Unknown episode: the largest video, as before.
        assert_eq!(pick_file(&pack, &ep(2, 1)), Some(2));
        let named = FileHint {
            name: Some("show.s01e02.1080p.MKV".into()),
            episode: Some((1, 1)),
        };
        assert_eq!(pick_file(&pack, &named), Some(1));
        assert!(names_episode("show - 1x02 - title.mkv", 1, 2));
        assert!(names_episode("show.s1.e2.mkv", 1, 2));
        assert!(!names_episode("show.s01e021.mkv", 1, 2));
        assert!(!names_episode("show.s01e12.mkv", 1, 2));
        assert!(!names_episode("1080x720.mkv", 1080, 72));
        assert!(!names_episode("seasons01e02.mkv", 1, 2));
        // One file, two episodes: either one finds it.
        assert!(names_episode("show.s01e02e03.mkv", 1, 2));
        assert!(names_episode("show.s01e02e03.mkv", 1, 3));
        assert!(names_episode("show.s01e02-e03.mkv", 1, 3));
        assert!(names_episode("show.s01e02-03.1080p.mkv", 1, 3));
        assert!(!names_episode("show.s01e02e03.mkv", 1, 4));
        // A quality after a dash is not an episode.
        assert!(names_episode("show.s01e02-1080p.mkv", 1, 2));
        assert!(!names_episode("show.s01e02-1080p.mkv", 1, 1080));
    }

    #[test]
    fn reads_hash_and_selected_file_from_a_magnet() {
        let m = TorrentSource::Magnet(
            "magnet:?xt=urn:btih:ABCDEFABCDEFABCDEFABCDEFABCDEFABCDEFABCD&dn=x&so=3,5".into(),
        );
        assert_eq!(
            m.info_hash().as_deref(),
            Some("abcdefabcdefabcdefabcdefabcdefabcdefabcd")
        );
        assert_eq!(m.file_idx(), Some(3));
        let short = TorrentSource::Magnet("magnet:?xt=urn:btih:SHORT".into());
        assert_eq!(short.info_hash(), None);
    }

    #[test]
    fn picks_largest_video_file() {
        let files = vec![
            ("sample.mkv".to_string(), 50),
            ("movie.MKV".to_string(), 5_000),
            ("extras.zip".to_string(), 90_000),
            ("readme.txt".to_string(), 1),
        ];
        assert_eq!(pick_video_file(&files), Some(1));
        assert_eq!(
            pick_video_file(&[("a.bin".into(), 3), ("b.bin".into(), 9)]),
            Some(1)
        );
        assert_eq!(pick_video_file(&[]), None);
    }

    #[test]
    fn builds_magnet_with_trackers() {
        let s = TorrentSource::InfoHash {
            info_hash: "ABCDEF".into(),
            file_idx: Some(1),
            sources: vec![
                "tracker:udp://tracker.example:1337/announce".into(),
                "dht:abcdef".into(),
            ],
        };
        assert_eq!(
            s.to_magnet(),
            "magnet:?xt=urn:btih:abcdef&tr=udp%3A%2F%2Ftracker.example%3A1337%2Fannounce"
        );
        assert_eq!(s.file_idx(), Some(1));
    }
}
