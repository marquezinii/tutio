//! Silent self-updates, the part every app shares: when to look, what to tell Settings, and
//! when a ready update may install. A newer build is found, downloaded and checked in the
//! background, and installs at a moment nobody is using Tutio (on the desktop when it closes,
//! on Android when it goes to the background). Only when Android won't let it install without
//! the person (older Android, the install switch off) does Tutio say so: a notification when
//! the app is left, and after a few days a small notice on the home page.
//!
//! Each app brings the platform half as an [`Updater`]: where the feed is, how a package is
//! verified and kept, and how it gets installed.

use std::sync::Mutex;
use std::time::Duration;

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

    /// Tutio is closing; this runs last, after sync and cleanup. The desktop installs here.
    /// May not return.
    fn on_exit(&self, _app: &AppHandle) {}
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

    fn begin(&self) {
        self.edit(|s| {
            s.busy = Some(Busy::Checking);
            s.progress = None;
        });
    }

    fn progress(&self, downloaded: u64, total: Option<u64>) {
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

/// When to look again after `failures` failed looks in a row (0: the last one worked).
pub fn next_check(failures: u32) -> Duration {
    if failures == 0 {
        return RECHECK;
    }
    let factor = 1u32 << (failures - 1).min(8);
    (RETRY * factor).min(RECHECK)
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
        self.tracker.begin();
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

    pub fn on_exit(&self, app: &AppHandle) {
        if let Some(updater) = &self.updater {
            updater.on_exit(app);
        }
    }

    pub fn enabled(&self) -> bool {
        self.updater.is_some()
    }
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schedule_backs_off_and_caps() {
        assert_eq!(next_check(0), RECHECK);
        assert_eq!(next_check(1), RETRY);
        assert_eq!(next_check(2), RETRY * 2);
        assert_eq!(next_check(3), RETRY * 4);
        assert_eq!(next_check(10), RECHECK);
        assert_eq!(next_check(u32::MAX), RECHECK);
    }

    #[test]
    fn progress_is_a_percentage_only_when_the_size_is_known() {
        let t = Tracker::supported();
        t.begin();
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
        t.begin();
        t.finish(&Ok(Some("1.5.2026".into())), 10);
        let s = t.status();
        assert_eq!(s.ready.as_deref(), Some("1.5.2026"));
        assert!(!s.up_to_date && s.busy.is_none() && s.error.is_none());
        assert_eq!(s.checked_at, Some(10));

        t.sync(Staged {
            ready: Some("1.5.2026".into()),
            blocked: Some("permission".into()),
        });
        t.begin();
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
