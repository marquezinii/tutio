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
use tutio_core::subtitle_files;
use tutio_core::subtitles::AddonSubtitle;
use tutio_core::types::Subtitle;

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

impl SubFile {
    /// `sub` as it goes on, downloaded with `headers`. The stream's own have no add-on to be named
    /// after: their language is what they are.
    pub(super) fn new(sub: AddonSubtitle, headers: Vec<(String, String)>) -> Self {
        let Subtitle { url, lang, .. } = sub.subtitle;
        Self {
            title: if sub.addon_name.is_empty() {
                lang.clone()
            } else {
                sub.addon_name
            },
            url,
            lang,
            select: sub.select,
            headers,
        }
    }
}

/// Downloads at once: up to 24 subtitles arrive together.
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

/// Downloads `subs`, a few at a time, and adds each once it and those before it are here (the
/// person's own language comes first, and never waits for the rest), until a newer title starts.
/// `prefix` keeps the file names of one title's batches apart. `picks` is `AppState::sub_picks` as
/// it was when they were asked for. Answers whether one of them was switched on.
pub(super) async fn put_on(
    state: &AppState,
    player: &SharedPlayer,
    generation: u64,
    dir: &Path,
    prefix: &str,
    subs: Vec<SubFile>,
    picks: u64,
) -> bool {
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
    let mut files = futures::stream::iter(downloads).buffered(PARALLEL);
    let mut one_is_on = false;
    for s in &subs {
        let file = files.next().await.flatten();
        let Some(path) = file.as_deref().and_then(Path::to_str) else {
            continue;
        };
        // Under the lock a new title takes to load, so these never land on the next title (Android
        // would show them there). Adding a local file is quick, so holding it costs nothing.
        let _turn = state.play_lock.lock().unwrap();
        if state.play_gen.load(Ordering::SeqCst) != generation {
            break;
        }
        // The first allowed to be on that the player takes is. Never over what the person picked
        // in the menu meanwhile (R-PLAY-10): then all are only listed.
        let select = s.select && !one_is_on && state.sub_picks.load(Ordering::SeqCst) == picks;
        let flag = if select { "select" } else { "auto" };
        match player.command(&["sub-add", path, flag, &s.title, &s.lang]) {
            Ok(()) => one_is_on |= select,
            Err(e) => tracing::warn!(error = %e, "could not add a subtitle"),
        }
    }
    one_is_on
}

/// The subtitle as a file in `stem`'s folder, named for its format (mpv and Media3 tell the
/// format by the extension). mpv works out the text's encoding by itself; Media3 takes all of it
/// for UTF-8. `None` when it couldn't
/// be downloaded (`tutio_core::subtitle_files::download`) or saved: the film plays on without it.
async fn download(client: &AddonClient, sub: &SubFile, stem: PathBuf) -> Option<PathBuf> {
    let body = subtitle_files::download(client, &sub.url, &sub.headers).await?;
    let format = subtitle_files::format_of(&sub.url, &body);
    let path = stem.with_extension(format);
    let body = if cfg!(target_os = "android") {
        subtitle_files::as_utf8(body, format)
    } else {
        body
    };
    if let Err(e) = tokio::fs::write(&path, &body).await {
        tracing::debug!(error = %e, "could not save a subtitle");
        return None;
    }
    Some(path)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::super::subtitles::remember_pick;
    use super::*;
    use crate::player::FakePlayer;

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
    fn a_subtitle_is_named_after_who_gave_it() {
        let from = |addon: &str| {
            let subtitle = Subtitle {
                id: None,
                url: "https://s.example/1.srt".into(),
                lang: "pob".into(),
            };
            let sub = AddonSubtitle {
                addon_name: addon.into(),
                subtitle,
                select: true,
            };
            SubFile::new(sub, Vec::new())
        };
        assert_eq!(from("OpenSubtitles").title, "OpenSubtitles");
        // The stream's own.
        assert_eq!(from("").title, "pob");
        assert!(from("").select);
    }

    /// Serves `/ok.srt`, refuses `/gone.srt` and never answers `/slow.srt`.
    fn subtitle_server() -> String {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            let mut unanswered = Vec::new();
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut request = [0; 4096];
                let n = stream.read(&mut request).unwrap_or(0);
                let request = String::from_utf8_lossy(&request[..n]);
                if request.starts_with("GET /slow.srt") {
                    unanswered.push(stream);
                    continue;
                }
                let (status, body) = if request.starts_with("GET /ok.srt") {
                    ("200 OK", "1\n00:00:01,000 --> 00:00:02,000\nhi\n")
                } else {
                    ("404 Not Found", "")
                };
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        base
    }

    /// Puts `subs` on (a page of [`subtitle_server`] and whether it may be switched on, each) and
    /// gives whether one went on, and how each reached the player: `select` or `auto`. `None` for
    /// the first when it was still downloading after a second.
    fn put(
        state: &AppState,
        player: &SharedPlayer,
        fake: &FakePlayer,
        subs: &[(&str, bool)],
        picks: u64,
    ) -> (Option<bool>, Vec<String>) {
        static RUN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let run = RUN.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("tutio-subs-{}-{run}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let base = subtitle_server();
        let subs = subs
            .iter()
            .map(|(page, select)| SubFile {
                url: format!("{base}/{page}.srt"),
                ..sub(*select)
            })
            .collect();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let on = runtime.block_on(async {
            let all = put_on(state, player, 0, &dir, "s", subs, picks);
            tokio::time::timeout(std::time::Duration::from_secs(1), all).await
        });
        let _ = std::fs::remove_dir_all(dir);
        let sent = std::mem::take(&mut *fake.0.lock().unwrap());
        (on.ok(), sent.into_iter().map(|c| c[2].clone()).collect())
    }

    fn fake() -> (AppState, Arc<FakePlayer>, SharedPlayer) {
        let fake = Arc::new(FakePlayer::default());
        let store = tutio_core::Store::open_in_memory().unwrap();
        (AppState::for_tests(store), fake.clone(), fake)
    }

    #[test]
    fn a_pick_made_while_subtitles_download_is_left_alone() {
        let (state, fake, player) = fake();
        let picks = state.sub_picks.load(Ordering::SeqCst);
        let added = || put(&state, &player, &fake, &[("ok", true)], picks);
        assert_eq!(added(), (Some(true), vec!["select".into()]));
        // "Off", picked in the menu while it was on its way.
        remember_pick(&state, None).unwrap();
        assert_eq!(added(), (Some(false), vec!["auto".into()]));
        // Another title meanwhile: nothing of this one goes on.
        state.play_gen.fetch_add(1, Ordering::SeqCst);
        assert_eq!(added(), (Some(false), vec![]));
    }

    #[test]
    fn the_first_subtitle_that_downloaded_is_switched_on() {
        let (state, fake, player) = fake();
        let sent = |subs: &[(&str, bool)]| put(&state, &player, &fake, subs, 0);
        assert_eq!(
            sent(&[("ok", false), ("ok", true), ("ok", true)]),
            (
                Some(true),
                vec!["auto".into(), "select".into(), "auto".into()]
            )
        );
        // The one meant to go on failed: the next of its kind does.
        assert_eq!(
            sent(&[("ok", false), ("gone", true), ("ok", true)]),
            (Some(true), vec!["auto".into(), "select".into()])
        );
        assert_eq!(
            sent(&[("ok", false), ("gone", true)]),
            (Some(false), vec!["auto".into()])
        );
    }

    /// The person's own language comes first: it is on screen while the others still download.
    #[test]
    fn a_slow_server_only_holds_its_own_subtitle() {
        let (state, fake, player) = fake();
        assert_eq!(
            put(
                &state,
                &player,
                &fake,
                &[("ok", true), ("ok", false), ("slow", false)],
                0
            ),
            (None, vec!["select".into(), "auto".into()])
        );
    }

    /// Refuses the first subtitle it gets, as mpv does a file that is no subtitle.
    struct Picky(Arc<FakePlayer>);

    impl crate::player::Player for Picky {
        fn set_property(&self, _: &str, _: &str) -> anyhow::Result<()> {
            Ok(())
        }
        fn command(&self, args: &[&str]) -> anyhow::Result<()> {
            self.0.command(args)?;
            let first = self.0.0.lock().unwrap().len() == 1;
            anyhow::ensure!(!first, "no subtitle in it");
            Ok(())
        }
        fn load(&self, _: &str, _: Option<f64>) -> anyhow::Result<()> {
            Ok(())
        }
        fn get<'a>(
            &'a self,
            _: &'a str,
        ) -> crate::player::BoxFuture<'a, anyhow::Result<Option<String>>> {
            Box::pin(async { Ok(None) })
        }
    }

    #[test]
    fn a_file_the_player_refuses_leaves_the_turn_to_the_next() {
        let (state, fake, _) = fake();
        let player: SharedPlayer = Arc::new(Picky(fake.clone()));
        assert_eq!(
            put(&state, &player, &fake, &[("ok", true), ("ok", true)], 0),
            (Some(true), vec!["select".into(), "select".into()])
        );
        assert_eq!(
            put(&state, &player, &fake, &[("ok", true)], 0),
            (Some(false), vec!["select".into()])
        );
    }
}
