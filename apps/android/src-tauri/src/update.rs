//! Self-updates without a store: a small JSON feed next to each GitHub release says which
//! APK is newest and its SHA-256. Tutio downloads it in the background, checks the hash, and
//! hands it to the system installer (Kotlin `UpdatePlugin`), which also checks it is signed
//! like the installed app. Plain Rust, tested on any machine.

use std::path::{Path, PathBuf};

use anyhow::{Context, bail};
use reqwest::StatusCode;
use reqwest::header::{CONTENT_RANGE, RANGE};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// Published by the release workflow (`scripts/android-feed.mjs`).
pub const FEED_URL: &str =
    "https://github.com/marquezinii/tutio/releases/latest/download/latest-android.json";

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Feed {
    pub version: String,
    pub version_code: u64,
    pub url: String,
    pub sha256: String,
    #[serde(default)]
    pub notes: Option<String>,
}

/// The Android versionCode of a Tutio version `1.<build>.<year>`: the build number.
pub fn version_code(version: &str) -> Option<u64> {
    version.split('.').nth(1)?.parse().ok()
}

pub fn newer(feed: &Feed, current_code: u64) -> bool {
    feed.version_code > current_code
}

/// One file per build, so an APK never passes for another release's.
pub fn apk_name(version_code: u64) -> String {
    format!("tutio-{version_code}.apk")
}

/// Whether `path` already holds the APK with this SHA-256 (an earlier run downloaded it and
/// it hasn't installed yet): then there is nothing to download again.
pub async fn already_downloaded(path: &Path, sha256: &str) -> bool {
    let Ok(mut file) = tokio::fs::File::open(path).await else {
        return false;
    };
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        match file.read(&mut buf).await {
            Ok(0) => break,
            Ok(n) => hasher.update(&buf[..n]),
            Err(_) => return false,
        }
    }
    hex(&hasher.finalize()).eq_ignore_ascii_case(sha256.trim())
}

/// The build an APK (or its half download) in the updates folder is for.
fn build_of(name: &str) -> Option<u64> {
    name.strip_prefix("tutio-")?.split('.').next()?.parse().ok()
}

/// Deletes the APKs, and half downloads, of builds already installed: an update went in since.
pub async fn remove_installed(dir: &Path, installed: u64) {
    let Ok(mut entries) = tokio::fs::read_dir(dir).await else {
        return;
    };
    while let Ok(Some(entry)) = entries.next_entry().await {
        let name = entry.file_name();
        if build_of(&name.to_string_lossy()).is_some_and(|build| build <= installed) {
            tokio::fs::remove_file(entry.path()).await.ok();
        }
    }
}

/// Deletes everything in `dir` but `keep` (older APKs, half downloads).
pub async fn remove_others(dir: &Path, keep: Option<&Path>) {
    let Ok(mut entries) = tokio::fs::read_dir(dir).await else {
        return;
    };
    while let Ok(Some(entry)) = entries.next_entry().await {
        let path = entry.path();
        if Some(path.as_path()) != keep {
            tokio::fs::remove_file(path).await.ok();
        }
    }
}

/// The feed. A missing (404) or unreadable one is an error, not "up to date": a Wi-Fi login
/// page answering with HTML, or a release missing its feed, must not throw away an APK
/// already downloaded, and the check retries sooner. A broken feed never stops the app.
pub async fn fetch(client: &reqwest::Client, url: &str) -> anyhow::Result<Feed> {
    let body = client
        .get(url)
        .send()
        .await?
        .error_for_status()?
        .bytes()
        .await?;
    serde_json::from_slice::<Feed>(&body).context("update feed unreadable")
}

/// Downloads `url` to `dest`, reporting `(downloaded, total)`, and checks its SHA-256.
/// Errors carry stable codes the page translates: `update_download` when the connection
/// fails or drops, `update_corrupt` when the file doesn't match (it is deleted).
///
/// A download cut short (the app frozen in the background, Wi-Fi gone) is kept and the next
/// look asks only for the rest (HTTP Range); the hash at the end covers the whole file either
/// way. The half download remembers which file it is (`.part.sha256`), so a rebuilt release
/// starts over.
pub async fn download_verified(
    client: &reqwest::Client,
    url: &str,
    sha256: &str,
    dest: &Path,
    mut progress: impl FnMut(u64, Option<u64>),
) -> anyhow::Result<PathBuf> {
    if let Some(dir) = dest.parent() {
        tokio::fs::create_dir_all(dir).await?;
    }
    // Downloaded beside the real name and renamed once checked: `dest` is either a whole,
    // verified APK or absent, never a half one an install could pick up.
    let part = dest.with_extension("part");
    let tag = dest.with_extension("part.sha256");
    let same_file = tokio::fs::read_to_string(&tag)
        .await
        .is_ok_and(|s| s.trim().eq_ignore_ascii_case(sha256.trim()));
    if !same_file {
        tokio::fs::remove_file(&part).await.ok();
        tokio::fs::write(&tag, sha256.trim()).await?;
    }
    let digest = match fetch_to(client, url, &part, &mut progress).await {
        Ok(digest) => digest,
        // The part stays: the next look continues it.
        Err(e) => {
            tracing::warn!(error = %format!("{e:#}"), "update download failed");
            bail!("update_download");
        }
    };
    if !digest.eq_ignore_ascii_case(sha256.trim()) {
        tokio::fs::remove_file(&part).await.ok();
        tokio::fs::remove_file(&tag).await.ok();
        tracing::warn!(expected = sha256, got = digest, "update hash mismatch");
        bail!("update_corrupt");
    }
    tokio::fs::rename(&part, dest).await?;
    tokio::fs::remove_file(&tag).await.ok();
    Ok(dest.to_path_buf())
}

/// Streams the body to `dest`, after what is already there when the server sends just the
/// rest, and returns the SHA-256 of the whole file in hex.
async fn fetch_to(
    client: &reqwest::Client,
    url: &str,
    dest: &Path,
    progress: &mut impl FnMut(u64, Option<u64>),
) -> anyhow::Result<String> {
    let mut have = tokio::fs::metadata(dest)
        .await
        .map(|m| m.len())
        .unwrap_or(0);
    let mut resp = request(client, url, have).await?;
    if have > 0 && resp.status() == StatusCode::RANGE_NOT_SATISFIABLE {
        // What is there doesn't fit this file: start over.
        have = 0;
        resp = request(client, url, 0).await?;
    }
    let mut resp = resp.error_for_status()?;
    let mut hasher = Sha256::new();
    let resumed = have > 0 && resp.status() == StatusCode::PARTIAL_CONTENT;
    let (mut file, total) = if resumed {
        let (start, total) = content_range(&resp).context("partial answer without a range")?;
        if start != have {
            tokio::fs::remove_file(dest).await.ok();
            bail!("server resumed at {start}, not {have}");
        }
        hash_into(dest, &mut hasher).await?;
        let file = tokio::fs::OpenOptions::new()
            .append(true)
            .open(dest)
            .await
            .context("opening update file")?;
        (file, total)
    } else {
        // The whole file (nothing kept, or the server ignored the range).
        have = 0;
        let file = tokio::fs::File::create(dest)
            .await
            .context("creating update file")?;
        (file, resp.content_length())
    };
    let mut downloaded = have;
    progress(downloaded, total);
    while let Some(chunk) = resp.chunk().await? {
        hasher.update(&chunk);
        file.write_all(&chunk).await?;
        downloaded += chunk.len() as u64;
        progress(downloaded, total);
    }
    file.flush().await?;
    Ok(hex(&hasher.finalize()))
}

async fn request(
    client: &reqwest::Client,
    url: &str,
    from: u64,
) -> reqwest::Result<reqwest::Response> {
    let mut req = client.get(url);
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

async fn hash_into(path: &Path, hasher: &mut Sha256) -> anyhow::Result<()> {
    let mut file = tokio::fs::File::open(path).await?;
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = file.read(&mut buf).await?;
        if n == 0 {
            return Ok(());
        }
        hasher.update(&buf[..n]);
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::{header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tutio-upd-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn feed(code: u64) -> Feed {
        Feed {
            version: format!("1.{code}.2026"),
            version_code: code,
            url: "https://example.invalid/t.apk".into(),
            sha256: "00".into(),
            notes: None,
        }
    }

    #[test]
    fn newer_only_when_code_greater() {
        assert!(newer(&feed(1_016_000), 1_015_050));
        assert!(!newer(&feed(1_015_050), 1_015_050));
        assert!(!newer(&feed(1_000_000), 1_015_050));
    }

    #[test]
    fn version_code_is_the_build() {
        assert_eq!(version_code("1.1015050.2026"), Some(1_015_050));
        assert_eq!(version_code("garbage"), None);
    }

    #[test]
    fn apk_names_are_per_build() {
        assert_eq!(apk_name(1_026_892), "tutio-1026892.apk");
    }

    #[tokio::test]
    async fn a_finished_download_is_recognised_and_others_removed() {
        let dir = std::env::temp_dir().join(format!("tutio-upd-keep-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let keep = dir.join(apk_name(2));
        std::fs::write(&keep, b"apk bytes").unwrap();
        std::fs::write(dir.join(apk_name(1)), b"old").unwrap();
        std::fs::write(dir.join("tutio-3.part"), b"half").unwrap();
        let good = hex(&Sha256::digest(b"apk bytes"));
        assert!(already_downloaded(&keep, &good).await);
        assert!(already_downloaded(&keep, &good.to_uppercase()).await);
        assert!(!already_downloaded(&keep, &"ab".repeat(32)).await);
        assert!(!already_downloaded(&dir.join("missing.apk"), &good).await);
        remove_others(&dir, Some(&keep)).await;
        let left: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        assert_eq!(left, vec![keep]);
        remove_others(&dir, None).await;
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        std::fs::remove_dir_all(dir).ok();
    }

    #[tokio::test]
    async fn feed_is_read() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/latest-android.json"))
            .respond_with(ResponseTemplate::new(200).set_body_string(
                r#"{"version":"1.1016000.2026","versionCode":1016000,"url":"u","sha256":"ab","notes":"n"}"#,
            ))
            .mount(&server)
            .await;
        let got = fetch(
            &reqwest::Client::new(),
            &format!("{}/latest-android.json", server.uri()),
        )
        .await
        .unwrap();
        assert_eq!(got.version_code, 1_016_000);
        assert_eq!(got.notes.as_deref(), Some("n"));
    }

    #[tokio::test]
    async fn malformed_feed_is_an_error() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(200).set_body_string("<html>not json</html>"))
            .mount(&server)
            .await;
        assert!(fetch(&reqwest::Client::new(), &server.uri()).await.is_err());
    }

    #[tokio::test]
    async fn feed_404_is_an_error() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(404))
            .mount(&server)
            .await;
        assert!(fetch(&reqwest::Client::new(), &server.uri()).await.is_err());
    }

    #[tokio::test]
    async fn download_checks_the_hash() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(b"apk bytes".to_vec()))
            .mount(&server)
            .await;
        let dir = std::env::temp_dir().join(format!("tutio-upd-{}", std::process::id()));
        let dest = dir.join("ok.apk");
        let good = hex(&Sha256::digest(b"apk bytes"));
        let mut last = 0;
        let got = download_verified(
            &reqwest::Client::new(),
            &server.uri(),
            &good,
            &dest,
            |d, _| last = d,
        )
        .await
        .unwrap();
        assert_eq!(std::fs::read(&got).unwrap(), b"apk bytes");
        assert_eq!(last, 9);
        assert!(!dest.with_extension("part").exists());
        std::fs::remove_dir_all(dir).ok();
    }

    #[tokio::test]
    async fn a_cut_download_continues_where_it_stopped() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(header("range", "bytes=4-"))
            .respond_with(
                ResponseTemplate::new(206)
                    .insert_header("content-range", "bytes 4-8/9")
                    .set_body_bytes(b"bytes".to_vec()),
            )
            .expect(1)
            .mount(&server)
            .await;
        let dir = temp("resume");
        let dest = dir.join("t.apk");
        let good = hex(&Sha256::digest(b"apk bytes"));
        std::fs::write(dest.with_extension("part"), b"apk ").unwrap();
        std::fs::write(dest.with_extension("part.sha256"), &good).unwrap();
        let mut seen = Vec::new();
        let got = download_verified(
            &reqwest::Client::new(),
            &server.uri(),
            &good,
            &dest,
            |d, t| seen.push((d, t)),
        )
        .await
        .unwrap();
        assert_eq!(std::fs::read(&got).unwrap(), b"apk bytes");
        assert_eq!(seen.first(), Some(&(4, Some(9))));
        assert_eq!(seen.last(), Some(&(9, Some(9))));
        assert!(!dest.with_extension("part").exists());
        assert!(!dest.with_extension("part.sha256").exists());
        std::fs::remove_dir_all(dir).ok();
    }

    #[tokio::test]
    async fn a_server_ignoring_the_range_sends_it_all_again() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(b"apk bytes".to_vec()))
            .mount(&server)
            .await;
        let dir = temp("norange");
        let dest = dir.join("t.apk");
        let good = hex(&Sha256::digest(b"apk bytes"));
        std::fs::write(dest.with_extension("part"), b"apk ").unwrap();
        std::fs::write(dest.with_extension("part.sha256"), &good).unwrap();
        let got = download_verified(
            &reqwest::Client::new(),
            &server.uri(),
            &good,
            &dest,
            |_, _| {},
        )
        .await
        .unwrap();
        assert_eq!(std::fs::read(&got).unwrap(), b"apk bytes");
        std::fs::remove_dir_all(dir).ok();
    }

    #[tokio::test]
    async fn a_half_download_of_another_file_starts_over() {
        let server = MockServer::start().await;
        // Asking for a range would get the wrong bytes: only a whole request is answered.
        Mock::given(method("GET"))
            .and(header("range", "bytes=4-"))
            .respond_with(ResponseTemplate::new(206).insert_header("content-range", "bytes 4-8/9"))
            .expect(0)
            .with_priority(1)
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(b"apk bytes".to_vec()))
            .mount(&server)
            .await;
        let dir = temp("other");
        let dest = dir.join("t.apk");
        let good = hex(&Sha256::digest(b"apk bytes"));
        std::fs::write(dest.with_extension("part"), b"old!").unwrap();
        std::fs::write(dest.with_extension("part.sha256"), "ab".repeat(32)).unwrap();
        let got = download_verified(
            &reqwest::Client::new(),
            &server.uri(),
            &good,
            &dest,
            |_, _| {},
        )
        .await
        .unwrap();
        assert_eq!(std::fs::read(&got).unwrap(), b"apk bytes");
        std::fs::remove_dir_all(dir).ok();
    }

    #[tokio::test]
    async fn a_range_the_server_refuses_restarts_the_download() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(header("range", "bytes=20-"))
            .respond_with(ResponseTemplate::new(416))
            .with_priority(1)
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(b"apk bytes".to_vec()))
            .mount(&server)
            .await;
        let dir = temp("416");
        let dest = dir.join("t.apk");
        let good = hex(&Sha256::digest(b"apk bytes"));
        std::fs::write(dest.with_extension("part"), [0u8; 20]).unwrap();
        std::fs::write(dest.with_extension("part.sha256"), &good).unwrap();
        let got = download_verified(
            &reqwest::Client::new(),
            &server.uri(),
            &good,
            &dest,
            |_, _| {},
        )
        .await
        .unwrap();
        assert_eq!(std::fs::read(&got).unwrap(), b"apk bytes");
        std::fs::remove_dir_all(dir).ok();
    }

    #[tokio::test]
    async fn a_failed_download_keeps_what_arrived() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(header("range", "bytes=4-"))
            .respond_with(ResponseTemplate::new(503))
            .mount(&server)
            .await;
        let dir = temp("dropped");
        let dest = dir.join("t.apk");
        let good = hex(&Sha256::digest(b"apk bytes"));
        std::fs::write(dest.with_extension("part"), b"apk ").unwrap();
        std::fs::write(dest.with_extension("part.sha256"), &good).unwrap();
        let err = download_verified(
            &reqwest::Client::new(),
            &server.uri(),
            &good,
            &dest,
            |_, _| {},
        )
        .await
        .unwrap_err();
        assert_eq!(err.to_string(), "update_download");
        assert_eq!(std::fs::read(dest.with_extension("part")).unwrap(), b"apk ");
        std::fs::remove_dir_all(dir).ok();
    }

    #[tokio::test]
    async fn apks_of_installed_builds_are_removed() {
        let dir = temp("installed");
        for name in [
            "tutio-10.apk",
            "tutio-11.part",
            "tutio-11.part.sha256",
            "tutio-12.apk",
            "notes.txt",
        ] {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        remove_installed(&dir, 11).await;
        let mut left: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(left, vec!["notes.txt", "tutio-12.apk"]);
        std::fs::remove_dir_all(dir).ok();
    }

    #[tokio::test]
    async fn failed_download_is_update_download() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(500))
            .mount(&server)
            .await;
        let dest = std::env::temp_dir().join(format!("tutio-upd-500-{}.apk", std::process::id()));
        let err = download_verified(
            &reqwest::Client::new(),
            &server.uri(),
            "ab",
            &dest,
            |_, _| {},
        )
        .await
        .unwrap_err();
        assert_eq!(err.to_string(), "update_download");
        assert!(!dest.exists() && !dest.with_extension("part").exists());
    }

    #[tokio::test]
    async fn hash_mismatch_deletes_file_and_errors() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(b"tampered".to_vec()))
            .mount(&server)
            .await;
        let dir = std::env::temp_dir().join(format!("tutio-upd-bad-{}", std::process::id()));
        let dest = dir.join("bad.apk");
        let err = download_verified(
            &reqwest::Client::new(),
            &server.uri(),
            &"ab".repeat(32),
            &dest,
            |_, _| {},
        )
        .await
        .unwrap_err();
        assert_eq!(err.to_string(), "update_corrupt");
        assert!(!dest.exists() && !dest.with_extension("part").exists());
        std::fs::remove_dir_all(dir).ok();
    }
}
