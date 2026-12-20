//! The update package's download, resumable: a download cut short (Wi-Fi gone, Tutio closed,
//! the laptop asleep) is kept beside the package and the next look asks only for the rest
//! (HTTP Range). The half file remembers which release it belongs to (its signature, in
//! `.part.sig`), so a rebuilt release starts over. What arrives is not trusted here: the caller
//! checks the whole file against the release's minisign signature before using it.

use std::path::Path;

use anyhow::{Context, bail};
use reqwest::StatusCode;
use reqwest::header::{ACCEPT, CONTENT_RANGE, RANGE};
use tokio::io::AsyncWriteExt;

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

/// Downloads `url` to `dest` (written as `<dest>.part`, renamed once whole), continuing a
/// part left for the same `tag`. `room(total, still_to_come)` says whether the disk can take
/// it; `progress` gets `(downloaded, total)`.
pub async fn fetch(
    client: &reqwest::Client,
    url: &str,
    dest: &Path,
    tag: &str,
    room: impl Fn(u64, u64) -> bool,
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
    let fetched = match fetch_part(client, url, &part, &room, &mut progress).await {
        Ok(fetched) => fetched,
        Err(e) => {
            // A full disk needs the space more than the half download; anything else keeps
            // it for the next look.
            if is_no_space(&e) {
                tokio::fs::remove_file(&part).await.ok();
                tokio::fs::remove_file(&tag_file).await.ok();
            }
            return Err(e);
        }
    };
    tokio::fs::rename(&part, dest).await?;
    tokio::fs::remove_file(&tag_file).await.ok();
    Ok(fetched)
}

async fn fetch_part(
    client: &reqwest::Client,
    url: &str,
    part: &Path,
    room: &impl Fn(u64, u64) -> bool,
    progress: &mut impl FnMut(u64, Option<u64>),
) -> anyhow::Result<Fetched> {
    let mut have = tokio::fs::metadata(part)
        .await
        .map(|m| m.len())
        .unwrap_or(0);
    let mut resp = request(client, url, have).await?;
    if have > 0 && resp.status() == StatusCode::RANGE_NOT_SATISFIABLE {
        // Nothing after what is there: Tutio stopped between the last byte and the rename.
        // The signature check then says whether it is whole. Of another size than the file
        // (`bytes */<size>`), it can't be: start over.
        if unsatisfied_size(&resp) == Some(have) {
            progress(have, Some(have));
            return Ok(Fetched::Resumed);
        }
        have = 0;
        resp = request(client, url, 0).await?;
    }
    let resp = resp.error_for_status()?;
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
        (file, 0, resp.content_length())
    };
    if let Some(total) = total
        && !room(total, total.saturating_sub(downloaded))
    {
        drop(file);
        return Err(NoSpace.into());
    }
    progress(downloaded, total);
    let mut resp = resp;
    while let Some(chunk) = resp.chunk().await? {
        file.write_all(&chunk).await?;
        downloaded += chunk.len() as u64;
        progress(downloaded, total);
    }
    file.flush().await?;
    // A connection that ends early isn't a broken file: it stays, the next look continues.
    if let Some(total) = total
        && downloaded < total
    {
        bail!("ended at {downloaded} of {total} bytes");
    }
    // On disk before it is renamed and staged: a power cut must not leave a short package
    // where a whole one is expected.
    file.sync_all().await?;
    Ok(if resumed {
        Fetched::Resumed
    } else {
        Fetched::Whole
    })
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
    use std::path::PathBuf;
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
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(dest.with_extension("part"), b"0123").unwrap();
        std::fs::write(dest.with_extension("part.sig"), "sig-a").unwrap();
        let mut first = None;
        fetch(
            &client(),
            &server.uri(),
            &dest,
            "sig-a",
            |_, _| true,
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
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(dest.with_extension("part"), b"old bytes").unwrap();
        std::fs::write(dest.with_extension("part.sig"), "sig-old").unwrap();
        fetch(
            &client(),
            &server.uri(),
            &dest,
            "sig-new",
            |_, _| true,
            |_, _| {},
        )
        .await
        .unwrap();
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
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(dest.with_extension("part"), b"0123").unwrap();
        std::fs::write(dest.with_extension("part.sig"), "sig-a").unwrap();
        fetch(
            &client(),
            &server.uri(),
            &dest,
            "sig-a",
            |_, _| true,
            |_, _| {},
        )
        .await
        .unwrap();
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
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(dest.with_extension("part"), b"0123").unwrap();
        std::fs::write(dest.with_extension("part.sig"), "sig-a").unwrap();
        let got = fetch(
            &client(),
            &server.uri(),
            &dest,
            "sig-a",
            |_, _| true,
            |_, _| {},
        )
        .await;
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
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(dest.with_extension("part"), b"0123").unwrap();
        std::fs::write(dest.with_extension("part.sig"), "sig-a").unwrap();
        fetch(
            &client(),
            &server.uri(),
            &dest,
            "sig-a",
            |_, _| true,
            |_, _| {},
        )
        .await
        .unwrap();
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
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(dest.with_extension("part"), b"0123456").unwrap();
        std::fs::write(dest.with_extension("part.sig"), "sig-a").unwrap();
        let got = fetch(
            &client(),
            &server.uri(),
            &dest,
            "sig-a",
            |_, _| true,
            |_, _| {},
        )
        .await
        .unwrap();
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
        let whole = fetch(
            &client(),
            &server.uri(),
            &dest,
            "sig-a",
            |_, _| true,
            |_, _| {},
        )
        .await
        .unwrap();
        assert_eq!(whole, Fetched::Whole);
        std::fs::remove_file(&dest).unwrap();
        std::fs::write(dest.with_extension("part"), b"01").unwrap();
        std::fs::write(dest.with_extension("part.sig"), "sig-a").unwrap();
        let resumed = fetch(
            &client(),
            &server.uri(),
            &dest,
            "sig-a",
            |_, _| true,
            |_, _| {},
        )
        .await
        .unwrap();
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
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(dest.with_extension("part"), b"0123").unwrap();
        std::fs::write(dest.with_extension("part.sig"), "sig-a").unwrap();
        let got = fetch(
            &client(),
            &server.uri(),
            &dest,
            "sig-a",
            |_, _| true,
            |_, _| {},
        )
        .await;
        assert!(got.is_err() && !is_no_space(&got.unwrap_err()));
        assert_eq!(std::fs::read(dest.with_extension("part")).unwrap(), b"0123");
        std::fs::remove_dir_all(d).ok();
    }
}
