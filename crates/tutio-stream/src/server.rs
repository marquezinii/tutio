//! The local HTTP server the player reads from: byte ranges, content types, and a cap on how
//! many streams are served at once.

use std::collections::VecDeque;
use std::io::SeekFrom;
use std::path::Path;
use std::str::FromStr;
use std::sync::Mutex;

use anyhow::{Context, Result};
use axum::body::Body;
use axum::extract::{Path as UrlPath, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use librqbit::api::TorrentIdOrHash;
use librqbit::dht::Id20;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncSeekExt};
use tokio_stream::StreamExt;
use tokio_util::io::ReaderStream;
use tokio_util::sync::CancellationToken;

use crate::ServerState;

/// Streams served at once. librqbit gives each open file stream one of its 8 blocking permits
/// and needs the same permits to write downloaded pieces: with every permit held by readers,
/// nothing is written and every reader waits forever. Players drop old connections after a
/// seek, but not always at once, so the oldest is cut when a new one would pass this.
const MAX_STREAMS: usize = 4;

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
    let mut live = live.lock().unwrap_or_else(|e| e.into_inner());
    live.retain(|t| !t.is_cancelled());
    while live.len() >= MAX_STREAMS {
        if let Some(old) = live.pop_front() {
            old.cancel();
        }
    }
    live.push_back(token.clone());
    token
}

pub(crate) async fn serve_file(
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
    let token = admit(&state.live);
    let place = token.clone().drop_guard();
    let mut stream = tokio::select! {
        _ = token.cancelled() => anyhow::bail!("stream cancelled"),
        res = handle.stream(file_idx) => res?,
    };
    let len = stream.len();

    let mut builder = Response::builder()
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_TYPE, content_type(&name));

    let body = match parse_range(headers, len) {
        Range::Part(start, end) => {
            tokio::select! {
                _ = token.cancelled() => anyhow::bail!("stream cancelled"),
                res = stream.seek(SeekFrom::Start(start)) => res?,
            };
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
    use crate::select::is_video;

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
}
