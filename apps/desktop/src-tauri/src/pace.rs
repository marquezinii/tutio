//! How fast the update may download. With nobody watching, as fast as the line goes. With a
//! video open the video comes first: the download goes slowly, and only while the player has
//! plenty ahead; the moment it doesn't, the download lets go of the line and takes up where it
//! stopped (`download.rs`) once the player is comfortable again. Looked at twice a second, so a
//! film that ends or a player that closes gives the line back at once.
//!
//! mpv's own buffer decides, whatever feeds it: a web link or a torrent (through the local
//! server) that can't keep up both show as seconds ahead running out. A live channel that never
//! has more than a few seconds ahead never shares its line; the download then runs when it
//! closes.

use std::convert::Infallible;
use std::time::Duration;

use tauri::{AppHandle, Manager};
use tokio::sync::watch;
use tokio::time::Instant;
use tutio_shell::state::AppState;

const MIB: u64 = 1024 * 1024;

/// Beside a video, or while Tutio is still opening (posters, the first catalogs): 8 Mbit/s.
pub const GENTLE: u64 = MIB;
/// Beside a video that needs nothing for a good while.
pub const BRISK: u64 = 4 * MIB;

/// Seconds of video ahead under which the download stops ...
const YIELD_BELOW: f64 = 10.0;
/// ... over which it starts again (further up, so it doesn't flicker: each start is a new
/// request) ...
const RESUME_FROM: f64 = 20.0;
/// ... and over which it may hurry.
const PLENTY: f64 = 60.0;

/// How often the player is asked.
const LOOK_EVERY: Duration = Duration::from_millis(500);

/// What the download may do now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Turn {
    Full,
    /// At most this many bytes per second.
    Paced(u64),
    /// Nothing at all: the connection is let go of.
    Wait,
}

/// What else wants the line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Scene {
    /// No video, no window even.
    Quiet,
    /// Tutio opened moments ago.
    Settling,
    /// A video is open, playing or paused.
    Video(Buffer),
}

/// How the player is doing for data.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Buffer {
    /// It stopped to wait for data.
    pub stalled: bool,
    /// Its cache holds all it may, or the whole rest of the film: it isn't reading.
    pub full: bool,
    /// Seconds it has ahead. `None`: it hasn't started, or can't say.
    pub ahead: Option<f64>,
}

/// The rule. `last` is the turn before this one.
pub fn turn(last: Turn, scene: Scene) -> Turn {
    let buffer = match scene {
        Scene::Quiet => return Turn::Full,
        Scene::Settling => return Turn::Paced(GENTLE),
        Scene::Video(buffer) => buffer,
    };
    let Some(ahead) = buffer.ahead.filter(|_| !buffer.stalled) else {
        return Turn::Wait;
    };
    let enough = if last == Turn::Wait {
        RESUME_FROM
    } else {
        YIELD_BELOW
    };
    if ahead >= PLENTY {
        Turn::Paced(BRISK)
    } else if buffer.full || ahead >= enough {
        Turn::Paced(GENTLE)
    } else {
        Turn::Wait
    }
}

/// The download's side of the turns: it asks before connecting and after every piece.
pub struct Pace {
    turns: watch::Receiver<Turn>,
    /// What came since `since`, at the pace of `of`.
    taken: u64,
    since: Instant,
    of: Turn,
}

impl Pace {
    pub fn new(turns: watch::Receiver<Turn>) -> Self {
        let of = *turns.borrow();
        Self {
            turns,
            taken: 0,
            since: Instant::now(),
            of,
        }
    }

    /// Returns once the download may connect (again).
    pub async fn may_start(&mut self) {
        // The other end is gone only when the download itself is being dropped.
        let _ = self.turns.wait_for(|turn| *turn != Turn::Wait).await;
        self.taken = 0;
        self.since = Instant::now();
    }

    /// Returns once the download has to let go of the line.
    pub async fn must_stop(&mut self) {
        if self
            .turns
            .wait_for(|turn| *turn == Turn::Wait)
            .await
            .is_err()
        {
            std::future::pending::<()>().await;
        }
    }

    /// After a piece of `bytes`: waits as long as the pace asks before the next one. Cut short
    /// when the turn changes.
    pub async fn took(&mut self, bytes: usize) {
        let now = *self.turns.borrow_and_update();
        if now != self.of {
            self.of = now;
            self.taken = 0;
            self.since = Instant::now();
        }
        let Turn::Paced(rate) = now else {
            return;
        };
        self.taken += bytes as u64;
        let due = self.since + Duration::from_secs_f64(self.taken as f64 / rate as f64);
        if due <= Instant::now() {
            // The line itself was slower: no catching up in a burst later.
            self.taken = 0;
            self.since = Instant::now();
            return;
        }
        tokio::select! {
            () = tokio::time::sleep_until(due) => {}
            _ = self.turns.changed() => {}
        }
    }
}

/// Keeps `turns` up to date for as long as it is polled.
pub async fn follow(app: &AppHandle, settled: Instant, turns: watch::Sender<Turn>) -> Infallible {
    loop {
        tokio::time::sleep(LOOK_EVERY).await;
        let scene = scene(app, settled).await;
        turns.send_if_modified(|now| {
            let next = turn(*now, scene);
            if next == *now {
                return false;
            }
            tracing::debug!(?next, ?scene, "the update's download changes pace");
            *now = next;
            true
        });
    }
}

/// What wants the line right now. `settled`: when Tutio counts as opened (a Tutio that couldn't
/// start has no home page to load).
pub async fn scene(app: &AppHandle, settled: Instant) -> Scene {
    if let Some(buffer) = video(app).await {
        return Scene::Video(buffer);
    }
    let opened = app.try_state::<AppState>().is_some() && !app.webview_windows().is_empty();
    if opened && Instant::now() < settled {
        return Scene::Settling;
    }
    Scene::Quiet
}

/// The open video, if there is one (or a torrent about to become one).
async fn video(app: &AppHandle) -> Option<Buffer> {
    let state = app.try_state::<AppState>()?;
    let torrent = state.active_torrent.lock().unwrap().is_some();
    let waiting = torrent.then(Buffer::default);
    let player = state.player.lock().unwrap().clone();
    let Some(player) = player else {
        return waiting;
    };
    // libmpv answers synchronously: on a blocking thread, so a busy player only delays this
    // look, never one of the runtime's workers.
    let asked = tokio::task::spawn_blocking(move || {
        let get = |name| {
            tauri::async_runtime::block_on(player.get(name))
                .ok()
                .flatten()
        };
        if get("idle-active").as_deref() != Some("no") {
            return None;
        }
        Some(Buffer {
            stalled: get("paused-for-cache").as_deref() == Some("yes"),
            full: get("demuxer-cache-idle").as_deref() == Some("yes"),
            ahead: get("demuxer-cache-duration").and_then(|s| s.parse().ok()),
        })
    });
    match tokio::time::timeout(Duration::from_secs(2), asked).await {
        Ok(Ok(Some(buffer))) => Some(buffer),
        Ok(_) => waiting,
        // A player too busy to answer is most likely opening or playing a stream.
        Err(_) => Some(Buffer::default()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn playing(ahead: f64) -> Scene {
        Scene::Video(Buffer {
            ahead: Some(ahead),
            ..Buffer::default()
        })
    }

    #[test]
    fn nobody_watching_means_full_speed() {
        for last in [Turn::Full, Turn::Paced(GENTLE), Turn::Wait] {
            assert_eq!(turn(last, Scene::Quiet), Turn::Full);
        }
        assert_eq!(turn(Turn::Full, Scene::Settling), Turn::Paced(GENTLE));
    }

    #[test]
    fn a_video_that_opens_or_stalls_has_the_line_to_itself() {
        // Opening: no picture yet, nothing ahead to judge by.
        let opening = Scene::Video(Buffer::default());
        assert_eq!(turn(Turn::Full, opening), Turn::Wait);
        // Waiting for data, whatever else the player says.
        let stalled = Scene::Video(Buffer {
            stalled: true,
            full: true,
            ahead: Some(120.0),
        });
        assert_eq!(turn(Turn::Paced(BRISK), stalled), Turn::Wait);
    }

    #[test]
    fn the_download_shares_only_what_the_video_can_spare() {
        assert_eq!(turn(Turn::Full, playing(9.9)), Turn::Wait);
        assert_eq!(turn(Turn::Full, playing(10.0)), Turn::Paced(GENTLE));
        assert_eq!(
            turn(Turn::Paced(GENTLE), playing(59.9)),
            Turn::Paced(GENTLE)
        );
        assert_eq!(turn(Turn::Paced(GENTLE), playing(60.0)), Turn::Paced(BRISK));
        // Stopped, it waits for more than what stopped it.
        assert_eq!(turn(Turn::Wait, playing(10.0)), Turn::Wait);
        assert_eq!(turn(Turn::Wait, playing(19.9)), Turn::Wait);
        assert_eq!(turn(Turn::Wait, playing(20.0)), Turn::Paced(GENTLE));
    }

    /// A 4K remux fills mpv's 150 MB with some 15 seconds: as much as it will ever have.
    #[test]
    fn a_full_cache_is_enough_however_short() {
        let full = Scene::Video(Buffer {
            full: true,
            ahead: Some(8.0),
            ..Buffer::default()
        });
        assert_eq!(turn(Turn::Wait, full), Turn::Paced(GENTLE));
        assert_eq!(turn(Turn::Paced(GENTLE), full), Turn::Paced(GENTLE));
    }

    #[tokio::test(start_paused = true)]
    async fn the_pace_is_kept_and_a_change_of_turn_cuts_the_wait() {
        let (turns, rx) = watch::channel(Turn::Paced(1000));
        let mut pace = Pace::new(rx);
        let start = Instant::now();
        for _ in 0..4 {
            pace.took(500).await;
        }
        assert_eq!(
            start.elapsed().as_millis(),
            2000,
            "2000 bytes at 1000 a second"
        );
        // Two seconds' worth at once; after one the film ends.
        let (took, ()) = tokio::join!(
            async {
                let start = Instant::now();
                pace.took(2000).await;
                start.elapsed()
            },
            async {
                tokio::time::sleep(Duration::from_secs(1)).await;
                turns.send_replace(Turn::Full);
            }
        );
        assert_eq!(took.as_millis(), 1000);
        let start = Instant::now();
        pace.took(1_000_000).await;
        assert_eq!(
            start.elapsed().as_millis(),
            0,
            "full speed waits for nothing"
        );
    }

    /// What was slow stays in the past: neither the same pace nor a new one makes up for it.
    #[tokio::test(start_paused = true)]
    async fn a_slow_stretch_is_not_made_up_for() {
        let (turns, rx) = watch::channel(Turn::Paced(1000));
        let mut pace = Pace::new(rx);
        pace.took(1000).await;
        tokio::time::sleep(Duration::from_secs(10)).await;
        pace.took(1).await;
        let start = Instant::now();
        pace.took(1000).await;
        assert_eq!(start.elapsed().as_millis(), 1000);
        tokio::time::sleep(Duration::from_secs(10)).await;
        turns.send_replace(Turn::Paced(2000));
        let start = Instant::now();
        pace.took(2000).await;
        assert_eq!(start.elapsed().as_millis(), 1000);
    }

    #[tokio::test(start_paused = true)]
    async fn waiting_holds_the_start_until_the_turn_comes_back() {
        let (turns, rx) = watch::channel(Turn::Wait);
        let mut pace = Pace::new(rx);
        pace.must_stop().await;
        let start = Instant::now();
        tokio::join!(pace.may_start(), async {
            tokio::time::sleep(Duration::from_secs(5)).await;
            turns.send_replace(Turn::Paced(GENTLE));
        });
        assert_eq!(start.elapsed().as_secs(), 5);
    }
}
