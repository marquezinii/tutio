//! In-process torrent streaming for Tutio.
//!
//! A [`StreamEngine`] owns a librqbit session plus a tiny HTTP server bound to
//! `127.0.0.1` on a random port. Every URL carries a random per-session token, so
//! web pages and other local processes cannot drive or read from it.
//! The player (mpv) consumes the returned URL and seeks with HTTP `Range` requests;
//! librqbit prioritises the pieces around the current read position.

use std::collections::{HashMap, HashSet, VecDeque};
use std::net::SocketAddr;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result, bail};
use axum::Router;
use axum::body::Bytes;
use axum::routing::get;
use librqbit::api::TorrentIdOrHash;
use librqbit::dht::Id20;
use librqbit::limits::LimitsConfig;
use librqbit::storage::StorageFactoryExt;
use librqbit::{AddTorrent, AddTorrentOptions, Session, SessionOptions};
use serde::de::value::{Error as ValueError, MapDeserializer};
use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

mod select;
mod server;
mod source;
mod storage;
#[cfg(test)]
mod swarm_tests;

use select::pick_file;
use server::serve_file;
pub use source::{FileHint, TorrentSource};
use storage::{SafeStorageFactory, UnsafeTorrent};

/// How long to wait for a torrent's metadata before giving up. Below the player's 40 s
/// watchdog, which also covers the engine start: a dead torrent then shows "no peers" instead
/// of a bare timeout, and the attempt is over before the player moves on to the next source.
const METADATA_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

/// Data of other files a reused torrent may keep on disk. Past this, opening another file of
/// the same pack starts a fresh copy of the torrent, so episodes already watched don't pile up
/// until the disk is full. Well above one piece: the pieces shared with the neighbouring files
/// count for them too.
const STALE_LIMIT: u64 = if cfg!(test) { 1 << 20 } else { 64 << 20 };

/// Data of episodes already left that a season pack may still hold for the next one to be opened
/// ahead ([`StreamEngine::open_next`]): only a fresh copy of the torrent frees it, and that would cut
/// the episode playing. Past this, the next one waits for its turn and gets the fresh copy.
const LEFT_LIMIT: u64 = 4 << 30;

/// Free space a stream must leave on the disk. Phones are often nearly full, and filling one
/// up breaks the rest of the system; a source that doesn't fit is skipped like a dead one.
const DISK_RESERVE: u64 = 1 << 30;

/// Whether a file of `len` bytes can be streamed with `available` bytes free on the disk.
fn fits_on_disk(len: u64, available: u64) -> bool {
    len.checked_add(DISK_RESERVE)
        .is_some_and(|need| need <= available)
}

/// The most a session sends to other people in a second, all torrents together. Whoever
/// watches a torrent shares it too, and librqbit alone would fill the line: 2 Mbit/s leaves a
/// small home upload room for calls, games and the download's own traffic.
const UPLOAD_LIMIT: NonZeroU32 = NonZeroU32::new(256 << 10).unwrap();

/// How the torrent being played is doing, for the player's line about it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LiveStats {
    /// Peers connected now.
    pub peers: u32,
    /// The download speed, as text ("2.10 MiB/s").
    pub speed: String,
    /// All that was asked of it is here: it takes no more of the connection.
    pub done: bool,
}

/// What a torrent is opened for: to play now, or after the film that plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Turn {
    Now,
    Next,
}

/// What the player needs to start playback.
#[derive(Debug, Clone)]
pub struct OpenedStream {
    pub url: String,
    pub info_hash: String,
    pub file_name: String,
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
    holders: Arc<Mutex<Holders>>,
    /// Names the folder of a torrent whose hash isn't known before it is added.
    next_folder: AtomicU64,
    /// The torrents closed lately, newest first.
    closed: Mutex<VecDeque<ClosedTorrent>>,
    /// What plays after the film playing ([`StreamEngine::open_next`]).
    ahead: Mutex<Option<Ahead>>,
    /// The free space a test says there is.
    #[cfg(test)]
    free: Mutex<Option<u64>>,
}

/// A file opened ahead, one at a time.
struct Ahead {
    info_hash: String,
    file_idx: usize,
    /// A stream standing at the file's first byte: librqbit fetches the 32 MB after the place of each
    /// one, also of a file that isn't chosen, and nothing else of it. It takes one of the permits
    /// `server::MAX_STREAMS` counts with.
    _reading: Box<dyn Send>,
}

/// What is kept of a torrent after it closes: enough to open it again without asking anybody
/// for its metadata (up to [`METADATA_TIMEOUT`]). In memory only, like the peers' addresses.
struct ClosedTorrent {
    info_hash: String,
    file: Bytes,
    peers: Vec<SocketAddr>,
}

/// How many closed torrents are remembered, and the largest torrent file kept: 8 MB in all.
const CLOSED_KEPT: usize = 8;
const CLOSED_FILE_LIMIT: usize = 1 << 20;

impl Drop for StreamEngine {
    fn drop(&mut self) {
        self.server.abort();
        cancel_live(&self.state.live);
    }
}

fn cancel_live(live: &Mutex<VecDeque<CancellationToken>>) {
    let tokens: Vec<CancellationToken> = live
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .drain(..)
        .collect();
    for token in tokens {
        token.cancel();
    }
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

struct ClosingOwned {
    holders: Arc<Mutex<Holders>>,
    key: String,
}

impl Drop for ClosingOwned {
    fn drop(&mut self) {
        if let Ok(mut h) = self.holders.lock() {
            h.closed(&self.key);
        }
    }
}

/// RAII guard for a hold acquired by [`StreamEngine::open`]. If `open` returns an error or its
/// future is cancelled mid-flight, the hold is released and any torrent added (or swapped) by
/// this call is deleted once nothing else holds it.
struct HoldGuard {
    holders: Arc<Mutex<Holders>>,
    session: Option<Arc<Session>>,
    key: String,
    added: Option<Arc<librqbit::ManagedTorrent>>,
    active: bool,
}

impl HoldGuard {
    fn new(holders: Arc<Mutex<Holders>>, session: Option<Arc<Session>>, key: String) -> Self {
        Self {
            holders,
            session,
            key,
            added: None,
            active: true,
        }
    }

    fn set_added(&mut self, handle: Arc<librqbit::ManagedTorrent>) {
        self.added = Some(handle);
    }

    fn clear_added(&mut self) {
        self.added = None;
    }

    fn disarm(mut self) {
        self.active = false;
    }

    async fn release(mut self) {
        self.active = false;
        let should_delete = self
            .holders
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .release(&self.key);
        if !should_delete {
            return;
        }
        let _closing = Closing::new(&self.holders, &self.key);
        if let (Some(session), Some(handle)) = (self.session.as_ref(), self.added.as_ref()) {
            // By hash, not by its id: a later open may have swapped it for a fresh copy.
            let id = TorrentIdOrHash::Hash(handle.info_hash());
            session.delete(id, true).await.ok();
        }
    }
}

impl Drop for HoldGuard {
    fn drop(&mut self) {
        if !self.active {
            return;
        }
        let should_delete = self
            .holders
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .release(&self.key);
        if !should_delete {
            return;
        }
        if let (Some(session), Some(handle)) = (self.session.take(), self.added.take())
            && let Ok(rt) = tokio::runtime::Handle::try_current()
        {
            let holders = self.holders.clone();
            let key = self.key.clone();
            rt.spawn(async move {
                let _closing = ClosingOwned { holders, key };
                let id = TorrentIdOrHash::Hash(handle.info_hash());
                session.delete(id, true).await.ok();
            });
        } else {
            self.holders
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .closed(&self.key);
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
    while !holders.lock().unwrap_or_else(|e| e.into_inner()).hold(key) {
        if started.elapsed() >= limit {
            tracing::warn!(key, "torrent still closing, open gave up");
            bail!("torrent_busy");
        }
        waited = true;
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    Ok(waited)
}

/// [`wait_and_hold`] for a torrent already put in the session (its hash wasn't known before).
/// When the hold can't be had, `take_out` removes the torrent again: nothing holds it, so no
/// close would ever delete it, and it would go on downloading until the app quits.
async fn hold_or_take_out<F: Future<Output = ()>>(
    holders: &Mutex<Holders>,
    key: &str,
    limit: std::time::Duration,
    take_out: impl FnOnce() -> F,
) -> Result<bool> {
    match wait_and_hold(holders, key, limit).await {
        Ok(waited) => Ok(waited),
        Err(e) => {
            take_out().await;
            Err(e)
        }
    }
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
        Self::serve(session, cache_dir).await
    }

    /// An engine over a session already started, with its HTTP server.
    async fn serve(session: Arc<Session>, cache_dir: PathBuf) -> Result<Self> {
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
            closed: Default::default(),
            ahead: Default::default(),
            #[cfg(test)]
            free: Default::default(),
        })
    }

    /// Add the torrent (or reuse it), select the file to play and return its local URL.
    /// Every successful call must be matched by one [`close`](Self::close).
    pub async fn open(&self, source: &TorrentSource, hint: &FileHint) -> Result<OpenedStream> {
        self.open_for(source, hint, Turn::Now).await
    }

    /// [`open`](Self::open) for what plays after this: only its beginning is downloaded, beside the film
    /// playing, which keeps every file it has, also in the same season pack. Opened when its turn
    /// comes, it goes on from what is here. Matched by a [`close_next`](Self::close_next).
    pub async fn open_next(&self, source: &TorrentSource, hint: &FileHint) -> Result<OpenedStream> {
        self.open_for(source, hint, Turn::Next).await
    }

    async fn open_for(
        &self,
        source: &TorrentSource,
        hint: &FileHint,
        turn: Turn,
    ) -> Result<OpenedStream> {
        let session = &self.state.session;
        // Held before the session is touched: a close of the same torrent that is still
        // deleting it finishes first, so this open never gets a stream pulled away from it.
        let wanted = source.info_hash().and_then(|h| Id20::from_str(&h).ok());
        let mut guard = if let Some(id) = wanted {
            let key = id.as_string();
            wait_and_hold(&self.holders, &key, CLOSE_WAIT).await?;
            Some(HoldGuard::new(
                self.holders.clone(),
                Some(session.clone()),
                key,
            ))
        } else {
            None
        };
        // A torrent already in the session (the next episode of the same pack) needs no new
        // metadata round trip.
        let existing = wanted.and_then(|id| session.get(TorrentIdOrHash::Hash(id)));
        let (mut handle, mut added) = match existing {
            Some(handle) => (handle, false),
            None => match self.add(source).await {
                Ok(added) => added,
                Err(e) => {
                    if let Some(g) = guard.take() {
                        g.release().await;
                    }
                    return Err(e);
                }
            },
        };
        if added && let Some(g) = guard.as_mut() {
            g.set_added(handle.clone());
        }
        let info_hash = handle.info_hash().as_string();
        // No hash known up front (a link without one): held only now. If a close of the same
        // torrent was deleting it meanwhile, the handle above may be the one that went: add
        // it again.
        let mut guard = match guard {
            Some(g) => g,
            None => {
                // Only what this call added: a torrent that was already there is someone else's.
                let take_out = || async {
                    if added {
                        session.delete(handle.id().into(), true).await.ok();
                    }
                };
                let waited =
                    hold_or_take_out(&self.holders, &info_hash, CLOSE_WAIT, take_out).await?;
                let mut g = HoldGuard::new(
                    self.holders.clone(),
                    Some(session.clone()),
                    info_hash.clone(),
                );
                if added && !waited {
                    g.set_added(handle.clone());
                }
                if waited {
                    g.clear_added();
                    match self.add(source).await {
                        Ok(again) => {
                            (handle, added) = again;
                            if added {
                                g.set_added(handle.clone());
                            }
                        }
                        Err(e) => {
                            g.release().await;
                            return Err(e);
                        }
                    }
                }
                g
            }
        };
        let wanted = (source, hint, turn);
        match self.prepare(&handle, added, wanted, &mut guard).await {
            Ok((copy, file_idx, file_name)) => {
                guard.disarm();
                Ok(OpenedStream {
                    // Each copy of a torrent has an address of its own: a player that kept the
                    // connection to one deleted since would go on from it, up to where it was cut.
                    url: format!(
                        "http://{}/{}/{}/{}?{copy}",
                        self.addr, self.state.token, info_hash, file_idx
                    ),
                    info_hash,
                    file_name,
                })
            }
            Err(e) => {
                // Take out only what this call put in, and only if nobody else holds it.
                guard.release().await;
                Err(e)
            }
        }
    }

    /// Keeps what it takes to open this torrent again soon.
    fn remember(&self, info_hash: String) {
        let Some(handle) = self.torrent(&info_hash) else {
            return;
        };
        let Ok(file) = handle.with_metadata(|m| m.torrent_bytes.clone()) else {
            return;
        };
        if file.is_empty() || file.len() > CLOSED_FILE_LIMIT {
            return;
        }
        let mut closed = self.closed.lock().unwrap_or_else(|e| e.into_inner());
        closed.push_front(ClosedTorrent {
            info_hash,
            file,
            peers: known_peers(&handle),
        });
        closed.truncate(CLOSED_KEPT);
    }

    /// Takes what [`remember`](Self::remember) kept of this torrent. Taken and not read: when
    /// it doesn't open from it, the next try asks for the metadata as if it were new.
    fn recall(&self, info_hash: &str) -> Option<ClosedTorrent> {
        let mut closed = self.closed.lock().unwrap_or_else(|e| e.into_inner());
        let i = closed.iter().position(|t| t.info_hash == info_hash)?;
        closed.remove(i)
    }

    async fn add(&self, source: &TorrentSource) -> Result<(Arc<librqbit::ManagedTorrent>, bool)> {
        // Each torrent gets a folder named here, never after the torrent: its name comes from
        // whoever made it.
        let folder = source
            .info_hash()
            .unwrap_or_else(|| format!("t{}", self.next_folder.fetch_add(1, Ordering::Relaxed)));
        let magnet = source.to_magnet();
        let known = source.info_hash().and_then(|hash| self.recall(&hash));
        let (torrent, options) = match known {
            // This add-on may know other trackers than the one that opened it before.
            Some(known) => (
                AddTorrent::from_bytes(known.file),
                AddTorrentOptions {
                    initial_peers: Some(known.peers),
                    trackers: librqbit::Magnet::parse(&magnet).ok().map(|m| m.trackers),
                    ..add_options(folder)
                },
            ),
            None => (AddTorrent::from_url(magnet), add_options(folder)),
        };
        // Resolving a magnet's metadata waits for peers; without a bound a dead torrent would
        // leave the player spinning forever.
        let response = tokio::time::timeout(
            METADATA_TIMEOUT,
            self.state.session.add_torrent(torrent, Some(options)),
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
    /// A stream still reading the old file is cut: the player is moving on from it. It nearly
    /// always holds the pack still (the next episode opens before the last one closes), so
    /// another hold is no reason to skip this: a watched season would never leave the disk.
    async fn without_other_files(
        &self,
        handle: Arc<librqbit::ManagedTorrent>,
        file_idx: usize,
    ) -> Result<(Arc<librqbit::ManagedTorrent>, bool)> {
        // Opened ahead: what came of it isn't fetched all over again, where there is room for the
        // rest of it beside what was watched.
        if self.is_ahead(&handle, file_idx) && self.fits(to_come(&handle, file_idx)?) {
            return Ok((handle, false));
        }
        let progress = handle.stats().file_progress;
        let torrent = handle.with_metadata(|m| m.torrent_bytes.clone())?;
        if !needs_fresh_copy(handle.only_files().as_deref(), &progress, file_idx)
            || torrent.is_empty()
        {
            return Ok((handle, false));
        }
        let key = handle.info_hash().as_string();
        // Opens of the same torrent wait until the copy is back (their hold is kept: holds are
        // counted by hash, and the copy has the same one).
        self.holders
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .closing
            .insert(key.clone());
        let _closing = Closing::new(&self.holders, &key);
        self.forget_ahead(&key);
        let peers = known_peers(&handle);
        tracing::info!(
            stale = stale_bytes(&progress, file_idx),
            peers = peers.len(),
            "dropping files already watched from a reused torrent"
        );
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
        let fresh = response
            .into_handle()
            .context("torrent was not added to the session")?;
        Ok((fresh, true))
    }

    /// Pick the file, check it fits and start downloading it. Answers which copy of the torrent it is
    /// in, a fresh one maybe, and the file.
    async fn prepare(
        &self,
        handle: &Arc<librqbit::ManagedTorrent>,
        added: bool,
        (source, hint, turn): (&TorrentSource, &FileHint, Turn),
        guard: &mut HoldGuard,
    ) -> Result<(usize, usize, String)> {
        let session = &self.state.session;
        let mut files: Vec<(String, u64)> = handle.with_metadata(|m| {
            m.file_infos
                .iter()
                .map(|f| (f.relative_filename.to_string_lossy().into_owned(), f.len))
                .collect()
        })?;
        let file_idx = match source.file_idx() {
            Some(i) if i < files.len() => i,
            Some(i) => bail!("file index {i} out of range ({} files)", files.len()),
            // Stable code the UI translates; automatic mode goes on to the next source.
            None if files.is_empty() => bail!("torrent has no files"),
            None => pick_file(&files, hint).context("episode_not_in_torrent")?,
        };
        let mut chosen = HashSet::from([file_idx]);
        // Before the space check, so the watched episodes it drops count as free.
        let handle = if turn == Turn::Next {
            // What plays may come from this torrent too: its files stay. Of this one only the
            // beginning comes, for being read, so it isn't chosen.
            chosen = HashSet::from_iter(handle.only_files().unwrap_or_default());
            let kept = |i| i == file_idx || chosen.contains(&i);
            if bytes_besides(&handle.stats().file_progress, kept) >= LEFT_LIMIT {
                bail!("no_space");
            }
            handle.clone()
        } else if added {
            handle.clone()
        } else {
            let (fresh, swapped) = self.without_other_files(handle.clone(), file_idx).await?;
            if swapped {
                guard.set_added(fresh.clone());
            }
            fresh
        };
        let handle = &handle;

        // Checked before any byte is written. What is here already takes no more room.
        let to_come = to_come(handle, file_idx)?;
        if !self.fits(to_come) {
            tracing::warn!(to_come, "not enough free space for this torrent");
            bail!("no_space");
        }

        handle
            .wait_until_initialized()
            .await
            .context("checking torrent data")?;
        session
            .update_only_files(handle, &chosen)
            .await
            .context("selecting file")?;
        let info_hash = handle.info_hash().as_string();
        if turn == Turn::Next {
            let reading = handle.clone().stream(file_idx).await?;
            *self.ahead.lock().unwrap_or_else(|e| e.into_inner()) = Some(Ahead {
                info_hash,
                file_idx,
                _reading: Box::new(reading),
            });
        } else {
            self.forget_ahead(&info_hash);
        }
        self.wake(handle).await.context("starting torrent")?;
        Ok((handle.id(), file_idx, files.swap_remove(file_idx).0))
    }

    fn is_ahead(&self, handle: &librqbit::ManagedTorrent, file_idx: usize) -> bool {
        let ahead = self.ahead.lock().unwrap_or_else(|e| e.into_inner());
        ahead.as_ref().is_some_and(|a| {
            a.file_idx == file_idx && a.info_hash == handle.info_hash().as_string()
        })
    }

    /// Nothing more is fetched of what was opened ahead from this torrent.
    fn forget_ahead(&self, info_hash: &str) {
        let mut ahead = self.ahead.lock().unwrap_or_else(|e| e.into_inner());
        ahead.take_if(|a| a.info_hash == info_hash);
    }

    /// Whether this many more bytes fit on the disk. When it can't be read, they are tried.
    fn fits(&self, to_come: u64) -> bool {
        #[cfg(test)]
        if let Some(free) = *self.free.lock().unwrap() {
            return fits_on_disk(to_come, free);
        }
        fs4::available_space(&self.cache_dir).map_or(true, |free| fits_on_disk(to_come, free))
    }

    fn torrent(&self, info_hash: &str) -> Option<Arc<librqbit::ManagedTorrent>> {
        let id = Id20::from_str(info_hash).ok()?;
        self.state.session.get(TorrentIdOrHash::Hash(id))
    }

    /// How the torrent is doing; `None` while it isn't live (before its metadata arrives).
    pub fn stats(&self, info_hash: &str) -> Option<LiveStats> {
        let stats = self.torrent(info_hash)?.stats();
        let live = stats.live?;
        Some(LiveStats {
            done: stats.finished,
            peers: live.snapshot.peer_stats.live,
            speed: live.download_speed.to_string(),
        })
    }

    /// Starts a torrent that is paused; one already running stays as it is.
    async fn wake(&self, handle: &Arc<librqbit::ManagedTorrent>) -> Result<()> {
        if !handle.is_paused() {
            return Ok(());
        }
        match self.state.session.unpause(handle).await {
            // Somebody else started it meanwhile.
            Err(_) if !handle.is_paused() => Ok(()),
            woken => woken,
        }
    }

    /// Stops the traffic of a torrent both ways until it is [resumed](Self::resume) or opened
    /// again. What was downloaded stays, and so does a stream the player has open.
    pub async fn rest(&self, info_hash: &str) -> Result<()> {
        let Some(handle) = self.torrent(info_hash).filter(|h| h.live().is_some()) else {
            return Ok(());
        };
        let session = &self.state.session;
        session.pause(&handle).await.context("pausing torrent")?;
        // librqbit (9.1.0) loses a piece it was checking at that moment: no longer on its way,
        // not here yet, and refused as a repeat when it comes again, so the film would stop
        // there for good. Choosing the file anew asks for every piece that isn't here. Not needed
        // once https://github.com/ikatson/rqbit/issues/773 is fixed.
        if let Some(chosen) = handle.only_files() {
            for files in [HashSet::new(), HashSet::from_iter(chosen)] {
                session
                    .update_only_files(&handle, &files)
                    .await
                    .context("selecting file again")?;
            }
        }
        Ok(())
    }

    /// Back from a [`rest`](Self::rest), or this device's network is back. The peers lost with
    /// the network sleep for longer at each try, and their addresses are ignored meanwhile,
    /// whoever sends them: a torrent left with nobody starts over, asking the trackers and the
    /// DHT anew.
    pub async fn resume(&self, info_hash: &str) -> Result<()> {
        // Held meanwhile: started after a close deleted it, it would run on with nobody to stop it.
        let held = |h: &mut Holders| h.count.contains_key(info_hash) && h.hold(info_hash);
        if !held(&mut self.holders.lock().unwrap_or_else(|e| e.into_inner())) {
            return Ok(());
        }
        let resumed = async {
            let Some(handle) = self.torrent(info_hash) else {
                return Ok(());
            };
            let stats = handle.stats();
            let peers = stats.live.map(|l| l.snapshot.peer_stats.live);
            if left_alone(peers, stats.finished) {
                self.rest(info_hash).await?;
            }
            self.wake(&handle).await.context("resuming torrent")
        }
        .await;
        self.close(info_hash).await?;
        resumed
    }

    /// Let go of one [`open`](Self::open). The torrent stops and its data is deleted once
    /// nothing holds it.
    pub async fn close(&self, info_hash: &str) -> Result<()> {
        let id = Id20::from_str(info_hash).context("invalid info hash")?;
        let key = id.as_string();
        if !self
            .holders
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .release(&key)
        {
            return Ok(());
        }
        let _closing = Closing::new(&self.holders, &key);
        self.forget_ahead(&key);
        self.remember(key.clone());
        self.state
            .session
            .delete(TorrentIdOrHash::Hash(id), true)
            .await
    }

    /// [`close`](Self::close) for what [`open_next`](Self::open_next) opened: it also stops coming
    /// where the film playing holds the same season pack.
    pub async fn close_next(&self, info_hash: &str) -> Result<()> {
        self.forget_ahead(info_hash);
        self.close(info_hash).await
    }

    /// Stop every torrent and the HTTP server, then delete the cache. Called on app exit.
    pub async fn shutdown(&self) {
        self.server.abort();
        // Cut live HTTP stream tasks first so they drop open librqbit file handles before
        // `session.stop()` and `clear_cache()` (important on Windows).
        cancel_live(&self.state.live);
        self.ahead.lock().unwrap_or_else(|e| e.into_inner()).take();
        self.state.session.stop().await;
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
        ratelimits: LimitsConfig {
            upload_bps: Some(UPLOAD_LIMIT),
            download_bps: None,
        },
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

/// Whether a torrent has to start over to find somebody: running (`peers` connected now, `None`
/// while it isn't), with data still to come and nobody to get it from.
fn left_alone(peers: Option<u32>, finished: bool) -> bool {
    peers == Some(0) && !finished
}

/// The addresses of the peers worth asking again: the ones connected now, and the ones librqbit let
/// go of because they have it all and the files chosen are all here.
fn known_peers(handle: &librqbit::ManagedTorrent) -> Vec<SocketAddr> {
    let Some(live) = handle.live() else {
        return Vec::new();
    };
    // librqbit keeps this filter's name to itself: it is only reached by its serialized form.
    let everybody = MapDeserializer::<_, ValueError>::new([("state", "all")].into_iter());
    live.per_peer_stats_snapshot(Deserialize::deserialize(everybody).unwrap_or_default())
        .peers
        .into_iter()
        .filter(|(_, peer)| matches!(peer.state, "live" | "not needed"))
        .filter_map(|(addr, _)| addr.parse().ok())
        .collect()
}

/// Bytes of file `file_idx` that aren't here yet.
fn to_come(handle: &librqbit::ManagedTorrent, file_idx: usize) -> Result<u64> {
    let len = handle.with_metadata(|m| m.file_infos.get(file_idx).map_or(0, |f| f.len))?;
    // None before the torrent's folder was looked at.
    let here = handle.stats().file_progress.get(file_idx).copied();
    Ok(len.saturating_sub(here.unwrap_or(0)))
}

/// Bytes downloaded for the files that aren't `kept`.
fn bytes_besides(file_progress: &[u64], kept: impl Fn(usize) -> bool) -> u64 {
    let others = file_progress.iter().enumerate().filter(|(i, _)| !kept(*i));
    others.map(|(_, bytes)| bytes).sum()
}

/// Bytes downloaded for other files than `file_idx`.
fn stale_bytes(file_progress: &[u64], file_idx: usize) -> u64 {
    bytes_besides(file_progress, |i| i == file_idx)
}

/// Whether a reused torrent should be swapped for a fresh copy holding only `file_idx`: it was
/// downloading another file, and the other files hold a lot of data.
fn needs_fresh_copy(only_files: Option<&[usize]>, file_progress: &[u64], file_idx: usize) -> bool {
    only_files != Some(&[file_idx][..]) && stale_bytes(file_progress, file_idx) >= STALE_LIMIT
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

    /// What the player's line about a torrent is made of, and its rule about sources with no peer:
    /// nothing until the torrent is live, then a count and a speed as text.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn stats_are_a_peer_count_and_a_speed_once_the_torrent_is_live() {
        let root = scratch_dir("stats");
        let cache = root.join("torrents");
        std::fs::create_dir_all(&cache).unwrap();
        // No DHT, no local discovery and no tracker: nothing leaves this machine.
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
        let engine = StreamEngine::serve(session.clone(), cache).await.unwrap();
        assert_eq!(engine.stats("not a hash"), None);
        assert_eq!(engine.stats(&"ab".repeat(20)), None, "not added");

        let handle = session
            .add_torrent(
                AddTorrent::from_bytes(torrent_with(&[vec!["movie.mkv".into()]])),
                Some(add_options("folder".into())),
            )
            .await
            .unwrap()
            .into_handle()
            .unwrap();
        let hash = handle.info_hash().as_string();
        handle.wait_until_initialized().await.unwrap();
        assert_eq!(engine.stats(&hash), None, "added, not started");

        session.unpause(&handle).await.unwrap();
        let live = LiveStats {
            peers: 0,
            speed: "0.00 MiB/s".into(),
            done: false,
        };
        assert_eq!(engine.stats(&hash), Some(live), "started, nobody there");
        engine.shutdown().await;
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
    fn only_a_torrent_left_with_nobody_starts_over() {
        assert!(left_alone(Some(0), false));
        assert!(!left_alone(Some(1), false), "somebody is there");
        assert!(!left_alone(Some(0), true), "nothing more to come");
        assert!(!left_alone(None, false), "not running");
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

    /// A torrent whose hash is only known once it is in the session (a magnet that doesn't
    /// spell it) is held after being added. When that hold can't be had, the torrent goes out
    /// again: nobody holds it, so no close would ever delete it.
    #[tokio::test]
    async fn a_torrent_that_cannot_be_held_is_taken_out_again() {
        let holders = Mutex::new(Holders::default());
        assert!(holders.lock().unwrap().hold("abc"));
        assert!(holders.lock().unwrap().release("abc")); // closing, never closed
        let taken_out = std::cell::Cell::new(false);
        let take_out = || async { taken_out.set(true) };
        let short = std::time::Duration::from_millis(100);
        let r = hold_or_take_out(&holders, "abc", short, take_out).await;
        assert_eq!(r.unwrap_err().to_string(), "torrent_busy");
        assert!(taken_out.get());

        // Held: it stays, and the caller learns whether it had to wait.
        holders.lock().unwrap().closed("abc");
        taken_out.set(false);
        let take_out = || async { taken_out.set(true) };
        let waited = hold_or_take_out(&holders, "abc", short, take_out).await;
        assert!(!waited.unwrap());
        assert!(!taken_out.get());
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

    /// A cancelled `open()` whose future is dropped mid-flight releases its hold cleanly.
    #[test]
    fn a_dropped_open_releases_its_hold() {
        let holders = Arc::new(Mutex::new(Holders::default()));
        assert!(holders.lock().unwrap().hold("abc"));
        {
            let _guard = HoldGuard::new(holders.clone(), None, "abc".into());
            assert_eq!(holders.lock().unwrap().count.get("abc"), Some(&1));
        }
        assert_eq!(holders.lock().unwrap().count.get("abc"), None);
        assert!(
            holders.lock().unwrap().hold("abc"),
            "closing mark cleared after drop"
        );
    }

    #[test]
    fn cancel_live_cancels_and_drains_all_tokens() {
        let live = Mutex::new(VecDeque::new());
        let a = CancellationToken::new();
        let b = CancellationToken::new();
        live.lock().unwrap().push_back(a.clone());
        live.lock().unwrap().push_back(b.clone());
        cancel_live(&live);
        assert!(a.is_cancelled() && b.is_cancelled());
        assert!(live.lock().unwrap().is_empty());
    }
}
