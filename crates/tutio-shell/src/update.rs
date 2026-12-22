//! Silent self-updates, the part every app shares: when to look, what to tell Settings, and
//! when a ready update may install. A newer build is found, downloaded and checked in the
//! background, and installs at a moment nobody is using Tutio (on the desktop when it closes,
//! finishing the download out of sight if it has to; on Android when it goes to the
//! background). Only when Android won't let it install without the person (older Android, the
//! install switch off) does Tutio say so: a notification when the app is left, and after a few
//! days a small notice on the home page.
//!
//! Each app brings the platform half as an [`Updater`]: where the feed is, how a package is
//! verified and kept, and how it gets installed.

use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

use serde::{Deserialize, Serialize};
use tauri::AppHandle;

use crate::player::BoxFuture;

/// The first look waits for the app to settle (start time, home page, first sync).
pub const FIRST_CHECK: Duration = Duration::from_secs(45);
/// How often a running app looks again: a media center can stay open for days.
pub const RECHECK: Duration = Duration::from_secs(6 * 3600);
/// After a failure (offline, feed down) the next try comes sooner, doubling up to `RECHECK`.
pub const RETRY: Duration = Duration::from_secs(15 * 60);

/// How long "Install now" waits for a look that is running.
const APPLY_WAIT: Duration = Duration::from_secs(15);

/// When an app looks for updates by itself; each platform chooses ([`Updater::schedule`]). The
/// default is Android's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Schedule {
    /// From launch to the first look.
    pub first: Duration,
    /// After a failed look, doubling up to [`RECHECK`].
    pub retry: Duration,
    /// After a look that has to wait for something else to change (a metered connection, no
    /// connection at all, a video on Android): nothing failed.
    pub held: Duration,
}

impl Default for Schedule {
    fn default() -> Self {
        Self {
            first: FIRST_CHECK,
            retry: RETRY,
            held: RETRY,
        }
    }
}

/// How long an app whose last window closed may go on, out of sight, to finish an update.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AfterClose {
    /// In all.
    pub limit: Duration,
    /// Without a single byte arriving.
    pub stall: Duration,
}

/// How long the download is watched after the close before its speed says whether the rest
/// fits in [`AfterClose::limit`].
const JUDGE_AFTER: Duration = Duration::from_secs(10);
/// How often a closed app looks at how its download is doing.
const WATCH_EVERY: Duration = Duration::from_millis(250);
/// Between two tries of a closed app whose connection was cut.
const TRY_AGAIN: Duration = Duration::from_secs(2);

/// Reports `(downloaded, total)` bytes while a package downloads.
pub type Progress<'a> = &'a (dyn Fn(u64, Option<u64>) + Send + Sync);

/// The platform half of the updater.
pub trait Updater: Send + Sync + 'static {
    /// At launch, before the first look: pick up what an earlier run left (a package ready to
    /// install). Returns a problem to show (an install that didn't go through), if any.
    fn start<'a>(&'a self, _app: &'a AppHandle) -> BoxFuture<'a, Option<String>> {
        Box::pin(async { None })
    }

    /// After [`Updater::start`]: the version an earlier run left ready to install, so Settings
    /// shows it (and its button) before the first look, even offline.
    fn restored<'a>(&'a self, _app: &'a AppHandle) -> BoxFuture<'a, Option<String>> {
        Box::pin(async { None })
    }

    /// Asks the feed for a newer build and, when there is one, downloads it, verifies it and
    /// keeps it ready to install. Returns the version that is ready (`None`: up to date).
    /// `manual` is the person pressing "Check for updates": it may use mobile data.
    fn prepare<'a>(
        &'a self,
        app: &'a AppHandle,
        manual: bool,
        progress: Progress<'a>,
    ) -> BoxFuture<'a, anyhow::Result<Option<String>>>;

    /// What the platform holds right now: the version staged to install and what stops it
    /// installing by itself. `None` when it can't say (the status stays as it is).
    fn staged<'a>(&'a self, _app: &'a AppHandle) -> BoxFuture<'a, Option<Staged>> {
        Box::pin(async { None })
    }

    /// The page sent the person somewhere on purpose (a link, a file picker, an email with a
    /// code): no quiet install for `ms` milliseconds, even if they stay away (0 lets go).
    fn hold<'a>(&'a self, _app: &'a AppHandle, _ms: u64) -> BoxFuture<'a, ()> {
        Box::pin(async {})
    }

    /// The page hands over the update notification's texts in the app's language, and learns
    /// whether the person opened Tutio from that notification (Android).
    fn notice<'a>(&'a self, _app: &'a AppHandle, _texts: NoticeTexts) -> BoxFuture<'a, Notice> {
        Box::pin(async { Notice::default() })
    }

    /// The person asked for the ready update now (Settings). May not return: the app
    /// restarts into the new version.
    fn apply<'a>(&'a self, app: &'a AppHandle) -> BoxFuture<'a, anyhow::Result<()>>;

    /// When this app looks for updates.
    fn schedule(&self) -> Schedule {
        Schedule::default()
    }

    /// A package that was ready is gone (an antivirus took it, someone cleaned the folder):
    /// worth another look now instead of hours later. Asked about once a minute.
    fn lost(&self, _app: &AppHandle) -> bool {
        false
    }

    /// Whether the app goes on without a window once the last one closes, to finish an update,
    /// and for how long (`crate::closing`). `None`: it ends right away.
    fn after_close(&self) -> Option<AfterClose> {
        None
    }

    /// Tutio is closing; this runs last, after sync and cleanup. The desktop installs here.
    /// May not return. True when the installer couldn't start and may in a moment.
    fn on_exit(&self, _app: &AppHandle) -> bool {
        false
    }

    /// Tutio was opened again while [`Updater::on_exit`] is starting the installer, too late to
    /// call it off: the new version should open once it is in.
    fn open_after_install(&self, _app: &AppHandle) {}
}

/// What the platform has staged (see [`Updater::staged`]).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Staged {
    /// The version that installs (`None`: nothing staged; an update went in, or was dropped).
    pub ready: Option<String>,
    /// Why it can't install by itself, if something stops it. Android's: `permission` (Tutio
    /// may not install apps; `autoblocker` when Samsung's Auto Blocker is likely why,
    /// `restricted` when a device policy forbids it), `confirm` (the system wants a tap),
    /// `retry` (quiet installs kept failing: the person can try from Settings), `space` (the
    /// phone is full), `incompatible` (this copy was signed by another key), `device` (this
    /// phone can't take the build) or `unverified` (Android's developer verification blocked
    /// it).
    pub blocked: Option<String>,
}

/// The update notification's words, in the app's language (Android posts it while the page
/// may not be running, so the page hands them over beforehand).
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NoticeTexts {
    /// The notification channel's name in Android's settings.
    pub channel: String,
    pub title: String,
    /// Body when a tap on Android's own screen installs it.
    pub install: String,
    /// Body when Tutio first needs the "install unknown apps" switch.
    pub allow: String,
    /// Android 10+, after an install the person started: "Tutio was updated" ...
    #[serde(default)]
    pub updated: String,
    /// ... "tap to open it" (Android won't let the app reopen itself).
    #[serde(default)]
    pub open: String,
}

/// What Android says back about the update notification.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Notice {
    /// The person opened Tutio from the notification: install now.
    pub requested: bool,
    /// Unix milliseconds since the update has been waiting for the person ...
    pub waiting_since: Option<i64>,
    /// ... and the version that waits (a newer one staged since starts its own count).
    #[serde(default)]
    pub waiting_version: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Busy {
    Checking,
    Downloading,
}

/// What Settings shows about updates. Nothing else ever does.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateStatus {
    /// This app can update itself (false in the browser preview or a platform without it).
    pub supported: bool,
    pub busy: Option<Busy>,
    /// Download progress in percent, when the size is known.
    pub progress: Option<u8>,
    /// The version downloaded, verified and waiting for its moment to install.
    pub ready: Option<String>,
    /// The last look found nothing newer.
    pub up_to_date: bool,
    /// Why the last look failed (an error code the page translates), if it did.
    pub error: Option<String>,
    /// What stops `ready` from installing by itself (see [`Staged::blocked`]).
    pub blocked: Option<String>,
    /// Unix seconds of the last finished look.
    pub checked_at: Option<i64>,
}

/// The status and the one-at-a-time rule, without Tauri (tested below).
#[derive(Default)]
pub struct Tracker {
    status: Mutex<UpdateStatus>,
    /// Bytes of the running download, as last reported (`None`: nothing downloads).
    bytes: Mutex<Option<(u64, Option<u64>)>>,
    /// Held while a look runs: the background loop and the Settings button never download
    /// the same package twice side by side.
    running: tokio::sync::Mutex<()>,
}

impl Tracker {
    pub fn supported() -> Self {
        let tracker = Self::default();
        tracker.status.lock().unwrap().supported = true;
        tracker
    }

    pub fn status(&self) -> UpdateStatus {
        self.status.lock().unwrap().clone()
    }

    fn edit(&self, f: impl FnOnce(&mut UpdateStatus)) {
        f(&mut self.status.lock().unwrap());
    }

    /// A look starts. Nothing is busy any more once the answer is dropped, also when the look
    /// was given up halfway.
    fn begin(&self) -> Looking<'_> {
        self.edit(|s| {
            s.busy = Some(Busy::Checking);
            s.progress = None;
        });
        *self.bytes.lock().unwrap() = None;
        Looking(self)
    }

    /// Something is left to do for an update before the app may go: nothing is ready, and it
    /// is looking, hasn't looked yet, or its last look didn't work out.
    fn unfinished(&self) -> bool {
        let s = self.status.lock().unwrap();
        s.ready.is_none() && (s.busy.is_some() || !s.up_to_date)
    }

    fn progress(&self, downloaded: u64, total: Option<u64>) {
        *self.bytes.lock().unwrap() = Some((downloaded, total));
        let pct = total
            .filter(|t| *t > 0)
            .map(|t| (downloaded.saturating_mul(100) / t).min(100) as u8);
        self.edit(|s| {
            s.busy = Some(Busy::Downloading);
            s.progress = pct;
        });
    }

    fn finish(&self, result: &anyhow::Result<Option<String>>, now: i64) {
        self.edit(|s| {
            s.busy = None;
            s.progress = None;
            s.checked_at = Some(now);
            match result {
                Ok(ready) => {
                    s.up_to_date = ready.is_none();
                    s.ready = ready.clone();
                    s.error = None;
                    if s.ready.is_none() {
                        s.blocked = None;
                    }
                }
                // A failed look keeps what is already ready: it still installs.
                Err(e) => {
                    s.up_to_date = false;
                    s.error = Some(format!("{e:#}"));
                }
            }
        });
    }

    /// A version an earlier run left ready; a look that already ran knows better.
    fn restore(&self, version: String) {
        self.edit(|s| {
            if s.checked_at.is_none() && s.ready.is_none() {
                s.ready = Some(version);
                s.up_to_date = false;
            }
        });
    }

    fn set_error(&self, error: Option<String>) {
        self.edit(|s| s.error = error);
    }

    /// The platform's word on what is staged wins: what it no longer holds won't install.
    fn sync(&self, staged: Staged) {
        self.edit(|s| {
            if staged.ready.is_some() {
                s.up_to_date = false;
            }
            s.ready = staged.ready;
            s.blocked = s.ready.as_ref().and(staged.blocked);
        });
    }
}

/// A look in progress (see [`Tracker::begin`]).
struct Looking<'a>(&'a Tracker);

impl Drop for Looking<'_> {
    fn drop(&mut self) {
        self.0.edit(|s| {
            s.busy = None;
            s.progress = None;
        });
        *self.0.bytes.lock().unwrap() = None;
    }
}

/// When to look again after `failures` failed looks in a row (0: the last one worked).
pub fn next_check(schedule: &Schedule, failures: u32) -> Duration {
    if failures == 0 {
        return RECHECK;
    }
    let factor = 1u32 << (failures - 1).min(8);
    (schedule.retry * factor).min(RECHECK)
}

/// Whether the look set for `next` is still to come. A clock put back (set wrong at boot, then
/// corrected) doesn't push it away: no look is ever more than [`RECHECK`] ahead.
pub fn still_to_come(next: SystemTime, now: SystemTime) -> bool {
    next.duration_since(now)
        .is_ok_and(|left| !left.is_zero() && left <= RECHECK)
}

/// The look has to wait for something else to change (see [`Schedule::held`]); no failure.
pub fn held_back(error: &str) -> bool {
    matches!(
        error,
        "update_metered" | "update_watching" | "update_offline"
    )
}

/// Whether a closed app tries again right away after `looks` of them: the connection failed, not
/// the release or the disk. A download goes on from where it broke; a feed that doesn't answer
/// is asked once more, not over and over by every copy that closes while it is down.
fn worth_retrying(error: &str, looks: u32) -> bool {
    error.starts_with("update_download") || (error.starts_with("update_check") && looks < 2)
}

/// Why a closed app stops waiting for its update; the next run goes on from there.
#[derive(Clone, Copy, Debug, PartialEq)]
enum GiveUp {
    /// The limit is up.
    TooLong,
    /// Nothing arrives.
    Stalled,
    /// At this speed the rest doesn't fit in the time left.
    TooSlow,
}

/// The rule for a closed app: how long the rest of an update is worth waiting for.
struct Finishing {
    limits: AfterClose,
    started: Instant,
    /// When a byte last arrived.
    moved: Instant,
    /// The download as first seen after the close, and when.
    first: Option<(u64, Instant)>,
    last: u64,
}

impl Finishing {
    fn new(limits: AfterClose, now: Instant) -> Self {
        Self {
            limits,
            started: now,
            moved: now,
            first: None,
            last: 0,
        }
    }

    /// `bytes`: the running download's `(downloaded, total)`, when there is one.
    fn verdict(&mut self, now: Instant, bytes: Option<(u64, Option<u64>)>) -> Option<GiveUp> {
        let elapsed = now.duration_since(self.started);
        if elapsed >= self.limits.limit {
            return Some(GiveUp::TooLong);
        }
        if let Some((downloaded, _)) = bytes {
            if self.first.is_none() || downloaded != self.last {
                self.moved = now;
                self.last = downloaded;
            }
            self.first.get_or_insert((downloaded, now));
        }
        if now.duration_since(self.moved) >= self.limits.stall {
            return Some(GiveUp::Stalled);
        }
        let (downloaded, total) = bytes?;
        let (from, since) = self.first?;
        let watched = now.duration_since(since);
        if watched < JUDGE_AFTER {
            return None;
        }
        let speed = downloaded.saturating_sub(from) as f64 / watched.as_secs_f64();
        let left = total?.saturating_sub(downloaded) as f64;
        let time = self.limits.limit.saturating_sub(elapsed).as_secs_f64();
        (left > speed * time).then_some(GiveUp::TooSlow)
    }
}

/// The app's updater and its status, managed by the shell.
pub struct Updates {
    updater: Option<Box<dyn Updater>>,
    tracker: Tracker,
}

impl Updates {
    pub fn new(updater: Option<Box<dyn Updater>>) -> Self {
        let tracker = if updater.is_some() {
            Tracker::supported()
        } else {
            Tracker::default()
        };
        Self { updater, tracker }
    }

    pub fn status(&self) -> UpdateStatus {
        self.tracker.status()
    }

    /// One look. When one is already running, the background loop waits for it instead of
    /// starting another; the person's "Check for updates" waits and then looks itself (the
    /// running one may have held back on mobile data). Never fails: the outcome is in the
    /// status.
    pub async fn check(&self, app: &AppHandle, manual: bool) -> UpdateStatus {
        let Some(updater) = &self.updater else {
            return self.status();
        };
        let _running = match self.tracker.running.try_lock() {
            Ok(guard) => guard,
            Err(_) if !manual => {
                let _ = self.tracker.running.lock().await;
                return self.status();
            }
            Err(_) => self.tracker.running.lock().await,
        };
        let _looking = self.tracker.begin();
        let progress = |downloaded, total| self.tracker.progress(downloaded, total);
        let result = updater.prepare(app, manual, &progress).await;
        match &result {
            Err(e) => tracing::warn!(error = %format!("{e:#}"), manual, "update check failed"),
            Ok(Some(version)) => {
                tracing::info!(%version, "update ready, installs at the next quiet moment");
            }
            Ok(None) => {}
        }
        self.tracker.finish(&result, now());
        self.refresh(app).await;
        self.status()
    }

    /// At launch: what an earlier run left (see [`Updater::start`]).
    pub async fn start(&self, app: &AppHandle) {
        let Some(updater) = &self.updater else { return };
        let _running = self.tracker.running.lock().await;
        let problem = updater.start(app).await;
        self.tracker.set_error(problem);
        if let Some(version) = updater.restored(app).await {
            self.tracker.restore(version);
        }
        if let Some(staged) = updater.staged(app).await {
            self.tracker.sync(staged);
        }
    }

    /// Asks the platform again what is staged and what stops it (the person may have just
    /// allowed installs in Android's settings, or the update went in some other way). Not
    /// while a look runs: it is about to stage something else.
    pub async fn refresh(&self, app: &AppHandle) {
        let Some(updater) = &self.updater else { return };
        if self.tracker.status().busy.is_some() {
            return;
        }
        if let Some(staged) = updater.staged(app).await {
            self.tracker.sync(staged);
        }
    }

    pub async fn hold(&self, app: &AppHandle, ms: u64) {
        if let Some(updater) = &self.updater {
            updater.hold(app, ms).await;
        }
    }

    pub async fn notice(&self, app: &AppHandle, texts: NoticeTexts) -> Notice {
        match &self.updater {
            Some(updater) => updater.notice(app, texts).await,
            None => Notice::default(),
        }
    }

    pub async fn apply(&self, app: &AppHandle) -> anyhow::Result<()> {
        let updater = self
            .updater
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("update_unsupported"))?;
        if self.tracker.status().ready.is_none() {
            anyhow::bail!("no_pending_update");
        }
        // Not while a look runs: it could be replacing the package being installed. A look
        // that is downloading a newer build can take minutes: say so instead of waiting.
        let Ok(_running) = tokio::time::timeout(APPLY_WAIT, self.tracker.running.lock()).await
        else {
            anyhow::bail!("update_busy");
        };
        let result = updater.apply(app).await;
        // Still here on Android (installs in the background), or the install didn't start.
        crate::resume_after_wind_down();
        result
    }

    /// The last window closed and everything is saved: finishes the look or the download still
    /// running (or the look this run never got to), within the platform's [`AfterClose`]. The
    /// line is all the download's now. Returns once there is nothing left worth waiting for:
    /// the caller installs what is ready and ends the app. If Tutio is opened again meanwhile
    /// (`closed` turns false), a look that runs goes on as any other, without the limits.
    pub(crate) async fn finish(&self, app: &AppHandle, closed: impl Fn() -> bool) {
        let Some(limits) = self.after_close() else {
            return;
        };
        let mut rule = Finishing::new(limits, Instant::now());
        let mut looks = 0;
        while closed() && self.tracker.unfinished() {
            let mut look = std::pin::pin!(self.check(app, false));
            let status = loop {
                tokio::select! {
                    status = &mut look => break status,
                    () = tokio::time::sleep(WATCH_EVERY) => {
                        let bytes = *self.tracker.bytes.lock().unwrap();
                        if closed() && let Some(why) = rule.verdict(Instant::now(), bytes) {
                            tracing::info!(?why, ?bytes, "the update goes on next time Tutio opens");
                            return;
                        }
                    }
                }
            };
            looks += 1;
            let again = |error| worth_retrying(error, looks);
            if !status.error.as_deref().is_some_and(again) {
                return;
            }
            tokio::time::sleep(TRY_AGAIN).await;
            if let Some(why) = rule.verdict(Instant::now(), None) {
                tracing::info!(?why, "the update goes on next time Tutio opens");
                return;
            }
        }
    }

    pub fn schedule(&self) -> Schedule {
        self.updater
            .as_ref()
            .map_or_else(Schedule::default, |u| u.schedule())
    }

    /// See [`Updater::after_close`].
    pub fn after_close(&self) -> Option<AfterClose> {
        self.updater.as_ref()?.after_close()
    }

    /// See [`Updater::lost`].
    pub fn lost(&self, app: &AppHandle) -> bool {
        self.updater.as_ref().is_some_and(|u| u.lost(app))
    }

    /// See [`Updater::on_exit`].
    pub fn on_exit(&self, app: &AppHandle) -> bool {
        self.updater.as_ref().is_some_and(|u| u.on_exit(app))
    }

    /// See [`Updater::open_after_install`].
    pub fn open_after_install(&self, app: &AppHandle) {
        if let Some(updater) = &self.updater {
            updater.open_after_install(app);
        }
    }

    pub fn enabled(&self) -> bool {
        self.updater.is_some()
    }
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schedule_backs_off_and_caps() {
        let android = Schedule::default();
        assert_eq!(next_check(&android, 0), RECHECK);
        assert_eq!(next_check(&android, 1), RETRY);
        assert_eq!(next_check(&android, 2), RETRY * 2);
        assert_eq!(next_check(&android, 3), RETRY * 4);
        assert_eq!(next_check(&android, 10), RECHECK);
        assert_eq!(next_check(&android, u32::MAX), RECHECK);
        // A platform with a shorter first retry backs off the same way.
        let minute = Duration::from_secs(60);
        let sooner = Schedule {
            retry: minute,
            ..android
        };
        assert_eq!(next_check(&sooner, 0), RECHECK);
        assert_eq!(next_check(&sooner, 1), minute);
        assert_eq!(next_check(&sooner, 5), minute * 16);
        assert_eq!(next_check(&sooner, u32::MAX), minute * 256);
    }

    #[test]
    fn a_look_is_due_from_its_very_moment() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        let second = Duration::from_secs(1);
        assert!(still_to_come(now + second, now));
        assert!(still_to_come(now + RECHECK, now));
        // Set for now and asked within the same tick of the clock: the first look of a run
        // used to wait another minute then.
        assert!(!still_to_come(now, now));
        assert!(!still_to_come(now - second, now));
        assert!(
            !still_to_come(now + RECHECK + second, now),
            "the clock was put back"
        );
    }

    /// Android's rules are the maintainer's: a platform that says nothing keeps them.
    #[test]
    fn the_defaults_are_androids() {
        struct Quiet;
        impl Updater for Quiet {
            fn prepare<'a>(
                &'a self,
                _: &'a AppHandle,
                _: bool,
                _: Progress<'a>,
            ) -> BoxFuture<'a, anyhow::Result<Option<String>>> {
                Box::pin(async { Ok(None) })
            }
            fn apply<'a>(&'a self, _: &'a AppHandle) -> BoxFuture<'a, anyhow::Result<()>> {
                Box::pin(async { Ok(()) })
            }
        }
        let minutes = |m: u64| Duration::from_secs(m * 60);
        let schedule = Quiet.schedule();
        assert_eq!(schedule.first, Duration::from_secs(45));
        assert_eq!((schedule.retry, schedule.held), (minutes(15), minutes(15)));
        assert_eq!(RECHECK, minutes(360));
        assert_eq!(Quiet.after_close(), None, "it ends with its last window");
    }

    #[test]
    fn a_look_that_waits_for_something_else_is_no_failure() {
        for held in ["update_metered", "update_watching", "update_offline"] {
            assert!(held_back(held), "{held}");
            assert!(!worth_retrying(held, 1), "{held}");
        }
        assert!(!held_back("update_check: dns error"));
        // A closed app tries again only what the connection broke.
        assert!(worth_retrying("update_check: dns error", 1));
        assert!(!worth_retrying("update_check: dns error", 2));
        assert!(worth_retrying("update_download: ended at 3 of 9 bytes", 5));
        for not in ["update_space", "update_corrupt: x", "update_mismatch: x"] {
            assert!(!worth_retrying(not, 1), "{not}");
        }
    }

    const MB: u64 = 1024 * 1024;

    fn finishing(now: Instant) -> Finishing {
        let limits = AfterClose {
            limit: Duration::from_secs(180),
            stall: Duration::from_secs(15),
        };
        Finishing::new(limits, now)
    }

    #[test]
    fn a_closed_app_waits_while_the_rest_arrives_in_time() {
        let start = Instant::now();
        let at = |s: u64| start + Duration::from_secs(s);
        let mut rule = finishing(start);
        // 40 MB at 1 MB/s, half of it there already when the window closed.
        for s in 0..20 {
            let bytes = Some(((20 + s) * MB, Some(40 * MB)));
            assert_eq!(rule.verdict(at(s), bytes), None, "after {s} s");
        }
    }

    #[test]
    fn a_closed_app_gives_up_on_a_line_that_stopped() {
        let start = Instant::now();
        let at = |s: u64| start + Duration::from_secs(s);
        // Nothing at all: not even the feed answers.
        let mut rule = finishing(start);
        assert_eq!(rule.verdict(at(14), None), None);
        assert_eq!(rule.verdict(at(15), None), Some(GiveUp::Stalled));
        // It was arriving and then it wasn't.
        let mut rule = finishing(start);
        assert_eq!(rule.verdict(at(0), Some((10 * MB, Some(40 * MB)))), None);
        assert_eq!(rule.verdict(at(9), Some((38 * MB, Some(40 * MB)))), None);
        assert_eq!(rule.verdict(at(23), Some((38 * MB, Some(40 * MB)))), None);
        assert_eq!(
            rule.verdict(at(24), Some((38 * MB, Some(40 * MB)))),
            Some(GiveUp::Stalled)
        );
    }

    #[test]
    fn a_closed_app_does_not_start_what_it_cannot_finish() {
        let start = Instant::now();
        let at = |s: u64| start + Duration::from_secs(s);
        // 100 KB/s: 40 MB would take almost seven minutes.
        let mut rule = finishing(start);
        let bytes = |s: u64| Some((s * 100 * 1024, Some(40 * MB)));
        for s in 0..10 {
            assert_eq!(rule.verdict(at(s), bytes(s)), None, "after {s} s");
        }
        assert_eq!(rule.verdict(at(10), bytes(10)), Some(GiveUp::TooSlow));
        // The same line with little left goes on.
        let mut rule = finishing(start);
        let bytes = |s: u64| Some((38 * MB + s * 100 * 1024, Some(40 * MB)));
        for s in 0..20 {
            assert_eq!(rule.verdict(at(s), bytes(s)), None, "after {s} s");
        }
        // A server that doesn't say the size: only the limit and the stall count.
        let mut rule = finishing(start);
        for s in 0..180 {
            assert_eq!(rule.verdict(at(s), Some((s * 1024, None))), None);
        }
        assert_eq!(
            rule.verdict(at(180), Some((180 * 1024, None))),
            Some(GiveUp::TooLong)
        );
    }

    #[test]
    fn what_is_left_to_do_when_the_window_closes() {
        let t = Tracker::supported();
        assert!(t.unfinished(), "closed before the first look");
        let looking = t.begin();
        t.finish(&Ok(None), 1);
        drop(looking);
        assert!(!t.unfinished(), "up to date");
        // A later look of the same run is still going.
        let looking = t.begin();
        assert!(t.unfinished());
        t.finish(&Err(anyhow::anyhow!("update_download")), 2);
        drop(looking);
        assert!(t.unfinished(), "the download broke");
        t.finish(&Ok(Some("1.5.2026".into())), 3);
        assert!(!t.unfinished(), "ready: it installs now");
        // Even while a newer one downloads: that one goes on after this one is in.
        let _looking = t.begin();
        assert!(!t.unfinished());
    }

    #[test]
    fn a_look_given_up_halfway_leaves_nothing_busy() {
        let t = Tracker::supported();
        let looking = t.begin();
        t.progress(5, Some(10));
        assert_eq!(*t.bytes.lock().unwrap(), Some((5, Some(10))));
        drop(looking);
        assert_eq!((t.status().busy, t.status().progress), (None, None));
        assert_eq!(*t.bytes.lock().unwrap(), None);
    }

    #[test]
    fn progress_is_a_percentage_only_when_the_size_is_known() {
        let t = Tracker::supported();
        let _looking = t.begin();
        assert_eq!(t.status().busy, Some(Busy::Checking));
        t.progress(50, Some(200));
        assert_eq!(t.status().busy, Some(Busy::Downloading));
        assert_eq!(t.status().progress, Some(25));
        t.progress(10, None);
        assert_eq!(t.status().progress, None);
        t.progress(10, Some(0));
        assert_eq!(t.status().progress, None);
        t.progress(300, Some(200));
        assert_eq!(t.status().progress, Some(100));
    }

    #[test]
    fn a_found_update_is_ready_and_a_later_failure_keeps_it() {
        let t = Tracker::supported();
        let _looking = t.begin();
        t.finish(&Ok(Some("1.5.2026".into())), 10);
        let s = t.status();
        assert_eq!(s.ready.as_deref(), Some("1.5.2026"));
        assert!(!s.up_to_date && s.busy.is_none() && s.error.is_none());
        assert_eq!(s.checked_at, Some(10));

        t.sync(Staged {
            ready: Some("1.5.2026".into()),
            blocked: Some("permission".into()),
        });
        let _looking = t.begin();
        t.finish(&Err(anyhow::anyhow!("update_download")), 20);
        let s = t.status();
        assert_eq!(s.ready.as_deref(), Some("1.5.2026"));
        assert_eq!(s.error.as_deref(), Some("update_download"));
        assert_eq!(s.blocked.as_deref(), Some("permission"));
    }

    #[test]
    fn up_to_date_clears_what_was_ready() {
        let t = Tracker::supported();
        t.finish(&Ok(Some("1.5.2026".into())), 1);
        t.sync(Staged {
            ready: Some("1.5.2026".into()),
            blocked: Some("confirm".into()),
        });
        t.finish(&Ok(None), 2);
        let s = t.status();
        assert!(s.up_to_date);
        assert_eq!((s.ready, s.blocked), (None, None));
    }

    #[test]
    fn a_restored_update_shows_until_a_look_knows_better() {
        let t = Tracker::supported();
        t.restore("1.2.2026".into());
        assert_eq!(t.status().ready.as_deref(), Some("1.2.2026"));
        t.finish(&Ok(None), 1);
        assert_eq!(t.status().ready, None);
        // A look already ran: its answer stands.
        t.restore("1.2.2026".into());
        assert_eq!(t.status().ready, None);
    }

    #[test]
    fn nothing_is_blocked_without_a_ready_update() {
        let t = Tracker::supported();
        t.sync(Staged {
            ready: None,
            blocked: Some("permission".into()),
        });
        assert_eq!(t.status().blocked, None);
    }

    #[test]
    fn what_the_platform_no_longer_holds_is_not_ready() {
        // A failed look keeps `ready`; the platform then says nothing is staged (its file is
        // gone, or the update went in another way): Settings must not offer it any more.
        let t = Tracker::supported();
        t.finish(&Ok(Some("1.5.2026".into())), 1);
        t.finish(&Err(anyhow::anyhow!("update_mismatch")), 2);
        assert_eq!(t.status().ready.as_deref(), Some("1.5.2026"));
        t.sync(Staged::default());
        let s = t.status();
        assert_eq!((s.ready, s.blocked), (None, None));
        assert_eq!(s.error.as_deref(), Some("update_mismatch"));
    }

    #[test]
    fn the_platform_names_what_is_staged() {
        let t = Tracker::supported();
        t.finish(&Ok(None), 1);
        t.sync(Staged {
            ready: Some("1.6.2026".into()),
            blocked: Some("confirm".into()),
        });
        let s = t.status();
        assert_eq!(s.ready.as_deref(), Some("1.6.2026"));
        assert_eq!(s.blocked.as_deref(), Some("confirm"));
        assert!(!s.up_to_date);
    }

    #[test]
    fn status_serializes_for_the_page() {
        let t = Tracker::supported();
        t.progress(1, Some(4));
        let json = serde_json::to_value(t.status()).unwrap();
        assert_eq!(json["busy"], "downloading");
        assert_eq!(json["progress"], 25);
        assert_eq!(json["upToDate"], false);
        assert_eq!(json["supported"], true);
    }
}
