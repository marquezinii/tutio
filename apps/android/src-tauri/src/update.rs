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

/// Published by the release workflow (`scripts/android-feed.mjs`) next to each GitHub release,
/// and relayed by tutio.online, which counts how many installs ask each day, by platform only.
/// Both are asked and the newest feed wins ([`fetch_newest`]): an outage of the site never
/// stops an update, and an old feed from it never holds one back. GitHub comes first, so it
/// also wins a tie: a site feed with the same version but another file can't take its place.
pub const FEED_URLS: [&str; 2] = [
    "https://github.com/marquezinii/tutio/releases/latest/download/latest-android.json",
    "https://tutio.online/latest-android.json",
];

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

/// Where release APKs live. A feed relayed by tutio.online can only point here.
const RELEASE_FILES: &str = "/marquezinii/tutio/releases/download/";

/// Whether a release build may download `url`: one of this project's GitHub release files,
/// over https, checked once the path is resolved (`..` can't climb to another repository).
/// Android would refuse an APK signed by anyone else anyway; this keeps a mirror from even
/// pointing elsewhere. Debug builds may use a local test server.
fn apk_url_ok(url: &str, debug: bool) -> bool {
    if debug {
        return true;
    }
    reqwest::Url::parse(url).is_ok_and(|u| {
        u.scheme() == "https"
            && u.host_str() == Some("github.com")
            && u.path().starts_with(RELEASE_FILES)
    })
}

/// A feed that contradicts itself is a broken release, not an update: its versionCode must be
/// its version's build, its hash a SHA-256, and its APK one of this project's release files
/// ([`apk_url_ok`]).
fn validate(feed: &Feed) -> anyhow::Result<()> {
    if version_code(&feed.version) != Some(feed.version_code) {
        bail!(
            "version {} is not build {}",
            feed.version,
            feed.version_code
        );
    }
    let sha = feed.sha256.trim();
    if sha.len() != 64 || !sha.bytes().all(|b| b.is_ascii_hexdigit()) {
        bail!("not a SHA-256: {sha}");
    }
    if !apk_url_ok(&feed.url, cfg!(debug_assertions)) {
        bail!("not one of this project's release files: {}", feed.url);
    }
    Ok(())
}

/// Room the download and the install need beyond the APK itself: Android copies it into an
/// install session, and the phone must not be left without a byte to spare.
pub const SPACE_MARGIN: u64 = 32 * 1024 * 1024;

/// Whether `free` bytes leave room for the `rest` still to download of an APK of `total`
/// bytes, its copy in the install session, and a margin.
pub fn room_for(free: u64, rest: u64, total: u64) -> bool {
    free >= rest.saturating_add(total).saturating_add(SPACE_MARGIN)
}

/// The phone has no room for the update (see [`room_for`]), or filled up while it downloaded.
#[derive(Debug)]
pub struct NoSpace;

impl std::fmt::Display for NoSpace {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("not enough space for the update")
    }
}

impl std::error::Error for NoSpace {}

/// How many downloads in a row of the APK with this SHA-256 failed their check, read from the
/// `<sha256> <failures>` record the updater keeps; a record for another APK counts as none.
pub fn corrupt_failures(record: &str, sha256: &str) -> u32 {
    match record.split_once(' ') {
        Some((sha, count)) if sha.eq_ignore_ascii_case(sha256.trim()) => {
            count.trim().parse().unwrap_or(0)
        }
        _ => 0,
    }
}

/// The record of `failures` downloads in a row of this APK that failed their check.
pub fn corrupt_record(sha256: &str, failures: u32) -> String {
    format!("{} {failures}", sha256.trim())
}

/// The record of the APK Kotlin last refused, and why (`rejection`'s code).
pub fn rejected_record(sha256: &str, why: &str) -> String {
    format!("{} {why}", sha256.trim())
}

/// Why Kotlin refused this APK, when the record names it. Records from before the reason was
/// kept (the hash alone) read as a mismatch.
pub fn rejected_for(record: &str, sha256: &str) -> Option<&'static str> {
    let mut words = record.split_whitespace();
    if !words.next()?.eq_ignore_ascii_case(sha256.trim()) {
        return None;
    }
    Some(
        words
            .next()
            .and_then(rejection)
            .unwrap_or("update_mismatch"),
    )
}

/// Kotlin's reason for refusing an APK, found in its error, as the page shows it. Anything else
/// (a timeout, the plugin missing) is not a verdict on the file.
pub fn rejection(error: &str) -> Option<&'static str> {
    ["update_signature", "update_mismatch", "update_device"]
        .into_iter()
        .find(|code| error.contains(code))
}

/// This app's versionCode: Android's answer (`installedCode` in Kotlin's state), else the
/// build number of the version name, else 0.
pub fn installed_code(state: Option<&serde_json::Value>, version: &str) -> u64 {
    state
        .and_then(|s| s.get("installedCode"))
        .and_then(serde_json::Value::as_u64)
        .or_else(|| version_code(version))
        .unwrap_or(0)
}

/// What "Install now" does, from Kotlin's `state` (None: Kotlin didn't answer).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Plan {
    /// Say why instead (a stable code the page translates).
    Refuse(&'static str),
    /// Open Android's "install unknown apps" switch.
    OpenPermission,
    /// Install; `wind_down`: stop playback and the torrent engine first.
    Install { wind_down: bool },
}

/// Winding down (the video stops, the torrent engine and its cache go) only pays when Android
/// is certain to replace the app with no step the person can cancel: a silent session, which
/// Kotlin reports as `silent: true`. Otherwise (Android 7-11, phones that refuse silent
/// sessions, a tap asked for lately, a Kotlin that didn't answer) the system's dialog may come
/// up and be dismissed; nothing is stopped for it. If the install does go in, Android ends the
/// process as it does for a quiet install: the next start clears the torrent cache
/// (`clear_stale_cache`), and where the person stopped watching was saved on this phone by the
/// player page (as it plays and when it is left; "Install now" is outside it), so only its
/// upload waits for the next sync.
pub fn apply_plan(state: Option<&serde_json::Value>) -> Plan {
    // Nothing staged any more (installed meanwhile, or cleared): don't wind the app down for
    // nothing. If Kotlin can't say, go ahead: the install itself will tell.
    if state.is_some_and(|s| s.get("ready").and_then(serde_json::Value::as_str).is_none()) {
        return Plan::Refuse("no_pending_update");
    }
    match state
        .and_then(|s| s.get("blocked"))
        .and_then(serde_json::Value::as_str)
    {
        Some("permission" | "autoblocker") => Plan::OpenPermission,
        // No tap will help: installing would only fail again.
        Some("incompatible") => Plan::Refuse("update_signature"),
        Some("device") => Plan::Refuse("update_device"),
        Some("restricted") => Plan::Refuse("update_restricted"),
        _ => Plan::Install {
            wind_down: state
                .and_then(|s| s.get("silent"))
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
        },
    }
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

/// Deletes the half downloads of builds other than `build`: a release that came out before
/// the last one finished downloading would otherwise leave its part behind for good.
pub async fn remove_other_parts(dir: &Path, build: u64) {
    let Ok(mut entries) = tokio::fs::read_dir(dir).await else {
        return;
    };
    while let Ok(Some(entry)) = entries.next_entry().await {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.contains(".part") && build_of(&name) != Some(build) {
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
    // A few hundred bytes; whatever answers with more is not the feed.
    const MAX: usize = 64 * 1024;
    let mut resp = client.get(url).send().await?.error_for_status()?;
    let mut body = Vec::new();
    while let Some(chunk) = resp.chunk().await? {
        body.extend_from_slice(&chunk);
        if body.len() > MAX {
            bail!("update feed too large");
        }
    }
    let feed = serde_json::from_slice::<Feed>(&body).context("update feed unreadable")?;
    validate(&feed).context("update feed invalid")?;
    Ok(feed)
}

/// The newest good feed among `urls`; on a tie, the one asked first. All are asked, so a
/// mirror answering with an old feed
/// (a stale cache, a bug, someone else in control of it) can't hold an update back; each must
/// pass [`fetch`]'s checks. The error, when none does, names every address and why it failed.
pub async fn fetch_newest(client: &reqwest::Client, urls: &[String]) -> anyhow::Result<Feed> {
    let mut newest: Option<Feed> = None;
    let mut failures = Vec::new();
    for url in urls {
        match fetch(client, url).await {
            Ok(feed)
                if newest
                    .as_ref()
                    .is_none_or(|n| feed.version_code > n.version_code) =>
            {
                newest = Some(feed)
            }
            Ok(_) => {}
            Err(e) => failures.push(format!("{url}: {e:#}")),
        }
    }
    newest.ok_or_else(|| anyhow::anyhow!("no update feed answered ({})", failures.join("; ")))
}

/// Downloads `url` to `dest`, reporting `(downloaded, total)`, and checks its SHA-256.
/// Errors carry stable codes the page translates: `update_download` when the connection
/// fails or drops, `update_corrupt` when the file doesn't match (it is deleted),
/// `update_space` when the phone has no room for it (`free` bytes, when known; what was
/// downloaded is deleted, the phone needs the space more).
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
    free: Option<u64>,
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
    let digest = match fetch_to(client, url, &part, sha256, free, &mut progress).await {
        Ok(digest) => digest,
        Err(e) if is_no_space(&e) => {
            tokio::fs::remove_file(&part).await.ok();
            tokio::fs::remove_file(&tag).await.ok();
            tracing::warn!(error = %format!("{e:#}"), "no room for the update");
            bail!("update_space");
        }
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

fn is_no_space(e: &anyhow::Error) -> bool {
    e.is::<NoSpace>()
        || e.chain().any(|cause| {
            cause
                .downcast_ref::<std::io::Error>()
                .is_some_and(|io| io.kind() == std::io::ErrorKind::StorageFull)
        })
}

/// Streams the body to `dest`, after what is already there when the server sends just the
/// rest, and returns the SHA-256 of the whole file in hex.
async fn fetch_to(
    client: &reqwest::Client,
    url: &str,
    dest: &Path,
    sha256: &str,
    free: Option<u64>,
    progress: &mut impl FnMut(u64, Option<u64>),
) -> anyhow::Result<String> {
    let mut have = tokio::fs::metadata(dest)
        .await
        .map(|m| m.len())
        .unwrap_or(0);
    let mut resp = request(client, url, have).await?;
    if have > 0 && resp.status() == StatusCode::RANGE_NOT_SATISFIABLE {
        // Nothing after what is there: it may be the whole file already (the app stopped
        // between the last byte and the rename). Otherwise it doesn't fit: start over.
        let mut hasher = Sha256::new();
        hash_into(dest, &mut hasher).await?;
        let digest = hex(&hasher.finalize());
        if digest.eq_ignore_ascii_case(sha256.trim()) {
            progress(have, Some(have));
            return Ok(digest);
        }
        have = 0;
        resp = request(client, url, 0).await?;
    }
    let mut resp = resp.error_for_status()?;
    let mut hasher = Sha256::new();
    let resumed = have > 0 && resp.status() == StatusCode::PARTIAL_CONTENT;
    let (mut file, total) = if resumed {
        let Some((start, total)) = content_range(&resp) else {
            tokio::fs::remove_file(dest).await.ok();
            bail!("partial answer without a range");
        };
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
    if let (Some(free), Some(total)) = (free, total)
        && !room_for(free, total.saturating_sub(have), total)
    {
        return Err(NoSpace.into());
    }
    let mut downloaded = have;
    progress(downloaded, total);
    while let Some(chunk) = resp.chunk().await? {
        hasher.update(&chunk);
        file.write_all(&chunk).await?;
        downloaded += chunk.len() as u64;
        progress(downloaded, total);
    }
    file.flush().await?;
    // A connection that ends early isn't a corrupt file: keep it, the next look continues.
    if let Some(total) = total
        && downloaded < total
    {
        bail!("ended at {downloaded} of {total} bytes");
    }
    // On disk before it is renamed and staged: a power cut must not leave a short APK that
    // passes for the verified one.
    file.sync_all().await?;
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
                format!(
                    r#"{{"version":"1.1016000.2026","versionCode":1016000,"url":"https://e.invalid/t.apk","sha256":"{}","notes":"n"}}"#,
                    "ab".repeat(32)
                ),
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

    fn feed_body(code: u64) -> String {
        format!(
            r#"{{"version":"1.{code}.2026","versionCode":{code},"url":"https://e.invalid/t.apk","sha256":"{}"}}"#,
            "ab".repeat(32)
        )
    }

    async fn serving(status: u16, body: &str) -> MockServer {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(status).set_body_string(body))
            .mount(&server)
            .await;
        server
    }

    #[tokio::test]
    async fn the_newest_feed_wins() {
        let first = serving(200, &feed_body(1_016_002)).await;
        let second = serving(200, &feed_body(1_016_001)).await;
        let got = fetch_newest(&reqwest::Client::new(), &[first.uri(), second.uri()])
            .await
            .unwrap();
        assert_eq!(got.version_code, 1_016_002);
    }

    // tutio.online answering with an old feed (a stale cache, a bug, someone else in control
    // of the site) must not hold phones back from the release GitHub announces.
    #[tokio::test]
    async fn a_stale_mirror_cannot_hold_back_an_update() {
        let site = serving(200, &feed_body(1_016_001)).await;
        let github = serving(200, &feed_body(1_016_002)).await;
        let got = fetch_newest(&reqwest::Client::new(), &[site.uri(), github.uri()])
            .await
            .unwrap();
        assert_eq!(got.version_code, 1_016_002);
    }

    #[test]
    fn release_apks_come_only_from_this_projects_releases() {
        let ours = "https://github.com/marquezinii/tutio/releases/download/v1.2.2026/Tutio_1.2.2026_arm64.apk";
        assert!(apk_url_ok(ours, false));
        for bad in [
            "https://evil.example/Tutio.apk",
            "https://github.com/someone/tutio/releases/download/v1/Tutio.apk",
            "https://github.com/marquezinii/tutio/releases/download/../../../x/y/Tutio.apk",
            "http://github.com/marquezinii/tutio/releases/download/v1/Tutio.apk",
        ] {
            assert!(!apk_url_ok(bad, false), "{bad}");
        }
        // Debug builds may use a local test server.
        assert!(apk_url_ok("http://10.0.2.2:8080/t.apk", true));
    }

    #[tokio::test]
    async fn falls_back_to_github_when_first_feed_fails() {
        let github = serving(200, &feed_body(1_016_002)).await;
        for (status, body) in [
            (502, "Feed unavailable"),
            (200, "<html>wifi login</html>"),
            (200, "{\"version\":"),
        ] {
            let site = serving(status, body).await;
            let got = fetch_newest(&reqwest::Client::new(), &[site.uri(), github.uri()])
                .await
                .unwrap();
            assert_eq!(got.version_code, 1_016_002, "after {status} {body}");
        }
    }

    #[tokio::test]
    async fn all_feeds_failing_is_an_error() {
        let a = serving(404, "").await;
        let b = serving(404, "").await;
        let err = fetch_newest(&reqwest::Client::new(), &[a.uri(), b.uri()])
            .await
            .unwrap_err()
            .to_string();
        assert!(err.contains(&a.uri()) && err.contains(&b.uri()), "{err}");
    }

    // Same versionCode, different file: a mirror's feed must not win a tie over GitHub's, or a
    // wrong hash there would fail every check while the real update waits.
    #[tokio::test]
    async fn on_a_tie_the_first_feed_wins() {
        let github = serving(200, &feed_body(1_016_002)).await;
        let other = format!(
            r#"{{"version":"1.1016002.2026","versionCode":1016002,"url":"https://e.invalid/t.apk","sha256":"{}"}}"#,
            "cd".repeat(32)
        );
        let site = serving(200, &other).await;
        let got = fetch_newest(&reqwest::Client::new(), &[github.uri(), site.uri()])
            .await
            .unwrap();
        assert_eq!(got.sha256, "ab".repeat(32));
    }

    #[test]
    fn feed_urls_are_ours() {
        // GitHub first: it is the source of truth and wins ties (see above).
        assert!(FEED_URLS[0].starts_with("https://github.com/marquezinii/tutio/"));
        assert!(FEED_URLS[1].starts_with("https://tutio.online/"));
        assert!(
            FEED_URLS
                .iter()
                .all(|u| u.ends_with("/latest-android.json"))
        );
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
            None,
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
            None,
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
            None,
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
            None,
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
            None,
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
            None,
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
            None,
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
            None,
            |_, _| {},
        )
        .await
        .unwrap_err();
        assert_eq!(err.to_string(), "update_corrupt");
        assert!(!dest.exists() && !dest.with_extension("part").exists());
        std::fs::remove_dir_all(dir).ok();
    }

    #[tokio::test]
    async fn a_feed_that_contradicts_itself_is_refused() {
        let sha = "ab".repeat(32);
        for body in [
            // versionCode isn't the version's build
            format!(
                r#"{{"version":"1.5.2026","versionCode":6,"url":"https://e/t.apk","sha256":"{sha}"}}"#
            ),
            // not a SHA-256
            r#"{"version":"1.5.2026","versionCode":5,"url":"https://e/t.apk","sha256":"ab"}"#
                .into(),
            // far more than a feed
            format!(
                r#"{{"version":"1.5.2026","versionCode":5,"url":"https://e/t.apk","sha256":"{sha}","notes":"{}"}}"#,
                "x".repeat(70_000)
            ),
        ] {
            let server = MockServer::start().await;
            Mock::given(method("GET"))
                .respond_with(ResponseTemplate::new(200).set_body_string(body.clone()))
                .mount(&server)
                .await;
            assert!(
                fetch(&reqwest::Client::new(), &server.uri()).await.is_err(),
                "accepted {}",
                &body[..body.len().min(80)]
            );
        }
    }

    #[tokio::test]
    async fn a_part_that_is_already_whole_is_not_downloaded_again() {
        // The app stopped between the last byte and the rename: the server has nothing after
        // it (416), and the part is the file.
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(header("range", "bytes=9-"))
            .respond_with(ResponseTemplate::new(416))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(500))
            .mount(&server)
            .await;
        let dir = temp("whole");
        let dest = dir.join("t.apk");
        let good = hex(&Sha256::digest(b"apk bytes"));
        std::fs::write(dest.with_extension("part"), b"apk bytes").unwrap();
        std::fs::write(dest.with_extension("part.sha256"), &good).unwrap();
        let got = download_verified(
            &reqwest::Client::new(),
            &server.uri(),
            &good,
            &dest,
            None,
            |_, _| {},
        )
        .await
        .unwrap();
        assert_eq!(std::fs::read(&got).unwrap(), b"apk bytes");
        std::fs::remove_dir_all(dir).ok();
    }

    #[tokio::test]
    async fn an_answer_that_ends_early_keeps_the_part() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(header("range", "bytes=4-"))
            .respond_with(
                ResponseTemplate::new(206)
                    .insert_header("content-range", "bytes 4-99/100")
                    .set_body_bytes(b"bytes".to_vec()),
            )
            .mount(&server)
            .await;
        let dir = temp("short");
        let dest = dir.join("t.apk");
        let good = "ab".repeat(32);
        std::fs::write(dest.with_extension("part"), b"apk ").unwrap();
        std::fs::write(dest.with_extension("part.sha256"), &good).unwrap();
        let err = download_verified(
            &reqwest::Client::new(),
            &server.uri(),
            &good,
            &dest,
            None,
            |_, _| {},
        )
        .await
        .unwrap_err();
        assert_eq!(err.to_string(), "update_download");
        assert_eq!(
            std::fs::read(dest.with_extension("part")).unwrap(),
            b"apk bytes"
        );
        std::fs::remove_dir_all(dir).ok();
    }

    #[tokio::test]
    async fn a_partial_answer_without_a_range_starts_over() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(206).set_body_bytes(b"bytes".to_vec()))
            .mount(&server)
            .await;
        let dir = temp("range-missing");
        let dest = dir.join("t.apk");
        let good = hex(&Sha256::digest(b"apk bytes"));
        std::fs::write(dest.with_extension("part"), b"apk ").unwrap();
        std::fs::write(dest.with_extension("part.sha256"), &good).unwrap();
        let err = download_verified(
            &reqwest::Client::new(),
            &server.uri(),
            &good,
            &dest,
            None,
            |_, _| {},
        )
        .await
        .unwrap_err();
        assert_eq!(err.to_string(), "update_download");
        assert!(!dest.with_extension("part").exists());
        std::fs::remove_dir_all(dir).ok();
    }

    #[tokio::test]
    async fn no_room_is_update_space_and_frees_what_was_there() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(b"apk bytes".to_vec()))
            .mount(&server)
            .await;
        let dir = temp("space");
        let dest = dir.join("t.apk");
        let good = hex(&Sha256::digest(b"apk bytes"));
        let err = download_verified(
            &reqwest::Client::new(),
            &server.uri(),
            &good,
            &dest,
            Some(1024),
            |_, _| {},
        )
        .await
        .unwrap_err();
        assert_eq!(err.to_string(), "update_space");
        assert!(
            !dest.with_extension("part").exists() && !dest.with_extension("part.sha256").exists()
        );
        // With room it goes through.
        let got = download_verified(
            &reqwest::Client::new(),
            &server.uri(),
            &good,
            &dest,
            Some(SPACE_MARGIN + 18),
            |_, _| {},
        )
        .await
        .unwrap();
        assert_eq!(std::fs::read(&got).unwrap(), b"apk bytes");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn room_counts_the_rest_the_session_copy_and_a_margin() {
        assert!(room_for(SPACE_MARGIN + 30, 10, 20));
        assert!(!room_for(SPACE_MARGIN + 29, 10, 20));
        assert!(!room_for(0, 0, u64::MAX));
    }

    #[tokio::test]
    async fn parts_of_other_builds_are_removed() {
        let dir = temp("parts");
        for name in [
            "tutio-10.apk",
            "tutio-11.part",
            "tutio-11.part.sha256",
            "tutio-12.part",
            "tutio-12.part.sha256",
        ] {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        remove_other_parts(&dir, 12).await;
        let mut left: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(
            left,
            vec!["tutio-10.apk", "tutio-12.part", "tutio-12.part.sha256"]
        );
        std::fs::remove_dir_all(dir).ok();
    }

    const SHA: &str = "ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12";

    #[test]
    fn failed_downloads_are_counted_per_apk() {
        assert_eq!(corrupt_failures("", SHA), 0);
        let one = corrupt_record(&format!(" {SHA}\n"), 1);
        assert_eq!(one, format!("{SHA} 1"));
        assert_eq!(corrupt_failures(&one, SHA), 1);
        // The hash is compared without case or surrounding spaces; the count tolerates a newline.
        assert_eq!(
            corrupt_failures(&format!("{} 2\n", SHA.to_uppercase()), &format!(" {SHA} ")),
            2
        );
        // Another APK's failures, or an unreadable count, are none for this one.
        assert_eq!(corrupt_failures(&format!("{} 5", "cd".repeat(32)), SHA), 0);
        assert_eq!(corrupt_failures(&format!("{SHA} two"), SHA), 0);
        assert_eq!(corrupt_failures(SHA, SHA), 0);
    }

    /// A refusal is remembered with its reason: the next check says why again (a phone too old,
    /// another key), not "not the announced version" for all of them. Records from before the
    /// reason was kept read as a mismatch.
    #[test]
    fn a_refused_apk_keeps_its_reason() {
        for why in ["update_signature", "update_mismatch", "update_device"] {
            let record = rejected_record(SHA, why);
            assert_eq!(rejected_for(&record, &SHA.to_uppercase()), Some(why));
            assert_eq!(rejected_for(&record, &"cd".repeat(32)), None);
        }
        assert_eq!(
            rejected_for(&format!("{SHA}\n"), SHA),
            Some("update_mismatch")
        );
        assert_eq!(
            rejected_for(&format!("{SHA} junk"), SHA),
            Some("update_mismatch")
        );
        assert_eq!(rejected_for("", SHA), None);
    }

    #[test]
    fn only_kotlins_verdicts_on_the_file_are_refusals() {
        for code in ["update_signature", "update_mismatch", "update_device"] {
            assert_eq!(rejection(&format!("stage: {code}: details")), Some(code));
        }
        assert_eq!(rejection("timed out after 60s"), None);
        assert_eq!(rejection("plugin not found"), None);
        assert_eq!(rejection("update_corrupt"), None);
    }

    /// "Install now" stops the video and the torrent engine only when Android will replace the
    /// app without a step the person can cancel (a silent session). A confirmation the person
    /// may dismiss, or a Kotlin that didn't say, leaves the app as it is: if the install goes
    /// in, Android ends the process anyway and the next start clears the torrent cache.
    #[test]
    fn install_now_winds_down_only_before_a_silent_install() {
        use serde_json::json;
        let silent = json!({ "ready": "1.5.2026", "silent": true });
        assert_eq!(apply_plan(Some(&silent)), Plan::Install { wind_down: true });
        for state in [
            // Android 7-11, Xiaomi, or a tap asked for lately: the system's dialog comes up.
            json!({ "ready": "1.5.2026", "blocked": "confirm", "silent": false }),
            json!({ "ready": "1.5.2026", "silent": false }),
            // Kotlin of another shape: not a promise of silence.
            json!({ "ready": "1.5.2026" }),
            json!({ "ready": "1.5.2026", "silent": "true" }),
            // Quiet tries kept failing, or the phone is full: the install may well fail again.
            json!({ "ready": "1.5.2026", "blocked": "retry", "silent": false }),
        ] {
            assert_eq!(
                apply_plan(Some(&state)),
                Plan::Install { wind_down: false },
                "{state}"
            );
        }
        // Kotlin didn't answer: installNow still tries, but nothing is stopped blindly.
        assert_eq!(apply_plan(None), Plan::Install { wind_down: false });
    }

    #[test]
    fn install_now_refuses_or_opens_the_switch_as_before() {
        use serde_json::json;
        let with =
            |blocked: &str| json!({ "ready": "1.5.2026", "blocked": blocked, "silent": true });
        assert_eq!(
            apply_plan(Some(&json!({ "silent": true }))),
            Plan::Refuse("no_pending_update")
        );
        for b in ["permission", "autoblocker"] {
            assert_eq!(apply_plan(Some(&with(b))), Plan::OpenPermission);
        }
        assert_eq!(
            apply_plan(Some(&with("incompatible"))),
            Plan::Refuse("update_signature")
        );
        assert_eq!(
            apply_plan(Some(&with("device"))),
            Plan::Refuse("update_device")
        );
        assert_eq!(
            apply_plan(Some(&with("restricted"))),
            Plan::Refuse("update_restricted")
        );
    }

    #[test]
    fn the_installed_build_comes_from_android_then_the_version_name() {
        let state = serde_json::json!({ "installedCode": 41 });
        assert_eq!(installed_code(Some(&state), "1.40.2026"), 41);
        assert_eq!(installed_code(None, "1.40.2026"), 40);
        assert_eq!(
            installed_code(Some(&serde_json::json!({})), "1.40.2026"),
            40
        );
        assert_eq!(
            installed_code(
                Some(&serde_json::json!({ "installedCode": "41" })),
                "1.40.2026"
            ),
            40
        );
        assert_eq!(installed_code(None, "dev"), 0);
    }
}
