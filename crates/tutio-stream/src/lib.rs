//! In-process torrent streaming for Tutio.
//!
//! A [`StreamEngine`] owns a librqbit session plus a tiny HTTP server bound to
//! `127.0.0.1` on a random port. Every URL carries a random per-session token, so
//! web pages and other local processes cannot drive or read from it.
//! The player (mpv) consumes the returned URL and seeks with HTTP `Range` requests;
//! librqbit prioritises the pieces around the current read position.

use std::collections::HashSet;
use std::io::SeekFrom;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::Arc;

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
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio_util::io::ReaderStream;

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
            Self::Magnet(_) => None,
        }
    }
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
}

pub struct StreamEngine {
    state: ServerState,
    addr: SocketAddr,
    cache_dir: PathBuf,
    server: tokio::task::JoinHandle<()>,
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
        let state = ServerState { session, token };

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
        })
    }

    /// Add the torrent (or reuse it), select the file to play and return its local URL.
    pub async fn open(&self, source: &TorrentSource) -> Result<OpenedStream> {
        let session = &self.state.session;
        // Resolving a magnet's metadata waits for peers; without a bound a dead torrent
        // would leave the player spinning forever.
        let response = tokio::time::timeout(
            METADATA_TIMEOUT,
            session.add_torrent(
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
        let handle = response
            .into_handle()
            .context("torrent was not added to the session")?;

        let files: Vec<(String, u64)> = handle.with_metadata(|m| {
            m.file_infos
                .iter()
                .map(|f| (f.relative_filename.to_string_lossy().into_owned(), f.len))
                .collect()
        })?;
        let file_idx = match source.file_idx() {
            Some(i) if i < files.len() => i,
            Some(i) => bail!("file index {i} out of range ({} files)", files.len()),
            None => pick_video_file(&files).context("torrent has no files")?,
        };

        // Checked before any byte is written. When the disk can't be read, try anyway.
        if let Ok(available) = fs4::available_space(&self.cache_dir) {
            let len = files[file_idx].1;
            if !fits_on_disk(len, available) {
                tracing::warn!(len, available, "not enough free space for this torrent");
                session.delete(handle.id().into(), true).await.ok();
                bail!("no_space");
            }
        }

        handle
            .wait_until_initialized()
            .await
            .context("checking torrent data")?;
        session
            .update_only_files(&handle, &HashSet::from([file_idx]))
            .await
            .context("selecting file")?;
        if handle.is_paused() {
            session.unpause(&handle).await.context("starting torrent")?;
        }

        let info_hash = handle.info_hash().as_string();
        let (file_name, file_len) = files[file_idx].clone();
        Ok(OpenedStream {
            url: format!(
                "http://{}/{}/{}/{}",
                self.addr, self.state.token, info_hash, file_idx
            ),
            info_hash,
            file_idx,
            file_name,
            file_len,
        })
    }

    /// Live statistics (speed, peers, progress) as JSON for the UI.
    pub fn stats(&self, info_hash: &str) -> Option<serde_json::Value> {
        let id = Id20::from_str(info_hash).ok()?;
        let handle = self.state.session.get(TorrentIdOrHash::Hash(id))?;
        serde_json::to_value(handle.stats()).ok()
    }

    /// Stop a torrent and delete its data. Called when playback ends.
    pub async fn close(&self, info_hash: &str) -> Result<()> {
        let id = Id20::from_str(info_hash).context("invalid info hash")?;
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

/// Prefer the largest video file; fall back to the largest file of any kind.
fn pick_video_file(files: &[(String, u64)]) -> Option<usize> {
    let is_video = |name: &str| {
        Path::new(name)
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| VIDEO_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
    };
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

/// Parse a single `bytes=start-end` range. Multi-range requests are not supported
/// (players never send them) and fall back to the full body.
fn parse_range(headers: &HeaderMap, len: u64) -> Option<(u64, u64)> {
    let value = headers.get(header::RANGE)?.to_str().ok()?;
    let spec = value.strip_prefix("bytes=")?;
    if spec.contains(',') || len == 0 {
        return None;
    }
    let (start, end) = spec.split_once('-')?;
    let (start, end) = match (start.trim(), end.trim()) {
        ("", suffix) => {
            let n: u64 = suffix.parse().ok()?;
            (len.saturating_sub(n), len - 1)
        }
        (s, "") => (s.parse().ok()?, len - 1),
        (s, e) => (s.parse().ok()?, e.parse::<u64>().ok()?.min(len - 1)),
    };
    (start <= end && start < len).then_some((start, end))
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
    let mut stream = handle.stream(file_idx).await?;
    let len = stream.len();

    let mut builder = Response::builder()
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_TYPE, content_type(&name));

    let body = match parse_range(headers, len) {
        Some((start, end)) => {
            stream.seek(SeekFrom::Start(start)).await?;
            let count = end - start + 1;
            builder = builder
                .status(StatusCode::PARTIAL_CONTENT)
                .header(header::CONTENT_LENGTH, count)
                .header(
                    header::CONTENT_RANGE,
                    HeaderValue::from_str(&format!("bytes {start}-{end}/{len}"))?,
                );
            Body::from_stream(ReaderStream::with_capacity(stream.take(count), 64 * 1024))
        }
        None if headers.contains_key(header::RANGE) && len > 0 => {
            return Ok(Response::builder()
                .status(StatusCode::RANGE_NOT_SATISFIABLE)
                .header(header::CONTENT_RANGE, format!("bytes */{len}"))
                .body(Body::empty())?);
        }
        None => {
            builder = builder
                .status(StatusCode::OK)
                .header(header::CONTENT_LENGTH, len);
            Body::from_stream(ReaderStream::with_capacity(stream, 64 * 1024))
        }
    };
    Ok(builder.body(body)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_a_reserve_free() {
        let gb = 1u64 << 30;
        assert!(fits_on_disk(2 * gb, 4 * gb));
        assert!(fits_on_disk(3 * gb, 4 * gb));
        assert!(!fits_on_disk(3 * gb + 1, 4 * gb));
        assert!(!fits_on_disk(u64::MAX, u64::MAX));
    }

    fn range(v: &str, len: u64) -> Option<(u64, u64)> {
        let mut h = HeaderMap::new();
        h.insert(header::RANGE, HeaderValue::from_str(v).unwrap());
        parse_range(&h, len)
    }

    #[test]
    fn parses_byte_ranges() {
        assert_eq!(range("bytes=0-", 100), Some((0, 99)));
        assert_eq!(range("bytes=10-19", 100), Some((10, 19)));
        assert_eq!(range("bytes=90-500", 100), Some((90, 99)));
        assert_eq!(range("bytes=-10", 100), Some((90, 99)));
        assert_eq!(range("bytes=100-", 100), None);
        assert_eq!(range("bytes=5-1", 100), None);
        assert_eq!(range("bytes=0-1,5-6", 100), None);
        assert_eq!(range("items=0-1", 100), None);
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
