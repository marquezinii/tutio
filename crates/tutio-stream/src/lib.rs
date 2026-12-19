//! In-process torrent streaming for Tutio.
//!
//! A [`StreamEngine`] owns a librqbit session plus a tiny HTTP server bound to
//! `127.0.0.1` on a random port. Every URL carries a random per-session token, so
//! web pages and other local processes cannot drive or read from it.
//! The player (mpv) consumes the returned URL and seeks with HTTP `Range` requests;
//! librqbit prioritises the pieces around the current read position.

use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{IoSlice, SeekFrom};
use std::net::SocketAddr;
use std::path::{Component, Path, PathBuf};
use std::str::FromStr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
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
use librqbit::file_info::FileInfo;
use librqbit::storage::filesystem::FilesystemStorageFactory;
use librqbit::storage::{BoxStorageFactory, StorageFactory, StorageFactoryExt, TorrentStorage};
use librqbit::{
    AddTorrent, AddTorrentOptions, ManagedTorrentShared, Session, SessionOptions, TorrentMetadata,
};
use serde::Serialize;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncSeekExt};
use tokio_stream::StreamExt;
use tokio_util::io::ReaderStream;
use tokio_util::sync::CancellationToken;

/// How long to wait for a torrent's metadata before giving up. Below the player's 40 s
/// watchdog, which also covers the engine start: a dead torrent then shows "no peers" instead
/// of a bare timeout, and the attempt is over before the player moves on to the next source.
const METADATA_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

/// Data of other files a reused torrent may keep on disk. Past this, opening another file of
/// the same pack starts a fresh copy of the torrent, so episodes already watched don't pile up
/// until the disk is full. Well above one piece: the pieces shared with the neighbouring files
/// count for them too.
const STALE_LIMIT: u64 = 64 << 20;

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

    /// The info hash (40 lowercase hex digits), when it can be read without asking the
    /// network: hex, or a magnet's base32 form of the same 20 bytes.
    fn info_hash(&self) -> Option<String> {
        let hash = match self {
            Self::InfoHash { info_hash, .. } => info_hash.as_str(),
            Self::Magnet(m) => {
                let xt = magnet_param(m, "xt")?;
                let (urn, hash) = xt.split_at_checked("urn:btih:".len())?;
                if !urn.eq_ignore_ascii_case("urn:btih:") {
                    return None;
                }
                if hash.len() == 32 {
                    return base32_hex(hash);
                }
                hash
            }
        };
        (hash.len() == 40 && hash.bytes().all(|b| b.is_ascii_hexdigit()))
            .then(|| hash.to_ascii_lowercase())
    }
}

/// RFC 4648 base32 (no padding, any case) of 20 bytes, as lowercase hex.
fn base32_hex(text: &str) -> Option<String> {
    let mut bits: u64 = 0;
    let mut held = 0;
    let mut hex = String::with_capacity(40);
    for b in text.bytes() {
        let v = match b.to_ascii_uppercase() {
            c @ b'A'..=b'Z' => c - b'A',
            c @ b'2'..=b'7' => c - b'2' + 26,
            _ => return None,
        };
        bits = (bits << 5) | u64::from(v);
        held += 5;
        if held >= 8 {
            held -= 8;
            hex.push_str(&format!("{:02x}", (bits >> held) & 0xff));
        }
    }
    (hex.len() == 40).then_some(hex)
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
    /// Names the folder of a torrent whose hash isn't known before it is added.
    next_folder: AtomicU64,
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
        if let Err(e) = clear_cache(&cache_dir).await {
            tracing::warn!(error = %format!("{e:#}"), "old torrent cache not cleared");
        }
        tokio::fs::create_dir_all(&cache_dir)
            .await
            .context("creating torrent cache directory")?;

        let session = start_session(&cache_dir, &cache_dir.with_file_name("dht.json")).await?;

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
            next_folder: AtomicU64::new(0),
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
        match self.prepare(&handle, added, source, hint).await {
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
        // Each torrent gets a folder named here, never after the torrent: its name comes from
        // whoever made it.
        let folder = source
            .info_hash()
            .unwrap_or_else(|| format!("t{}", self.next_folder.fetch_add(1, Ordering::Relaxed)));
        // Resolving a magnet's metadata waits for peers; without a bound a dead torrent would
        // leave the player spinning forever.
        let response = tokio::time::timeout(
            METADATA_TIMEOUT,
            self.state.session.add_torrent(
                AddTorrent::from_url(source.to_magnet()),
                Some(add_options(folder)),
            ),
        )
        .await
        // Stable code the UI translates; the timeout is in the log line below.
        .map_err(|_| {
            tracing::warn!(timeout = ?METADATA_TIMEOUT, "torrent metadata timed out");
            anyhow::anyhow!("no_peers")
        })?
        .map_err(adding_failed)?;
        let added = matches!(response, librqbit::AddTorrentResponse::Added(..));
        let handle = response
            .into_handle()
            .context("torrent was not added to the session")?;
        Ok((handle, added))
    }

    /// A torrent reused for another file than the one it was downloading (the next episode
    /// of a season pack) keeps every file it downloaded until it is closed. Once those are
    /// big, swap it for a fresh copy that only has the file wanted now: the torrent file is
    /// already known and its peers are handed over, so this costs no metadata round trip.
    /// A stream still reading the old file is cut: the player is moving on from it.
    async fn without_other_files(
        &self,
        handle: Arc<librqbit::ManagedTorrent>,
        file_idx: usize,
    ) -> Result<Arc<librqbit::ManagedTorrent>> {
        let progress = handle.stats().file_progress;
        let torrent = handle.with_metadata(|m| m.torrent_bytes.clone())?;
        if !needs_fresh_copy(handle.only_files().as_deref(), &progress, file_idx)
            || torrent.is_empty()
        {
            return Ok(handle);
        }
        let peers: Vec<SocketAddr> = handle
            .live()
            .map(|live| {
                live.per_peer_stats_snapshot(Default::default())
                    .peers
                    .keys()
                    .filter_map(|addr| addr.parse().ok())
                    .collect()
            })
            .unwrap_or_default();
        let key = handle.info_hash().as_string();
        tracing::info!(
            stale = stale_bytes(&progress, file_idx),
            peers = peers.len(),
            "dropping files already watched from a reused torrent"
        );
        // Opens of the same torrent wait until the copy is back (their hold is kept: holds
        // are counted by hash, and the copy has the same one).
        self.holders.lock().unwrap().closing.insert(key.clone());
        let _closing = Closing::new(&self.holders, &key);
        let session = &self.state.session;
        session
            .delete(handle.id().into(), true)
            .await
            .context("dropping watched files")?;
        let response = session
            .add_torrent(
                AddTorrent::from_bytes(torrent),
                Some(AddTorrentOptions {
                    only_files: Some(vec![file_idx]),
                    initial_peers: Some(peers),
                    ..add_options(key.clone())
                }),
            )
            .await
            .map_err(adding_failed)?;
        response
            .into_handle()
            .context("torrent was not added to the session")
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

    /// Pick the file, check it fits and start downloading it. The URL names the torrent by
    /// hash, so a fresh copy made here serves it just the same.
    async fn prepare(
        &self,
        handle: &Arc<librqbit::ManagedTorrent>,
        added: bool,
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
        // Before the space check, so the watched episodes it drops count as free.
        let handle = if added {
            handle.clone()
        } else {
            self.without_other_files(handle.clone(), file_idx).await?
        };
        let handle = &handle;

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
        if let Err(e) = clear_cache(&self.cache_dir).await {
            tracing::warn!(error = %format!("{e:#}"), "torrent cache not cleared");
        }
    }
}

/// Delete the torrent cache. The engine does it on start and on a clean stop; the app calls it
/// at launch too, while no engine runs, for what a crash or a killed app left behind.
/// Removing a folder never follows links out of it (std's `remove_dir_all` deletes the link,
/// not its target), and torrents only ever create plain files and folders anyway.
pub async fn clear_cache(cache_dir: impl AsRef<Path>) -> Result<()> {
    let dir = cache_dir.as_ref();
    // A wrong argument must never wipe a drive or the working folder.
    if !dir.is_absolute() || dir.parent().is_none() || dir.file_name().is_none() {
        bail!("refusing to clear {dir:?} as a torrent cache");
    }
    match tokio::fs::remove_dir_all(dir).await {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            Err(e).with_context(|| format!("clearing torrent cache {dir:?}"))
        }
        _ => Ok(()),
    }
}

/// How the session's DHT is set up, from most to least wanted.
#[derive(Debug, Clone, Copy)]
enum DhtMode {
    /// On the port saved in its state file, as librqbit does by default.
    SavedPort,
    /// On any free port, still with the saved nodes. The saved port may be taken by another
    /// program or reserved by Windows (Hyper-V, WSL and Docker reserve ranges that move at
    /// every boot); binding it fails, and that one file would block every torrent for good.
    AnyPort,
    /// None: trackers still find peers.
    Off,
}

fn session_options(dht_file: &Path, dht: DhtMode) -> SessionOptions {
    SessionOptions {
        client_name_and_version: Some(format!("Tutio {}", env!("CARGO_PKG_VERSION"))),
        // The DHT remembers good nodes between runs (faster peer discovery). Its file sits
        // next to the cache, in the app's own folder: librqbit's default is an OS config
        // folder that doesn't exist on Android.
        dht: match dht {
            DhtMode::Off => None,
            DhtMode::SavedPort | DhtMode::AnyPort => Some(librqbit::DhtSessionConfig {
                port: matches!(dht, DhtMode::AnyPort).then_some(0),
                persistence: Some(librqbit::dht::DhtPersistenceConfig {
                    config_filename: Some(dht_file.to_path_buf()),
                    ..Default::default()
                }),
                ..Default::default()
            }),
        },
        default_storage_factory: Some(SafeStorageFactory.boxed()),
        ..Default::default()
    }
}

/// Start the torrent session, falling back to a DHT on another port, then to none, rather
/// than leaving torrents unplayable.
async fn start_session(folder: &Path, dht_file: &Path) -> Result<Arc<Session>> {
    let mut failure = None;
    for mode in [DhtMode::SavedPort, DhtMode::AnyPort, DhtMode::Off] {
        match Session::new_with_opts(folder.to_path_buf(), session_options(dht_file, mode)).await {
            Ok(session) => return Ok(session),
            Err(e) => {
                tracing::warn!(?mode, error = %format!("{e:#}"), "torrent session did not start");
                failure = Some(e);
            }
        }
    }
    Err(failure.expect("tried at least once")).context("starting torrent session")
}

/// Options every torrent is added with. `folder` is a plain name this crate makes up (the info
/// hash or a counter): with it set, librqbit never builds a path from the torrent's own name.
fn add_options(folder: String) -> AddTorrentOptions {
    AddTorrentOptions {
        paused: true,
        overwrite: true,
        sub_folder: Some(folder),
        ..Default::default()
    }
}

/// The error of a failed add: the stable code for a torrent whose files can't be stored
/// safely, else the full chain.
fn adding_failed(e: anyhow::Error) -> anyhow::Error {
    if e.chain().any(|c| c.is::<UnsafeTorrent>()) {
        anyhow::anyhow!("unsafe_torrent")
    } else {
        e.context("adding torrent")
    }
}

/// Bytes downloaded for other files than `file_idx`.
fn stale_bytes(file_progress: &[u64], file_idx: usize) -> u64 {
    file_progress
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != file_idx)
        .map(|(_, bytes)| bytes)
        .sum()
}

/// Whether a reused torrent should be swapped for a fresh copy holding only `file_idx`: it was
/// downloading another file, and the other files hold a lot of data.
fn needs_fresh_copy(only_files: Option<&[usize]>, file_progress: &[u64], file_idx: usize) -> bool {
    only_files != Some(&[file_idx][..]) && stale_bytes(file_progress, file_idx) >= STALE_LIMIT
}

/// A torrent whose files can't be given safe names on this disk (see [`safe_paths`]).
#[derive(Debug)]
struct UnsafeTorrent;

impl std::fmt::Display for UnsafeTorrent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("unsafe_torrent")
    }
}

impl std::error::Error for UnsafeTorrent {}

/// Characters a file name can't hold. Windows also refuses `<>:"|?*`, and a `:` there opens
/// an alternate data stream (or, as `C:`, a drive).
fn forbidden_char(c: char, windows: bool) -> bool {
    c.is_control()
        || matches!(c, '/' | '\\')
        || (windows && matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*'))
}

/// Windows device names (`CON`, `nul.txt`, `COM1.mkv`…): opening one reaches the device, not
/// a file, whatever folder it is in and whatever extension follows.
fn reserved_on_windows(name: &str) -> bool {
    let base = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end_matches(' ')
        .to_ascii_uppercase();
    if matches!(
        base.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) {
        return true;
    }
    let mut number = base.chars().skip(3);
    (base.starts_with("COM") || base.starts_with("LPT"))
        && number
            .next()
            .is_some_and(|c| c.is_ascii_digit() || matches!(c, '¹' | '²' | '³'))
        && number.next().is_none()
}

/// Whether `name` can be one element of a path inside the cache: one plain name, nothing that
/// climbs out (`..`), starts elsewhere (`C:`, `\\server`, `/`) or means something else to the
/// system. On Windows, trailing dots and spaces are dropped by the system, so `a.` is `a`.
fn safe_element(name: &str, windows: bool) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.chars().any(|c| forbidden_char(c, windows))
        && !(windows && (name.ends_with(['.', ' ']) || reserved_on_windows(name)))
        && plain_on_this_system(Path::new(name), windows)
}

/// Whether this system reads `path` as plain names only. Asked only with this system's rules:
/// the tests check both rule sets on one machine, and `C:..` is a plain name on Android.
fn plain_on_this_system(path: &Path, windows: bool) -> bool {
    windows != cfg!(windows) || path.components().all(|c| matches!(c, Component::Normal(_)))
}

/// A safe name for one element of a torrent's path: what the system can't hold becomes `_`.
/// Torrents made on other systems legitimately use names Windows refuses (`Movie: Part 2`),
/// so names are cleaned rather than the torrent refused.
fn clean_element(name: &str, windows: bool) -> String {
    let mut clean: String = name
        .chars()
        .map(|c| if forbidden_char(c, windows) { '_' } else { c })
        .collect();
    if windows {
        let kept = clean.trim_end_matches(['.', ' ']).len();
        clean.truncate(kept);
        if reserved_on_windows(&clean) {
            clean.insert(0, '_');
        }
    }
    if clean.is_empty() || clean == "." || clean == ".." {
        clean = "_".into();
    }
    clean
}

/// Where each file of a torrent goes, relative to its folder: every element cleaned, so no
/// name a torrent carries can point outside the folder. `files` holds each file's path
/// elements as the torrent has them (not librqbit's joined path: on Windows, joining `C:..`
/// drops what came before it) and whether it is padding (never written).
fn safe_paths(
    files: impl IntoIterator<Item = (Vec<String>, bool)>,
    windows: bool,
) -> std::result::Result<Vec<PathBuf>, UnsafeTorrent> {
    let mut taken = HashSet::new();
    let mut paths = Vec::new();
    for (idx, (elements, padding)) in files.into_iter().enumerate() {
        let mut parts: Vec<String> = elements.iter().map(|e| clean_element(e, windows)).collect();
        if parts.is_empty() {
            return Err(UnsafeTorrent);
        }
        // Two names cleaned into one (or, on Windows, differing only in case) would share a
        // file: the later one is renamed.
        let key = |parts: &[String]| {
            let joined = parts.join("/");
            if windows {
                joined.to_lowercase()
            } else {
                joined
            }
        };
        if !padding && !taken.insert(key(&parts)) {
            let last = parts.last_mut().expect("not empty");
            *last = format!("{idx}~{last}");
            if !taken.insert(key(&parts)) {
                return Err(UnsafeTorrent);
            }
        }
        // Cleaning makes these hold; checked again so a mistake above can't reach the disk.
        if !parts.iter().all(|p| safe_element(p, windows)) {
            return Err(UnsafeTorrent);
        }
        let path: PathBuf = parts.iter().collect();
        if !plain_on_this_system(&path, windows) {
            return Err(UnsafeTorrent);
        }
        paths.push(path);
    }
    Ok(paths)
}

/// librqbit's file storage behind [`safe_paths`]: every file is created, written and deleted
/// under its cleaned name, inside the torrent's folder, whatever the torrent calls it.
#[derive(Clone, Copy, Default)]
struct SafeStorageFactory;

impl StorageFactory for SafeStorageFactory {
    type Storage = SafeStorage;

    fn create(
        &self,
        shared: &ManagedTorrentShared,
        metadata: &TorrentMetadata,
    ) -> Result<SafeStorage> {
        let files = metadata
            .info
            .iter_file_details()
            .zip(&metadata.file_infos)
            .map(|(details, info)| (details.filename.to_vec(), info.attrs.padding));
        let paths = safe_paths(files, cfg!(windows))?;
        if paths.len() != metadata.file_infos.len() {
            bail!(UnsafeTorrent);
        }
        Ok(SafeStorage {
            inner: Box::new(FilesystemStorageFactory::default().create(shared, metadata)?),
            paths: Arc::new(paths),
            folders_cleared: AtomicBool::new(false),
        })
    }

    fn clone_box(&self) -> BoxStorageFactory {
        self.boxed()
    }
}

struct SafeStorage {
    inner: Box<dyn TorrentStorage>,
    /// By file index.
    paths: Arc<Vec<PathBuf>>,
    folders_cleared: AtomicBool,
}

impl TorrentStorage for SafeStorage {
    fn init(&mut self, shared: &ManagedTorrentShared, metadata: &TorrentMetadata) -> Result<()> {
        // librqbit's storage creates the files the metadata lists: hand it the cleaned names.
        let file_infos = metadata
            .file_infos
            .iter()
            .zip(self.paths.iter())
            .map(|(info, path)| FileInfo {
                relative_filename: path.clone(),
                ..info.clone()
            })
            .collect();
        let cleaned = TorrentMetadata {
            info: metadata.info.clone(),
            torrent_bytes: metadata.torrent_bytes.clone(),
            info_bytes: metadata.info_bytes.clone(),
            file_infos,
        };
        self.inner.init(shared, &cleaned)
    }

    fn pread_exact(&self, file_id: usize, offset: u64, buf: &mut [u8]) -> Result<()> {
        self.inner.pread_exact(file_id, offset, buf)
    }

    fn pwrite_all(&self, file_id: usize, offset: u64, buf: &[u8]) -> Result<()> {
        self.inner.pwrite_all(file_id, offset, buf)
    }

    fn pwrite_all_vectored(
        &self,
        file_id: usize,
        offset: u64,
        bufs: [IoSlice<'_>; 2],
    ) -> Result<usize> {
        self.inner.pwrite_all_vectored(file_id, offset, bufs)
    }

    /// `filename` is the torrent's own path: the cleaned one is used instead.
    fn remove_file(&self, file_id: usize, _filename: &Path) -> Result<()> {
        let path = self.paths.get(file_id).context("no such file")?;
        self.inner.remove_file(file_id, path)
    }

    /// librqbit asks for the torrent's own folders (after deleting the files), then for the
    /// torrent's folder itself (`""`). The folders made from the cleaned names are removed
    /// instead, on the first call; the torrent's own are never touched.
    fn remove_directory_if_empty(&self, path: &Path) -> Result<()> {
        if !self.folders_cleared.swap(true, Ordering::Relaxed) {
            let mut folders: Vec<&Path> = self
                .paths
                .iter()
                .flat_map(|p| p.ancestors().skip(1))
                .filter(|p| !p.as_os_str().is_empty())
                .collect::<HashSet<_>>()
                .into_iter()
                .collect();
            // Deepest first, so each one is empty when its turn comes.
            folders.sort_unstable_by_key(|p| std::cmp::Reverse(p.components().count()));
            for folder in folders {
                if let Err(e) = self.inner.remove_directory_if_empty(folder) {
                    tracing::debug!(?folder, error = %format!("{e:#}"), "folder left");
                }
            }
        }
        if path.as_os_str().is_empty() {
            self.inner.remove_directory_if_empty(path)
        } else {
            Ok(())
        }
    }

    fn ensure_file_length(&self, file_id: usize, length: u64) -> Result<()> {
        self.inner.ensure_file_length(file_id, length)
    }

    fn take(&self) -> Result<Box<dyn TorrentStorage>> {
        Ok(Box::new(Self {
            inner: self.inner.take()?,
            paths: self.paths.clone(),
            folders_cleared: AtomicBool::new(self.folders_cleared.load(Ordering::Relaxed)),
        }))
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

    /// An empty folder of its own under the system temp folder.
    fn scratch_dir(what: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "tutio-stream-{what}-{}-{:x}",
            std::process::id(),
            rand::random::<u64>()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn tells_safe_path_elements_apart() {
        for windows in [false, true] {
            for name in ["movie.mkv", "Show S01", "x", "a b", ".hidden", "ação.mkv"] {
                assert!(safe_element(name, windows), "{name:?} on windows={windows}");
            }
            for name in [
                "", ".", "..", "a/b", "a\\b", "/etc", "\\\\srv", "nul\0", "tab\t",
            ] {
                assert!(
                    !safe_element(name, windows),
                    "{name:?} on windows={windows}"
                );
            }
        }
        // Escapes on Windows (a drive, an alternate data stream, a device, a name the system
        // shortens), plain names elsewhere.
        for name in [
            "C:..", "D:..", "C:lib", "x:y", "con", "CON", "Nul.txt", "com1.mkv", "LPT9", "COM¹",
            "conin$", "aux .txt", "foo.", "foo ", "a<b", "a|b", "what?", "*",
        ] {
            assert!(!safe_element(name, true), "{name:?} on Windows");
            assert!(safe_element(name, false), "{name:?} elsewhere");
        }
        for name in ["console.txt", "com10", "lpt", "nul-and-void", "CONTENT"] {
            assert!(safe_element(name, true), "{name:?} is no device");
        }
    }

    #[test]
    fn cleans_path_elements_into_safe_ones() {
        let nasty = [
            "C:..",
            "D:..",
            "C:lib",
            "x:y",
            "con",
            "Nul.txt",
            "COM1.mkv",
            "foo.",
            "foo .. ",
            "...",
            "..",
            ".",
            "",
            "a/b",
            "a\\b",
            "\\\\srv\\share",
            "/etc",
            "a\0b",
            "a<>|?*\"b",
            "movie.mkv",
        ];
        for windows in [false, true] {
            for name in nasty {
                let clean = clean_element(name, windows);
                assert!(safe_element(&clean, windows), "{name:?} -> {clean:?}");
            }
        }
        assert_eq!(clean_element("C:..", true), "C_");
        assert_eq!(
            clean_element("Movie: Part 2.mkv", true),
            "Movie_ Part 2.mkv"
        );
        assert_eq!(
            clean_element("Movie: Part 2.mkv", false),
            "Movie: Part 2.mkv"
        );
        assert_eq!(clean_element("con", true), "_con");
        assert_eq!(clean_element("Nul.txt", true), "_Nul.txt");
        assert_eq!(clean_element("Vol. 1.", true), "Vol. 1");
        assert_eq!(clean_element("a\\b", false), "a_b");
        assert_eq!(clean_element("..", false), "_");
        assert_eq!(clean_element("movie.mkv", true), "movie.mkv");
    }

    fn elements(parts: &[&str]) -> (Vec<String>, bool) {
        (parts.iter().map(|p| p.to_string()).collect(), false)
    }

    /// The file lists from the report: each one used to resolve outside the cache on Windows.
    #[test]
    fn torrent_paths_stay_in_their_folder() {
        for windows in [false, true] {
            let paths = safe_paths(
                [
                    elements(&["C:..", "Programs", "victim", "x.dll"]),
                    elements(&["C:lib", "libmpv-2.dll"]),
                    elements(&["D:..", "x"]),
                    elements(&["Show", "S01E01.mkv"]),
                ],
                windows,
            )
            .unwrap();
            // Joined the way librqbit joins them, on the system these rules are for.
            if windows == cfg!(windows) {
                for path in &paths {
                    assert!(path.components().all(|c| matches!(c, Component::Normal(_))));
                    let base = Path::new("cache").join("folder");
                    assert!(base.join(path).starts_with(&base), "{path:?}");
                }
            }
            assert_eq!(paths[3], Path::new("Show").join("S01E01.mkv"));
        }
        let paths = safe_paths([elements(&["C:..", "x.dll"])], true).unwrap();
        assert_eq!(paths[0], Path::new("C_").join("x.dll"));
    }

    #[test]
    fn names_cleaned_into_one_stay_apart() {
        let paths = safe_paths(
            [
                elements(&["a:b.mkv"]),
                elements(&["a_b.mkv"]),
                elements(&["A_B.MKV"]),
                (vec![".pad".into(), "16".into()], true),
                (vec![".pad".into(), "16".into()], true),
            ],
            true,
        )
        .unwrap();
        assert_eq!(paths[0], Path::new("a_b.mkv"));
        assert_eq!(paths[1], Path::new("1~a_b.mkv"));
        assert_eq!(paths[2], Path::new("2~A_B.MKV"));
        // Padding is never written: the same name twice is fine.
        assert_eq!(paths[3], paths[4]);
        // Only the case differs: two files elsewhere, one on Windows.
        let paths = safe_paths([elements(&["a.mkv"]), elements(&["A.mkv"])], false).unwrap();
        assert_eq!(paths[1], Path::new("A.mkv"));
        assert!(safe_paths([(vec![], false)], true).is_err());
    }

    /// Bencoded byte string.
    fn bstr(s: &[u8]) -> Vec<u8> {
        let mut out = format!("{}:", s.len()).into_bytes();
        out.extend_from_slice(s);
        out
    }

    /// A torrent file listing one-byte files at these paths.
    fn torrent_with(files: &[Vec<String>]) -> Vec<u8> {
        let mut list = b"l".to_vec();
        for path in files {
            list.extend(b"d6:lengthi1e4:pathl");
            for part in path {
                list.extend(bstr(part.as_bytes()));
            }
            list.extend(b"ee");
        }
        list.extend(b"e");
        let mut info = b"d5:files".to_vec();
        info.extend(list);
        info.extend(bstr(b"name"));
        info.extend(bstr(b"evil"));
        info.extend(bstr(b"piece length"));
        info.extend(b"i16384e");
        info.extend(bstr(b"pieces"));
        info.extend(bstr(&[7u8; 20]));
        info.extend(b"e");
        let mut torrent = b"d4:info".to_vec();
        torrent.extend(info);
        torrent.extend(b"e");
        torrent
    }

    /// The real thing: librqbit with this crate's storage creates every file of a hostile
    /// torrent inside the torrent's folder, and deletes them all, folders included.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn hostile_torrent_files_stay_in_the_cache() {
        let root = scratch_dir("paths");
        let cache = root.join("torrents");
        std::fs::create_dir_all(&cache).unwrap();
        let session = Session::new_with_opts(
            cache.clone(),
            SessionOptions {
                dht: None,
                disable_local_service_discovery: true,
                default_storage_factory: Some(SafeStorageFactory.boxed()),
                ..Default::default()
            },
        )
        .await
        .unwrap();

        // On Windows, `C:..` is the folder above the working one (on the working drive).
        let cwd = std::env::current_dir().unwrap();
        let climb = match cwd.to_string_lossy().chars().next() {
            Some(drive) if cfg!(windows) => format!("{drive}:.."),
            _ => "C:..".into(),
        };
        let escape = format!("tutio-escape-{:x}.txt", rand::random::<u64>());
        let outside = cwd.parent().unwrap().join(&escape);
        let files: Vec<Vec<String>> = [
            vec![climb.as_str(), escape.as_str()],
            vec!["x:y.txt"],
            vec!["con.txt"],
            vec!["dir.", "a.mkv"],
            vec!["movie.mkv"],
        ]
        .iter()
        .map(|p| p.iter().map(|s| s.to_string()).collect())
        .collect();
        let added = session
            .add_torrent(
                AddTorrent::from_bytes(torrent_with(&files)),
                Some(add_options("folder".into())),
            )
            .await;
        let leaked = outside.exists();
        if leaked {
            std::fs::remove_file(&outside).ok();
        }
        assert!(!leaked, "a file was created outside the cache: {outside:?}");
        let handle = added.map_err(adding_failed).unwrap().into_handle().unwrap();

        let folder = cache.join("folder");
        let mut found = Vec::new();
        let mut dirs = vec![folder.clone()];
        while let Some(dir) = dirs.pop() {
            for entry in std::fs::read_dir(&dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    dirs.push(path);
                } else {
                    found.push(path);
                }
            }
        }
        assert_eq!(found.len(), files.len(), "{found:?}");

        session.delete(handle.id().into(), true).await.unwrap();
        assert!(
            !folder.exists(),
            "the torrent's folder is gone with its files"
        );
        session.stop().await;
        std::fs::remove_dir_all(&root).ok();
    }

    /// A saved DHT port that can't be bound (taken, or reserved by Windows) used to stop the
    /// engine from starting, on every launch.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_taken_dht_port_does_not_stop_torrents() {
        let root = scratch_dir("dht");
        let cache = root.join("torrents");
        std::fs::create_dir_all(&cache).unwrap();
        let dht_file = root.join("dht.json");
        // What librqbit saves, with an empty table.
        let save_port = |port: u16| {
            let (none, all) = ("0".repeat(40), "f".repeat(40));
            std::fs::write(
                &dht_file,
                format!(
                    r#"{{"addr":"[::]:{port}","table":{{"id":"2d7251393130302d6f410824d60c2f8ce8845ebf","size":0,"buckets":{{"data":[{{"bits":160,"start":"{none}","end_inclusive":"{all}","data":{{"Leaf":{{"nodes":[]}}}}}}],"size":0,"max_size":512}}}}}}"#
                ),
            )
            .unwrap();
        };
        let dht_port = |session: &Session| session.get_dht().map(|d| d.listen_addr().port());

        // A free saved port is used: the file above is read as librqbit's own.
        let free = std::net::UdpSocket::bind("0.0.0.0:0").unwrap();
        let port = free.local_addr().unwrap().port();
        drop(free);
        save_port(port);
        let holder = Session::new_with_opts(
            cache.clone(),
            session_options(&dht_file, DhtMode::SavedPort),
        )
        .await
        .unwrap();
        assert_eq!(dht_port(&holder), Some(port));

        // The same port, now held (here by that session; in real life by another program, or
        // reserved by Windows): librqbit alone gives up, the engine starts on another port.
        save_port(port);
        match Session::new_with_opts(
            cache.clone(),
            session_options(&dht_file, DhtMode::SavedPort),
        )
        .await
        {
            Err(_) => {
                let session = start_session(&cache, &dht_file).await.unwrap();
                assert_ne!(dht_port(&session), Some(port));
                session.stop().await;
            }
            // Elsewhere librqbit binds with SO_REUSEADDR, so two of its sockets can share it.
            Ok(session) if !cfg!(windows) => session.stop().await,
            Ok(_) => panic!("the saved port was bound twice"),
        }
        holder.stop().await;
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn unsafe_torrents_get_a_stable_code() {
        let unsafe_add = anyhow::Error::new(UnsafeTorrent).context("creating storage");
        assert_eq!(format!("{:#}", adding_failed(unsafe_add)), "unsafe_torrent");
        let other = adding_failed(anyhow::anyhow!("disk full"));
        assert_eq!(format!("{other:#}"), "adding torrent: disk full");
    }

    #[test]
    fn a_reused_pack_drops_what_was_watched() {
        let big = STALE_LIMIT;
        // The next episode while the last one is on disk: a fresh copy.
        assert!(needs_fresh_copy(Some(&[0]), &[big, 0, 0], 1));
        // The same episode again, or little to gain: keep the torrent (and its peers).
        assert!(!needs_fresh_copy(Some(&[1]), &[big, 5, 0], 1));
        assert!(!needs_fresh_copy(Some(&[0]), &[big - 1, 0, 0], 1));
        // Data of the file wanted now doesn't count.
        assert!(!needs_fresh_copy(Some(&[0]), &[0, big * 4], 1));
        // Nothing selected yet (all files): its data counts too.
        assert!(needs_fresh_copy(None, &[big / 2, big / 2, 0], 2));
    }

    #[tokio::test]
    async fn clears_only_a_real_cache_folder() {
        assert!(clear_cache("torrents").await.is_err());
        assert!(clear_cache("").await.is_err());
        let root = std::env::temp_dir()
            .ancestors()
            .last()
            .unwrap()
            .to_path_buf();
        assert!(clear_cache(&root).await.is_err());
        let dir = scratch_dir("cache");
        std::fs::create_dir_all(dir.join("abc")).unwrap();
        std::fs::write(dir.join("abc").join("movie.mkv"), b"x").unwrap();
        clear_cache(&dir).await.unwrap();
        assert!(!dir.exists());
        // Already gone: nothing to do.
        clear_cache(&dir).await.unwrap();
    }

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

    /// The type the player is told for each file (anything unknown is plain bytes).
    #[test]
    fn files_are_served_with_their_video_type() {
        for (name, kind) in [
            ("a/Film.MP4", "video/mp4"),
            ("x.m4v", "video/mp4"),
            ("x.webm", "video/webm"),
            ("Show.S01E01.mkv", "video/x-matroska"),
            ("x.avi", "video/x-msvideo"),
            ("x.mov", "video/quicktime"),
            ("x.ts", "video/mp2t"),
            ("x.m2ts", "video/mp2t"),
            ("x.wmv", "application/octet-stream"),
            ("readme", "application/octet-stream"),
        ] {
            assert_eq!(content_type(name), kind, "{name}");
        }
        assert!(is_video("Film.MKV") && is_video("dir.mkv/film.ts"));
        assert!(!is_video("film.mkv.part") && !is_video("mkv"));
    }

    /// A stream whose place was taken (or that ended) stops at once, even while the player
    /// isn't reading it; and a player that hangs up frees its place.
    #[tokio::test]
    async fn a_cut_stream_ends_and_a_dropped_one_frees_its_place() {
        use tokio_stream::StreamExt as _;
        let token = CancellationToken::new();
        let mut body = serve_in_task(tokio::io::repeat(7), token.clone()).into_data_stream();
        let first = body.next().await.unwrap().unwrap();
        assert!(first.iter().all(|b| *b == 7));
        token.cancel();
        // What was already queued, and a few more chunks while the player keeps reading (the
        // serving task's `select!` picks among ready branches at random), may still arrive;
        // then the body ends. Without the cut, the endless source would never end it.
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            while let Some(chunk) = body.next().await {
                chunk.unwrap();
            }
        })
        .await
        .expect("the body ends once cut");

        let token = CancellationToken::new();
        let body = serve_in_task(tokio::io::repeat(7), token.clone());
        drop(body);
        tokio::time::timeout(std::time::Duration::from_secs(5), token.cancelled())
            .await
            .expect("the place is freed when the player hangs up");
    }

    #[test]
    fn magnets_and_hashes_name_their_torrent_and_file() {
        let m = |s: &str| TorrentSource::Magnet(s.into());
        let hash = "ABCDEFABCDEFABCDEFABCDEFABCDEFABCDEFABCD";
        assert_eq!(
            m(&format!("magnet:?xt=urn:btih:{hash}&so=2-4")).file_idx(),
            Some(2)
        );
        assert_eq!(
            m(&format!("magnet:?XT=urn:btih:{hash}&SO= 7 ")).file_idx(),
            Some(7)
        );
        assert_eq!(m(&format!("magnet:?xt=urn:btih:{hash}")).file_idx(), None);
        assert_eq!(
            m(&format!("magnet:?xt=urn:btih:{hash}&so=x")).file_idx(),
            None
        );
        assert_eq!(m("not a magnet").info_hash(), None);
        // A base32 hash (32 letters) is the same 20 bytes: read too, so the torrent is held
        // before it is added, like a hex one (a close of the same torrent can't remove it from
        // under this play). Any case in the prefix.
        assert_eq!(
            m("magnet:?xt=urn:btih:ABCDEFGHIJKLMNOPQRSTUVWXYZ234567")
                .info_hash()
                .as_deref(),
            Some("00443214c74254b635cf84653a56d7c675be77df")
        );
        assert_eq!(
            m("magnet:?xt=urn:btih:abcdefghijklmnopqrstuvwxyz234567")
                .info_hash()
                .as_deref(),
            Some("00443214c74254b635cf84653a56d7c675be77df")
        );
        assert_eq!(
            m(&format!("magnet:?xt=urn:BTIH:{hash}"))
                .info_hash()
                .as_deref(),
            Some(&*hash.to_lowercase())
        );
        // Not base32 (a 1, an 8) or the wrong length: needs the network.
        assert_eq!(
            m("magnet:?xt=urn:btih:ABCDEFGHIJKLMNOPQRSTUVWXYZ234561").info_hash(),
            None
        );
        assert_eq!(m("magnet:?xt=urn:btih:ABCDEFGH").info_hash(), None);
        let source = TorrentSource::InfoHash {
            info_hash: hash.into(),
            file_idx: None,
            sources: vec![],
        };
        assert_eq!(source.info_hash().as_deref(), Some(&*hash.to_lowercase()));
        assert_eq!(source.file_idx(), None);
        assert_eq!(
            source.to_magnet(),
            format!("magnet:?xt=urn:btih:{}", hash.to_lowercase())
        );
        assert_eq!(encode_query_value("a b/é~"), "a%20b%2F%C3%A9~");
    }
}
