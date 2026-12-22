//! The update package's download, resumable: a download cut short (Wi-Fi gone, Tutio closed,
//! the laptop asleep) is kept beside the package and the next look asks only for the rest
//! (HTTP Range). The half file remembers which release it belongs to (its signature, in
//! `.part.sig`), so a rebuilt release starts over. What arrives is not trusted here: the caller
//! checks the whole file against the release's minisign signature before using it.
//!
//! The speed is not decided here either: `pace.rs` says when the download may go on and how
//! fast. Told to wait, it lets go of the connection (one kept open would go on filling buffers)
//! and asks for the rest when its turn comes, as it does after a connection that breaks.

use std::path::Path;
use std::time::Duration;

use anyhow::{Context, bail};
use reqwest::StatusCode;
use reqwest::header::{ACCEPT, CONTENT_RANGE, RANGE};
use tokio::io::AsyncWriteExt;

use crate::pace::Pace;

/// Waits before asking for the rest after a connection that broke. As many tries in a row; one
/// that brings something starts the count again.
const RECONNECT: [Duration; 3] = [
    Duration::from_secs(1),
    Duration::from_secs(3),
    Duration::from_secs(8),
];

/// The disk has no room for the download (or the space it needs afterwards).
#[derive(Debug)]
pub struct NoSpace;

impl std::fmt::Display for NoSpace {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("not enough free space")
    }
}

impl std::error::Error for NoSpace {}

/// Whether `e` is (or was caused by) a full disk.
pub fn is_no_space(e: &anyhow::Error) -> bool {
    e.is::<NoSpace>()
        || e.chain().any(|cause| {
            cause
                .downcast_ref::<std::io::Error>()
                .is_some_and(|io| io.kind() == std::io::ErrorKind::StorageFull)
        })
}

/// How the file came: in one go, or partly from what an earlier download left (a bad file is
/// then more likely a damaged leftover, a power cut say, than a broken release).
#[derive(Debug, PartialEq)]
pub enum Fetched {
    Whole,
    Resumed,
}

/// How one request ended, when it didn't fail.
enum Part {
    Whole,
    /// The line was wanted for something else before the end.
    LetGo,
}

/// Downloads `url` to `dest` (written as `<dest>.part`, renamed once whole), continuing a
/// part left for the same `tag`. `room(total, still_to_come)` says whether the disk can take
/// it; `pace` when to go on and how fast; `progress` gets `(downloaded, total)`.
pub async fn fetch(
    client: &reqwest::Client,
    url: &str,
    dest: &Path,
    tag: &str,
    room: impl Fn(u64, u64) -> bool,
    mut pace: Pace,
    mut progress: impl FnMut(u64, Option<u64>),
) -> anyhow::Result<Fetched> {
    if let Some(dir) = dest.parent() {
        tokio::fs::create_dir_all(dir).await?;
    }
    let part = dest.with_extension("part");
    let tag_file = dest.with_extension("part.sig");
    let same_release = tokio::fs::read_to_string(&tag_file)
        .await
        .is_ok_and(|s| s.trim() == tag.trim());
    if !same_release {
        tokio::fs::remove_file(&part).await.ok();
        tokio::fs::write(&tag_file, tag.trim()).await?;
    }
    // Whether the file starts with what an earlier download left: what this one resumes of its
    // own doesn't count.
    let mut leftover = size(&part).await > 0;
    let mut broken = 0;
    loop {
        pace.may_start().await;
        let before = size(&part).await;
        let got = fetch_part(
            client,
            url,
            &part,
            &room,
            &mut pace,
            &mut progress,
            &mut leftover,
        )
        .await;
        match got {
            Ok(Part::Whole) => break,
            Ok(Part::LetGo) => broken = 0,
            Err(e) => {
                // A full disk needs the space more than the half download; anything else keeps
                // it for the next look.
                if is_no_space(&e) {
                    tokio::fs::remove_file(&part).await.ok();
                    tokio::fs::remove_file(&tag_file).await.ok();
                    return Err(e);
                }
                if size(&part).await > before {
                    broken = 0;
                }
                let Some(wait) = RECONNECT.get(broken).filter(|_| connection_broke(&e)) else {
                    return Err(e);
                };
                tracing::debug!(error = %format!("{e:#}"), "the download's connection broke");
                broken += 1;
                tokio::time::sleep(*wait).await;
            }
        }
    }
    tokio::fs::rename(&part, dest).await?;
    tokio::fs::remove_file(&tag_file).await.ok();
    Ok(if leftover {
        Fetched::Resumed
    } else {
        Fetched::Whole
    })
}

async fn size(file: &Path) -> u64 {
    tokio::fs::metadata(file).await.map_or(0, |m| m.len())
}

/// The answer ended before the file did.
#[derive(Debug)]
struct Cut {
    at: u64,
    of: u64,
}

impl std::fmt::Display for Cut {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ended at {} of {} bytes", self.at, self.of)
    }
}

impl std::error::Error for Cut {}

/// The connection's fault (asking for the rest may work), not the server's answer.
fn connection_broke(e: &anyhow::Error) -> bool {
    e.is::<Cut>()
        || e.downcast_ref::<reqwest::Error>()
            .is_some_and(|e| !e.is_status() && !e.is_builder())
}

async fn fetch_part(
    client: &reqwest::Client,
    url: &str,
    part: &Path,
    room: &impl Fn(u64, u64) -> bool,
    pace: &mut Pace,
    progress: &mut impl FnMut(u64, Option<u64>),
    leftover: &mut bool,
) -> anyhow::Result<Part> {
    let mut have = size(part).await;
    let mut resp = request(client, url, have).await?;
    if have > 0 && resp.status() == StatusCode::RANGE_NOT_SATISFIABLE {
        // Nothing after what is there: Tutio stopped between the last byte and the rename.
        // The signature check then says whether it is whole. Of another size than the file
        // (`bytes */<size>`), it can't be: start over.
        if unsatisfied_size(&resp) == Some(have) {
            progress(have, Some(have));
            return Ok(Part::Whole);
        }
        tokio::fs::remove_file(part).await.ok();
        have = 0;
        resp = request(client, url, 0).await?;
    }
    let mut resp = resp.error_for_status()?;
    let resumed = have > 0 && resp.status() == StatusCode::PARTIAL_CONTENT;
    let (mut file, mut downloaded, total) = if resumed {
        let Some((start, total)) = content_range(&resp) else {
            tokio::fs::remove_file(part).await.ok();
            bail!("partial answer without a range");
        };
        if start != have {
            tokio::fs::remove_file(part).await.ok();
            bail!("server resumed at {start}, not {have}");
        }
        let file = tokio::fs::OpenOptions::new()
            .append(true)
            .open(part)
            .await
            .context("opening the update file")?;
        (file, have, total)
    } else {
        // The whole file: nothing kept, or the server ignored the range.
        let file = tokio::fs::File::create(part)
            .await
            .context("creating the update file")?;
        *leftover = false;
        (file, 0, resp.content_length())
    };
    if let Some(total) = total
        && !room(total, total.saturating_sub(downloaded))
    {
        drop(file);
        return Err(NoSpace.into());
    }
    progress(downloaded, total);
    loop {
        let chunk = tokio::select! {
            biased;
            () = pace.must_stop() => {
                file.flush().await?;
                return Ok(Part::LetGo);
            }
            chunk = resp.chunk() => chunk,
        };
        let chunk = match chunk {
            Ok(Some(chunk)) => chunk,
            Ok(None) => break,
            Err(e) => {
                // What arrived counts, for the next request to go on from.
                file.flush().await?;
                return Err(e.into());
            }
        };
        file.write_all(&chunk).await?;
        downloaded += chunk.len() as u64;
        progress(downloaded, total);
        pace.took(chunk.len()).await;
    }
    file.flush().await?;
    // A connection that ends early isn't a broken file: it stays, the next look continues.
    if let Some(total) = total
        && downloaded < total
    {
        return Err(Cut {
            at: downloaded,
            of: total,
        }
        .into());
    }
    // On disk before it is renamed and staged: a power cut must not leave a short package
    // where a whole one is expected.
    file.sync_all().await?;
    Ok(Part::Whole)
}

/// A 416's `Content-Range: bytes */<size>`: how big the file really is.
fn unsatisfied_size(resp: &reqwest::Response) -> Option<u64> {
    let value = resp.headers().get(CONTENT_RANGE)?.to_str().ok()?;
    value.strip_prefix("bytes */")?.trim().parse().ok()
}

async fn request(
    client: &reqwest::Client,
    url: &str,
    from: u64,
) -> reqwest::Result<reqwest::Response> {
    let mut req = client.get(url).header(ACCEPT, "application/octet-stream");
    if from > 0 {
        req = req.header(RANGE, format!("bytes={from}-"));
    }
    req.send().await
}

/// `Content-Range: bytes <start>-<end>/<total>`: where the answer starts, and the whole size
/// when the server says it.
fn content_range(resp: &reqwest::Response) -> Option<(u64, Option<u64>)> {
    let value = resp.headers().get(CONTENT_RANGE)?.to_str().ok()?;
    let (span, total) = value.strip_prefix("bytes ")?.split_once('/')?;
    let start = span.split_once('-')?.0.trim().parse().ok()?;
    Some((start, total.trim().parse().ok()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pace::Turn;
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};
    use std::time::Instant;
    use tokio::io::{AsyncBufReadExt, BufReader};
    use tokio::sync::watch;
    use wiremock::matchers::{header, header_exists, method};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("tutio-desk-dl-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&d).ok();
        d
    }

    fn client() -> reqwest::Client {
        reqwest::Client::new()
    }

    /// Nothing else wants the line.
    fn full_speed() -> Pace {
        Pace::new(watch::channel(Turn::Full).1)
    }

    /// What an earlier download of the release `tag` left beside `dest`.
    fn leave_part(dest: &Path, bytes: &[u8], tag: &str) {
        std::fs::create_dir_all(dest.parent().unwrap()).unwrap();
        std::fs::write(dest.with_extension("part"), bytes).unwrap();
        std::fs::write(dest.with_extension("part.sig"), tag).unwrap();
    }

    /// A download with room for anything and nobody watching its progress.
    async fn download(server: &MockServer, dest: &Path, tag: &str) -> anyhow::Result<Fetched> {
        let (url, room) = (server.uri(), |_, _| true);
        fetch(&client(), &url, dest, tag, room, full_speed(), |_, _| {}).await
    }

    #[tokio::test]
    async fn a_whole_download_is_renamed_once_complete() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(b"package".to_vec()))
            .mount(&server)
            .await;
        let d = dir("whole");
        let dest = d.join("tutio-1.2.2026.pkg");
        let mut last = (0, None);
        fetch(
            &client(),
            &server.uri(),
            &dest,
            "sig-a",
            |_, _| true,
            full_speed(),
            |a, b| last = (a, b),
        )
        .await
        .unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), b"package");
        assert_eq!(last, (7, Some(7)));
        assert!(!dest.with_extension("part").exists());
        assert!(!dest.with_extension("part.sig").exists());
        std::fs::remove_dir_all(d).ok();
    }

    #[tokio::test]
    async fn a_cut_download_continues_where_it_stopped() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(header("range", "bytes=4-"))
            .respond_with(
                ResponseTemplate::new(206)
                    .insert_header("content-range", "bytes 4-9/10")
                    .set_body_bytes(b"456789".to_vec()),
            )
            .mount(&server)
            .await;
        let d = dir("resume");
        let dest = d.join("tutio-1.2.2026.pkg");
        leave_part(&dest, b"0123", "sig-a");
        let mut first = None;
        fetch(
            &client(),
            &server.uri(),
            &dest,
            "sig-a",
            |_, _| true,
            full_speed(),
            |a, _| {
                first.get_or_insert(a);
            },
        )
        .await
        .unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), b"0123456789");
        assert_eq!(first, Some(4), "progress starts at what was kept");
        std::fs::remove_dir_all(d).ok();
    }

    #[tokio::test]
    async fn a_part_of_another_release_starts_over() {
        let server = MockServer::start().await;
        // Any range request would get a wrong answer: there must be none.
        Mock::given(method("GET"))
            .and(header_exists("range"))
            .respond_with(ResponseTemplate::new(500))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(b"new".to_vec()))
            .mount(&server)
            .await;
        let d = dir("other");
        let dest = d.join("tutio-1.2.2026.pkg");
        leave_part(&dest, b"old bytes", "sig-old");
        download(&server, &dest, "sig-new").await.unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), b"new");
        std::fs::remove_dir_all(d).ok();
    }

    #[tokio::test]
    async fn a_server_that_ignores_the_range_sends_it_all_again() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(b"0123456789".to_vec()))
            .mount(&server)
            .await;
        let d = dir("norange");
        let dest = d.join("tutio-1.2.2026.pkg");
        leave_part(&dest, b"0123", "sig-a");
        download(&server, &dest, "sig-a").await.unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), b"0123456789");
        std::fs::remove_dir_all(d).ok();
    }

    #[tokio::test]
    async fn a_resume_at_the_wrong_place_is_dropped() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(
                ResponseTemplate::new(206)
                    .insert_header("content-range", "bytes 2-9/10")
                    .set_body_bytes(b"23456789".to_vec()),
            )
            .mount(&server)
            .await;
        let d = dir("wrongplace");
        let dest = d.join("tutio-1.2.2026.pkg");
        leave_part(&dest, b"0123", "sig-a");
        let got = download(&server, &dest, "sig-a").await;
        assert!(got.is_err());
        assert!(!dest.exists());
        assert!(
            !dest.with_extension("part").exists(),
            "the next look starts over"
        );
        std::fs::remove_dir_all(d).ok();
    }

    #[tokio::test]
    async fn everything_already_there_is_kept() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(416).insert_header("content-range", "bytes */4"))
            .mount(&server)
            .await;
        let d = dir("complete");
        let dest = d.join("tutio-1.2.2026.pkg");
        leave_part(&dest, b"0123", "sig-a");
        download(&server, &dest, "sig-a").await.unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), b"0123");
        std::fs::remove_dir_all(d).ok();
    }

    #[tokio::test]
    async fn a_leftover_of_another_size_starts_over() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(header_exists("range"))
            .respond_with(ResponseTemplate::new(416).insert_header("content-range", "bytes */4"))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(b"0123".to_vec()))
            .mount(&server)
            .await;
        let d = dir("bigger");
        let dest = d.join("tutio-1.2.2026.pkg");
        leave_part(&dest, b"0123456", "sig-a");
        let got = download(&server, &dest, "sig-a").await.unwrap();
        assert_eq!(got, Fetched::Whole);
        assert_eq!(std::fs::read(&dest).unwrap(), b"0123");
        std::fs::remove_dir_all(d).ok();
    }

    #[tokio::test]
    async fn how_the_file_came_is_told() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(header("range", "bytes=2-"))
            .respond_with(
                ResponseTemplate::new(206)
                    .insert_header("content-range", "bytes 2-3/4")
                    .set_body_bytes(b"23".to_vec()),
            )
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(b"0123".to_vec()))
            .mount(&server)
            .await;
        let d = dir("how");
        let dest = d.join("tutio-1.2.2026.pkg");
        let whole = download(&server, &dest, "sig-a").await.unwrap();
        assert_eq!(whole, Fetched::Whole);
        std::fs::remove_file(&dest).unwrap();
        leave_part(&dest, b"01", "sig-a");
        let resumed = download(&server, &dest, "sig-a").await.unwrap();
        assert_eq!(resumed, Fetched::Resumed);
        assert_eq!(std::fs::read(&dest).unwrap(), b"0123");
        std::fs::remove_dir_all(d).ok();
    }

    #[tokio::test]
    async fn no_room_stops_before_writing_and_frees_the_part() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(vec![0u8; 1000]))
            .mount(&server)
            .await;
        let d = dir("noroom");
        let dest = d.join("tutio-1.2.2026.pkg");
        let asked = std::cell::Cell::new(None);
        let got = fetch(
            &client(),
            &server.uri(),
            &dest,
            "sig-a",
            |total, left| {
                asked.set(Some((total, left)));
                false
            },
            full_speed(),
            |_, _| {},
        )
        .await;
        let e = got.unwrap_err();
        assert!(is_no_space(&e));
        assert_eq!(asked.get(), Some((1000, 1000)));
        assert!(!dest.exists() && !dest.with_extension("part").exists());
        std::fs::remove_dir_all(d).ok();
    }

    #[tokio::test]
    async fn a_failed_answer_keeps_what_arrived() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(503))
            .mount(&server)
            .await;
        let d = dir("503");
        let dest = d.join("tutio-1.2.2026.pkg");
        leave_part(&dest, b"0123", "sig-a");
        let got = download(&server, &dest, "sig-a").await;
        assert!(got.is_err() && !is_no_space(&got.unwrap_err()));
        assert_eq!(std::fs::read(dest.with_extension("part")).unwrap(), b"0123");
        std::fs::remove_dir_all(d).ok();
    }

    /// A file server on this machine that answers ranges, for what a mock can't do: arrive bit
    /// by bit, break halfway, and notice a client that lets go.
    struct Files {
        url: String,
        /// Where each request started.
        asked: Arc<Mutex<Vec<usize>>>,
        /// Bytes handed to the network so far.
        sent: Arc<std::sync::atomic::AtomicUsize>,
    }

    /// `rate`: bytes per second. `cut`: the first answers end that many bytes in, one per entry.
    async fn serve(body: Arc<Vec<u8>>, rate: usize, cut: Vec<usize>) -> Files {
        use std::sync::atomic::Ordering;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let files = Files {
            url: format!("http://{}/", listener.local_addr().unwrap()),
            asked: Arc::default(),
            sent: Arc::default(),
        };
        let (asked, sent) = (files.asked.clone(), files.sent.clone());
        tokio::spawn(async move {
            let mut cut = cut.into_iter();
            while let Ok((stream, _)) = listener.accept().await {
                let (body, sent, cut) = (body.clone(), sent.clone(), cut.next());
                let asked = asked.clone();
                tokio::spawn(async move {
                    let mut stream = BufReader::new(stream);
                    let mut from = 0;
                    let mut line = String::new();
                    while stream.read_line(&mut line).await.unwrap() > 2 {
                        let lower = line.to_lowercase();
                        if let Some(range) = lower.strip_prefix("range: bytes=") {
                            from = range.trim().trim_end_matches('-').parse().unwrap();
                        }
                        line.clear();
                    }
                    asked.lock().unwrap().push(from);
                    let size = body.len();
                    let status = if from > 0 {
                        format!(
                            "206 Partial Content\r\nContent-Range: bytes {from}-{}/{size}",
                            size - 1
                        )
                    } else {
                        "200 OK".to_owned()
                    };
                    let head = format!(
                        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        size - from
                    );
                    stream.write_all(head.as_bytes()).await.unwrap();
                    let until = cut.map_or(size, |c| (from + c).min(size));
                    // Twenty pieces a second.
                    for piece in body[from..until].chunks((rate / 20).max(1)) {
                        if stream.write_all(piece).await.is_err() || stream.flush().await.is_err() {
                            return; // the client let go
                        }
                        sent.fetch_add(piece.len(), Ordering::SeqCst);
                        tokio::time::sleep(Duration::from_millis(50)).await;
                    }
                });
            }
        });
        files
    }

    impl Files {
        fn asked(&self) -> Vec<usize> {
            self.asked.lock().unwrap().clone()
        }

        fn sent(&self) -> usize {
            self.sent.load(std::sync::atomic::Ordering::SeqCst)
        }
    }

    /// Bytes that show a piece lost, doubled or out of place.
    fn package(len: usize) -> Arc<Vec<u8>> {
        Arc::new((0..len).map(|i| (i * 31 + i / 251) as u8).collect())
    }

    #[tokio::test]
    async fn a_connection_that_breaks_goes_on_from_there_by_itself() {
        let body = package(300_000);
        let files = serve(body.clone(), 10_000_000, vec![100_000, 50_000]).await;
        let d = dir("broken");
        let dest = d.join("tutio-1.2.2026.pkg");
        let pace = full_speed();
        let got = fetch(
            &client(),
            &files.url,
            &dest,
            "a",
            |_, _| true,
            pace,
            |_, _| {},
        )
        .await;
        // All from this download: a bad signature would be the release's.
        assert_eq!(got.unwrap(), Fetched::Whole);
        assert_eq!(std::fs::read(&dest).unwrap(), *body);
        assert_eq!(files.asked(), [0, 100_000, 150_000]);
        std::fs::remove_dir_all(d).ok();
    }

    #[tokio::test]
    async fn beside_a_video_it_keeps_its_pace() {
        let body = package(300_000);
        let files = serve(body.clone(), 50_000_000, vec![]).await;
        let d = dir("paced");
        let dest = d.join("tutio-1.2.2026.pkg");
        let turns = watch::channel(Turn::Paced(200_000)).0;
        let pace = Pace::new(turns.subscribe());
        let start = Instant::now();
        fetch(
            &client(),
            &files.url,
            &dest,
            "a",
            |_, _| true,
            pace,
            |_, _| {},
        )
        .await
        .unwrap();
        let took = start.elapsed().as_secs_f64();
        assert!(
            (1.4..3.0).contains(&took),
            "300 KB at 200 KB/s took {took} s"
        );
        assert_eq!(std::fs::read(&dest).unwrap(), *body);
        assert_eq!(files.asked(), [0], "one request: slow is not stop and go");
        std::fs::remove_dir_all(d).ok();
    }

    /// The film runs short of data, recovers, and ends: the download lets go of the line,
    /// takes up where it stopped, and hurries.
    #[tokio::test]
    async fn it_yields_to_the_video_and_takes_up_where_it_stopped() {
        let body = package(400_000);
        let files = serve(body.clone(), 200_000, vec![]).await;
        let d = dir("yield");
        let dest = d.join("tutio-1.2.2026.pkg");
        let turns = watch::channel(Turn::Paced(1_000_000)).0;
        let pace = Pace::new(turns.subscribe());
        let (client, seen) = (client(), Mutex::new(0));
        let progress = |downloaded, _| *seen.lock().unwrap() = downloaded;
        let room = |_, _| true;
        let ((), got) = tokio::join!(
            async {
                tokio::time::sleep(Duration::from_millis(600)).await;
                turns.send_replace(Turn::Wait);
                tokio::time::sleep(Duration::from_millis(200)).await;
                let (sent, there) = (files.sent(), *seen.lock().unwrap());
                assert!(there > 0 && there < 400_000, "{there} bytes in");
                tokio::time::sleep(Duration::from_millis(700)).await;
                // Not one byte while the video needs the line, not even into a buffer.
                assert_eq!(files.sent(), sent);
                assert_eq!(*seen.lock().unwrap(), there);
                assert_eq!(files.asked(), [0]);
                turns.send_replace(Turn::Full);
            },
            fetch(&client, &files.url, &dest, "a", room, pace, progress),
        );
        assert_eq!(got.unwrap(), Fetched::Whole);
        assert_eq!(std::fs::read(&dest).unwrap(), *body);
        let asked = files.asked();
        assert_eq!(asked.len(), 2, "{asked:?}");
        assert!(asked[1] > 50_000, "{asked:?}");
        std::fs::remove_dir_all(d).ok();
    }

    /// Given up after the window closed (`tutio_shell` drops the download): the next run goes
    /// on from what had arrived.
    #[tokio::test]
    async fn a_download_dropped_halfway_goes_on_next_run() {
        let body = package(400_000);
        let files = serve(body.clone(), 200_000, vec![]).await;
        let d = dir("dropped");
        let dest = d.join("tutio-1.2.2026.pkg");
        let client = client();
        let cut_short = tokio::time::timeout(
            Duration::from_millis(700),
            fetch(
                &client,
                &files.url,
                &dest,
                "a",
                |_, _| true,
                full_speed(),
                |_, _| {},
            ),
        )
        .await;
        assert!(cut_short.is_err());
        // The last write ends on its own thread.
        tokio::time::sleep(Duration::from_millis(100)).await;
        let kept = std::fs::read(dest.with_extension("part")).unwrap();
        assert!(kept.len() > 50_000 && body.starts_with(&kept));
        let got = fetch(
            &client,
            &files.url,
            &dest,
            "a",
            |_, _| true,
            full_speed(),
            |_, _| {},
        );
        assert_eq!(got.await.unwrap(), Fetched::Resumed);
        assert_eq!(files.asked(), [0, kept.len()]);
        assert_eq!(std::fs::read(&dest).unwrap(), *body);
        std::fs::remove_dir_all(d).ok();
    }
}
