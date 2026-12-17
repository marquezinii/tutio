//! Subtitles are downloaded here and handed to the player as local files. Neither player
//! fetches them itself:
//! - mpv and Media3 send the video add-on's request headers (often a debrid key) with every
//!   request, so a subtitle server would receive them;
//! - on Android a subtitle that fails to download is a fatal player error, which stops a film
//!   that plays fine;
//! - mpv's `sub-add` of an address blocks the calling thread for the whole download.

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use futures::StreamExt;
use tauri::{AppHandle, Manager};
use tutio_core::AddonClient;

use crate::player::SharedPlayer;
use crate::state::AppState;

/// One subtitle to put on.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct SubFile {
    pub url: String,
    /// Name in the player's menu (the add-on it came from).
    pub title: String,
    pub lang: String,
    /// May be switched on: the first of these that downloads is.
    pub select: bool,
    /// Headers for this download. Only the stream's own subtitles on the video's own server
    /// get the video's; everything else is fetched with none.
    pub headers: Vec<(String, String)>,
}

/// Subtitles are small; ASS files with styling stay well under this.
const MAX_SUBTITLE: usize = 8 * 1024 * 1024;
/// Downloads at once: up to 24 subtitles arrive together, and a slow server only holds its own.
const PARALLEL: usize = 4;

/// The video's headers for one of the stream's own subtitles: only when it is on the video's
/// server (same scheme, host and port). Another host never sees them.
pub(super) fn headers_for_sub(
    video_url: &str,
    sub_url: &str,
    headers: &[(String, String)],
) -> Vec<(String, String)> {
    let origin = |u: &str| {
        let u = url::Url::parse(u).ok()?;
        Some((
            u.scheme().to_owned(),
            u.host_str()?.to_ascii_lowercase(),
            u.port_or_known_default(),
        ))
    };
    match (origin(video_url), origin(sub_url)) {
        (Some(a), Some(b)) if a == b => headers.to_vec(),
        _ => Vec::new(),
    }
}

/// This title's folder for subtitle files, after removing older titles' ones: mpv has read
/// those already, and Media3 only reads the files of the title it plays. Best effort: Windows
/// keeps a file that is still open. Not under the torrent cache, which is wiped on its own.
pub(super) fn fresh_dir(app: &AppHandle, generation: u64) -> Option<PathBuf> {
    let root = app.path().app_cache_dir().ok()?.join("subtitles");
    let name = generation.to_string();
    if let Ok(entries) = std::fs::read_dir(&root) {
        for entry in entries.flatten() {
            if entry.file_name().to_str() != Some(name.as_str()) {
                let _ = std::fs::remove_dir_all(entry.path());
            }
        }
    }
    let dir = root.join(name);
    // Numbers start again with each run: a folder of this number is from an earlier one.
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

/// Downloads `subs`, a few at a time, then adds the ones that arrived, in order, unless a newer
/// title started meanwhile. `prefix` keeps the file names of one title's batches apart.
pub(super) async fn put_on(
    state: &AppState,
    player: &SharedPlayer,
    generation: u64,
    dir: &Path,
    prefix: &str,
    subs: Vec<SubFile>,
) {
    if subs.is_empty() {
        return;
    }
    // Owned futures: the task that runs them must be `Send` for any lifetime.
    let downloads: Vec<_> = subs
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let client = state.client.clone();
            let sub = s.clone();
            let stem = dir.join(format!("{prefix}{i}"));
            async move { download(&client, &sub, stem).await }
        })
        .collect();
    let files: Vec<Option<PathBuf>> = futures::stream::iter(downloads)
        .buffered(PARALLEL)
        .collect()
        .await;
    let chosen = first_selectable(&subs, &files);
    // Under the lock a new title takes to load, so these never land on the next title (Android
    // would show them there). Adding a local file is quick, so holding it costs nothing.
    let _turn = state.play_lock.lock().unwrap();
    if state.play_gen.load(Ordering::SeqCst) != generation {
        return;
    }
    for (i, (s, file)) in subs.iter().zip(&files).enumerate() {
        let Some(path) = file.as_deref().and_then(Path::to_str) else {
            continue;
        };
        let flag = if chosen == Some(i) { "select" } else { "auto" };
        if let Err(e) = player.command(&["sub-add", path, flag, &s.title, &s.lang]) {
            tracing::warn!(error = %e, "could not add a subtitle");
        }
    }
}

/// The subtitle to switch on: the first one allowed to be that actually downloaded.
fn first_selectable(subs: &[SubFile], files: &[Option<PathBuf>]) -> Option<usize> {
    subs.iter()
        .zip(files)
        .position(|(s, f)| s.select && f.is_some())
}

/// `None` when the server fails, answers with an error, or sends too much: the subtitle is
/// left out and the film plays on. The address is not logged (some carry an add-on's key).
async fn download(client: &AddonClient, sub: &SubFile, stem: PathBuf) -> Option<PathBuf> {
    let mut request = client.http().get(&sub.url);
    for (k, v) in &sub.headers {
        request = request.header(k.as_str(), v.as_str());
    }
    let mut res = match request.send().await {
        Ok(res) => res,
        Err(e) => {
            tracing::debug!(error = %e.without_url(), "subtitle download failed");
            return None;
        }
    };
    if !res.status().is_success() {
        tracing::debug!(status = res.status().as_u16(), "subtitle download refused");
        return None;
    }
    if res
        .content_length()
        .is_some_and(|n| n > MAX_SUBTITLE as u64)
    {
        return None;
    }
    let mut body = Vec::new();
    while let Some(chunk) = res.chunk().await.ok()? {
        if body.len() + chunk.len() > MAX_SUBTITLE {
            return None;
        }
        body.extend_from_slice(&chunk);
    }
    if body.is_empty() {
        return None;
    }
    // The bytes go to disk as they came: mpv works out the text encoding itself.
    let path = stem.with_extension(subtitle_ext(&sub.url, &body));
    if let Err(e) = std::fs::write(&path, &body) {
        tracing::debug!(error = %e, "could not save a subtitle");
        return None;
    }
    Some(path)
}

/// File extension the players recognise the format by: from the text itself when it says
/// (add-ons often serve WebVTT or ASS from addresses with no extension), else the address's.
fn subtitle_ext(url: &str, body: &[u8]) -> &'static str {
    let head = String::from_utf8_lossy(&body[..body.len().min(2048)]);
    let head = head.trim_start_matches('\u{feff}').trim_start();
    if head.starts_with("WEBVTT") {
        return "vtt";
    }
    if head.starts_with("[Script Info]") || head.contains("[V4+ Styles]") {
        return "ass";
    }
    let path = url::Url::parse(url)
        .map(|u| u.path().to_ascii_lowercase())
        .unwrap_or_default();
    match path.rsplit_once('.').map(|(_, ext)| ext) {
        Some("vtt") => "vtt",
        Some("ass") => "ass",
        Some("ssa") => "ssa",
        Some("ttml") => "ttml",
        Some("sub") => "sub",
        _ => "srt",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sub(select: bool) -> SubFile {
        SubFile {
            url: "https://subs.example/1.srt".into(),
            title: "Subs".into(),
            lang: "pob".into(),
            select,
            headers: Vec::new(),
        }
    }

    #[test]
    fn video_headers_only_reach_the_videos_own_server() {
        let h = vec![("Authorization".to_owned(), "Bearer key".to_owned())];
        let video = "https://debrid.example/dl/file.mkv";
        assert_eq!(
            headers_for_sub(video, "https://debrid.example/subs/1.srt", &h),
            h
        );
        assert_eq!(
            headers_for_sub(video, "https://DEBRID.example:443/s.vtt", &h),
            h
        );
        assert!(headers_for_sub(video, "https://opensubtitles.example/1.srt", &h).is_empty());
        assert!(headers_for_sub(video, "http://debrid.example/1.srt", &h).is_empty());
        assert!(headers_for_sub(video, "https://debrid.example:8443/1.srt", &h).is_empty());
        // A torrent plays from the local server: the add-on's subtitles are elsewhere.
        assert!(
            headers_for_sub("http://127.0.0.1:1234/x", "https://s.example/1.srt", &h).is_empty()
        );
    }

    #[test]
    fn the_first_subtitle_that_downloaded_is_switched_on() {
        let subs = vec![sub(false), sub(true), sub(true)];
        let got = |a: bool, b: bool, c: bool| {
            [a, b, c]
                .map(|ok| ok.then(|| PathBuf::from("x.srt")))
                .to_vec()
        };
        assert_eq!(first_selectable(&subs, &got(true, true, true)), Some(1));
        // The one meant to go on failed: the next of its kind does.
        assert_eq!(first_selectable(&subs, &got(true, false, true)), Some(2));
        assert_eq!(first_selectable(&subs, &got(true, false, false)), None);
    }

    #[test]
    fn subtitle_format_from_the_text_then_the_address() {
        assert_eq!(
            subtitle_ext("https://a/x", b"WEBVTT\n\n00:01.000 --> 00:02.000\nHi"),
            "vtt"
        );
        assert_eq!(
            subtitle_ext("https://a/x.srt", "\u{feff}WEBVTT\n".as_bytes()),
            "vtt"
        );
        assert_eq!(
            subtitle_ext("https://a/x", b"[Script Info]\nTitle: x"),
            "ass"
        );
        assert_eq!(
            subtitle_ext("https://a/sub.VTT?k=1", b"1\n00:00:01,000 --> 00:00:02,000"),
            "vtt"
        );
        assert_eq!(
            subtitle_ext(
                "https://a/download/123",
                b"1\n00:00:01,000 --> 00:00:02,000"
            ),
            "srt"
        );
        // Latin-1 text (common in Portuguese SRTs) is not mistaken for anything else.
        assert_eq!(
            subtitle_ext("https://a/f.srt", b"1\n00:00:01,000 --> x\nCora\xe7\xe3o"),
            "srt"
        );
    }
}
