//! Self-updates without a store: a small JSON feed next to each GitHub release says which
//! APK is newest and its SHA-256. Tutio downloads it, checks the hash, and hands it to the
//! system installer (Kotlin `UpdatePlugin`), which also checks it is signed like the
//! installed app. Plain Rust, tested on any machine.

use std::path::{Path, PathBuf};

use anyhow::{Context, bail};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;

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

/// The feed, or `None` when there is none yet (404) or it can't be read: a broken feed must
/// never stop the app, only skip this check. Network errors are errors (shown on demand).
pub async fn fetch(client: &reqwest::Client, url: &str) -> anyhow::Result<Option<Feed>> {
    let resp = client.get(url).send().await?;
    if resp.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    let body = resp.error_for_status()?.bytes().await?;
    match serde_json::from_slice::<Feed>(&body) {
        Ok(feed) => Ok(Some(feed)),
        Err(e) => {
            tracing::warn!(error = %e, "update feed unreadable");
            Ok(None)
        }
    }
}

/// Downloads `url` to `dest`, reporting `(downloaded, total)`, and checks its SHA-256.
/// Errors carry stable codes the page translates: `update_download` when the connection
/// fails or drops, `update_corrupt` when the file doesn't match (it is deleted).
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
    let result = fetch_to(client, url, dest, &mut progress).await;
    let digest = match result {
        Ok(digest) => digest,
        Err(e) => {
            tracing::warn!(error = %format!("{e:#}"), "update download failed");
            tokio::fs::remove_file(dest).await.ok();
            bail!("update_download");
        }
    };
    if !digest.eq_ignore_ascii_case(sha256.trim()) {
        tokio::fs::remove_file(dest).await.ok();
        tracing::warn!(expected = sha256, got = digest, "update hash mismatch");
        bail!("update_corrupt");
    }
    Ok(dest.to_path_buf())
}

/// Streams the body to `dest` and returns its SHA-256 in hex.
async fn fetch_to(
    client: &reqwest::Client,
    url: &str,
    dest: &Path,
    progress: &mut impl FnMut(u64, Option<u64>),
) -> anyhow::Result<String> {
    let mut resp = client.get(url).send().await?.error_for_status()?;
    let total = resp.content_length();
    let mut file = tokio::fs::File::create(dest)
        .await
        .context("creating update file")?;
    let mut hasher = Sha256::new();
    let mut downloaded = 0u64;
    while let Some(chunk) = resp.chunk().await? {
        hasher.update(&chunk);
        file.write_all(&chunk).await?;
        downloaded += chunk.len() as u64;
        progress(downloaded, total);
    }
    file.flush().await?;
    Ok(hex(&hasher.finalize()))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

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
        .unwrap()
        .unwrap();
        assert_eq!(got.version_code, 1_016_000);
        assert_eq!(got.notes.as_deref(), Some("n"));
    }

    #[tokio::test]
    async fn malformed_feed_is_none() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(200).set_body_string("<html>not json</html>"))
            .mount(&server)
            .await;
        let got = fetch(&reqwest::Client::new(), &server.uri()).await.unwrap();
        assert_eq!(got, None);
    }

    #[tokio::test]
    async fn feed_404_is_none() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(404))
            .mount(&server)
            .await;
        let got = fetch(&reqwest::Client::new(), &server.uri()).await.unwrap();
        assert_eq!(got, None);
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
        assert!(!dest.exists());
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
        assert!(!dest.exists());
        std::fs::remove_dir_all(dir).ok();
    }
}
