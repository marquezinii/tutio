//! Signed self-updates (minisign) from the release feed, through tauri-plugin-updater, without
//! a word to the person: the background loop (`tutio_shell::update`) finds a newer build, this
//! downloads and verifies it and keeps it on disk, and it installs when Tutio closes. The
//! installer runs quietly (`installMode: quiet` = NSIS `/S /UPDATE`, per-user install: no UAC,
//! no window, shortcuts left as they are) and does not reopen the app; next time Tutio opens, it
//! is the new version. `scripts/desktop-updater-config.test.mjs` keeps the config that way.
//! Every way a run can end, and what becomes of the update then: `docs/atualizacao-windows.md`.
//!
//! Soon, because a run may be short (a film opened at once, watched a little, Tutio closed):
//! - The feed is asked seconds after launch ([`FIRST_CHECK`]), and again minutes after a
//!   failure ([`RETRY`]).
//! - The download runs beside a video, slowly and only on what the video can spare
//!   (`pace.rs`), and at full speed the moment it ends.
//! - Tutio closed in the middle of it: the window goes, the process finishes it out of sight
//!   within [`AFTER_CLOSE`] (`tutio_shell`'s `closing`) and installs. A line too slow for that
//!   stops it, and the next run goes on where it stopped (`download.rs`).
//! - A package that was ready and never got its chance (Windows shut down, Tutio killed) waits
//!   for the next close; when that one doesn't come either, it installs as Tutio opens
//!   (`installs.rs`, [`launch_plugin`]).
//!
//! It still waits on a metered connection (a phone's hotspot), unless the person pressed "Check
//! for updates", and when the disk has no room for it.
//!
//! What is kept in `<cache>/updates`, besides the notes of `installs.rs`:
//! - `tutio-<version>.pkg`: the package, checked against the release's signature (a half
//!   download sits beside it as `.part`, with the signature it belongs to in `.part.sig`).
//! - `release.json`: the feed entry it came from (signature included), so the next run can
//!   install it on close even if it never reaches the feed (offline, closed within a minute).
//! - `rejected.json`: a release whose package failed its signature check, and how often. After
//!   [`MAX_BAD_DOWNLOADS`] it isn't downloaded again by itself: the release is broken (or not
//!   ours), and the next one is awaited.
//!
//! The plugin writes each installer it runs to `%TEMP%\<app>-<version>-updater-*` and never
//! removes it (the process exits right after starting it); the next launch sweeps them.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime};

use anyhow::Context;
use serde::{Deserialize, Serialize};
use tauri::plugin::TauriPlugin;
use tauri::{AppHandle, Manager, Url, Wry};
use tauri_plugin_updater::{Update, UpdaterBuilder, UpdaterExt};
use tokio::sync::watch;
use tokio::time::Instant;
use tutio_shell::update::{AfterClose, Blocked, Progress, RECHECK, Schedule, Staged, Updater};
use tutio_shell::{BoxFuture, clock};

use crate::download;
use crate::installs::{self, LastInstall, Launch};
use crate::pace::{self, Pace, Turn};
use crate::place;

/// The first look comes this soon after launch: a question of a few KB, once the window is up.
const FIRST_CHECK: Duration = Duration::from_secs(2);
/// The first look after a failed one, doubling up to six hours.
const RETRY: Duration = Duration::from_secs(60);
/// Held back (a metered connection, no connection at all): looked at again this often. The
/// feed isn't asked again for it.
const HELD: Duration = Duration::from_secs(60);
/// While Tutio is this fresh, the download leaves most of the line to the home page.
const SETTLED_AFTER: Duration = Duration::from_secs(10);
/// How long a closed Tutio may go on to finish a download. Three minutes bring the whole
/// package (some 38 MB) over 2 Mbit/s; less than that is left for the next run.
const AFTER_CLOSE: AfterClose = AfterClose {
    limit: Duration::from_secs(180),
    stall: Duration::from_secs(15),
};
/// How often a running download makes sure the connection isn't a metered one by now.
const METERED_EVERY: Duration = Duration::from_secs(15);
/// Packages that vanished from the disk in one run before Tutio stops fetching them again.
const MAX_LOST: u32 = 1;

/// Asking the feed is small: a dead connection should fail fast and retry later.
const CHECK_TIMEOUT: Duration = Duration::from_secs(30);
/// No overall limit on the download (a slow line takes as long as it takes), but a connection
/// that stops sending fails instead of hanging.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const READ_TIMEOUT: Duration = Duration::from_secs(60);

const RELEASE_FILE: &str = "release.json";
const REJECTED_FILE: &str = "rejected.json";

/// Downloads of one release that failed the signature check before Tutio stops fetching it by
/// itself (40 MB at every retry otherwise).
const MAX_BAD_DOWNLOADS: u32 = 2;
/// Free space kept on a disk beyond what the update puts there (the installer unpacks and
/// replaces the installed files; Windows needs room too).
const SPACE_MARGIN: u64 = 128 * 1024 * 1024;

/// A verified package on disk and the release it belongs to (its signature, for the second
/// check right before installing).
#[derive(Clone)]
struct Package {
    update: Update,
    file: PathBuf,
}

/// A release whose package failed its signature check (see [`MAX_BAD_DOWNLOADS`]).
#[derive(Serialize, Deserialize, Debug, PartialEq)]
struct Rejected {
    signature: String,
    count: u32,
}

/// The feed's answer kept while its download waits, and since when (wall clock: a laptop's
/// sleep counts, and a clock put back ends it).
#[derive(Clone)]
struct Held {
    update: Update,
    since: SystemTime,
}

pub struct DesktopUpdater {
    staged: Mutex<Option<Package>>,
    /// The feed's answer while its download waits (a metered connection): the looks every
    /// minute until it may go ahead don't ask the feed again (tutio.online counts feed
    /// requests as a rough number of installed copies).
    held: Mutex<Option<Held>>,
    client: OnceLock<reqwest::Client>,
    /// When Tutio counts as opened (see [`SETTLED_AFTER`]).
    settled: Instant,
    /// Ready packages that vanished from the disk in this run.
    lost: AtomicU32,
}

impl Default for DesktopUpdater {
    fn default() -> Self {
        Self {
            staged: Mutex::default(),
            held: Mutex::default(),
            client: OnceLock::new(),
            settled: Instant::now() + SETTLED_AFTER,
            lost: AtomicU32::new(0),
        }
    }
}

impl DesktopUpdater {
    fn staged(&self) -> Option<Package> {
        self.staged.lock().unwrap().clone()
    }

    fn set_staged(&self, package: Option<Package>) {
        *self.staged.lock().unwrap() = package;
    }

    /// At launch: what the last run left. A package from a release newer than this app,
    /// still checking out, is ready to install on close again, without waiting for the feed.
    async fn restore(&self, app: &AppHandle) -> Option<String> {
        let name = app.package_info().name.clone();
        let temp = std::env::temp_dir();
        let swept = tokio::task::spawn_blocking(move || {
            installs::sweep_installer_copies(
                &temp,
                &name,
                installs::TEMP_MIN_AGE,
                SystemTime::now(),
            )
        })
        .await
        .unwrap_or(0);
        if swept > 0 {
            tracing::info!(swept, "removed installer copies left by earlier updates");
        }
        let dir = updates_dir(app).ok()?;
        let last = last_install(app, &dir);
        let mut problem = None;
        match last {
            Some(LastInstall::Done) => {
                installs::clean_after_install(&dir, &app.package_info().version.to_string());
                return None;
            }
            Some(LastInstall::Running) => {
                tracing::info!("an update may still be installing");
            }
            Some(LastInstall::Failed | LastInstall::CutShort) => {
                tracing::warn!(?last, "the last update did not install");
                problem = Some("update_install_failed".to_owned());
            }
            None => {}
        }
        let package = waiting_package(app, &dir, last)?;
        if checks_out(&package.update, &package.file).await == Some(false) {
            tokio::fs::remove_file(&package.file).await.ok();
            return problem;
        }
        self.set_staged(Some(package));
        problem
    }

    /// Asks the feed for a build newer than this one (or this very one, when only half of it is
    /// in place and its package may be gone).
    async fn ask_feed(&self, app: &AppHandle, dir: &Path) -> anyhow::Result<Option<Update>> {
        let last = last_install(app, dir);
        let feeds = updater_config(app, "endpoints").context("update_check")?;
        first_answer(feeds, |feed| async move {
            let found = builder(app, last)
                .endpoints(vec![feed])?
                .timeout(CHECK_TIMEOUT)
                .configure_client(|c| {
                    c.connect_timeout(CONNECT_TIMEOUT)
                        .read_timeout(READ_TIMEOUT)
                })
                .build()?
                .check()
                .await?;
            Ok(found)
        })
        .await
        .context("update_check")
    }

    async fn prepare_inner(
        &self,
        app: &AppHandle,
        manual: bool,
        progress: Progress<'_>,
    ) -> anyhow::Result<Option<String>> {
        let dir = updates_dir(app)?;
        let now = SystemTime::now();
        let held = self.held.lock().unwrap().take();
        let held = held.filter(|h| keeps_held_answer(h.since, now, manual));
        // Since when the answer in hand has been held: kept from the first hold, so a hold
        // that lasts days still asks the feed every few hours (a newer release may be out).
        let since = held.as_ref().map_or(now, |h| h.since);
        let found = match held {
            Some(h) => Some(h.update),
            None => match self.ask_feed(app, &dir).await {
                Ok(found) => found,
                // Nothing was asked: no failure to back off from, only a line to wait for.
                Err(e) if offline().await => {
                    tracing::debug!(error = %format!("{e:#}"), "no connection");
                    anyhow::bail!("update_offline");
                }
                Err(e) => return Err(e),
            },
        };
        let Some(update) = found else {
            // Up to date: whatever an earlier version left to install is spent.
            self.set_staged(None);
            tokio::fs::remove_dir_all(&dir).await.ok();
            return Ok(None);
        };
        // The feed itself is not signed: only the package's signature protects the bytes. A
        // link in the clear would still let anyone on the way see and stall the download.
        if update.download_url.scheme() != "https" {
            anyhow::bail!("update_insecure: {}", update.download_url);
        }
        let version = update.version.clone();
        if self
            .staged()
            .is_some_and(|s| s.update.version == version && s.file.exists())
        {
            return Ok(Some(version));
        }
        let file = dir.join(package_name(&version));
        // Downloaded by an earlier run (Tutio was closed before it could install, or the
        // install didn't go through): reused when it still checks out, no second download.
        let reused = checks_out(&update, &file).await == Some(true);
        if !reused {
            // Tens of MB nobody asked for: not on a metered connection. The person's own check
            // goes ahead.
            let got = if !manual && metered().await {
                Err(anyhow::anyhow!("update_metered"))
            } else {
                self.download(app, &dir, &file, &update, manual, progress)
                    .await
            };
            if let Err(e) = got {
                if e.to_string() == "update_metered" {
                    *self.held.lock().unwrap() = Some(Held { update, since });
                }
                return Err(e);
            }
        }
        let release = serde_json::to_vec(&update.raw_json)?;
        write_atomically(&dir, &dir.join(RELEASE_FILE), &release).await?;
        // Staged before the older package goes: closing Tutio right now installs this one.
        self.set_staged(Some(Package {
            update,
            file: file.clone(),
        }));
        remove_other_packages(&dir, &file).await;
        Ok(Some(version))
    }

    /// Downloads the package to `file` (continuing a download cut short), at the pace a video
    /// leaves it, and checks it against the release's signature. A release whose package keeps
    /// failing that check is set aside. Stops with `update_metered` when the connection becomes
    /// one that counts, unless `manual`.
    async fn download(
        &self,
        app: &AppHandle,
        dir: &Path,
        file: &Path,
        update: &Update,
        manual: bool,
        progress: Progress<'_>,
    ) -> anyhow::Result<()> {
        let rejected_path = dir.join(REJECTED_FILE);
        let rejected = read_json::<Rejected>(&rejected_path).await;
        if !manual && set_aside(rejected.as_ref(), &update.signature) {
            anyhow::bail!(
                "update_mismatch: {} failed its signature check before",
                update.version
            );
        }
        tokio::fs::create_dir_all(dir).await?;
        let cache = disk(dir);
        let temp = disk(&std::env::temp_dir());
        let room = move |total: u64, left: u64| has_room(&cache, &temp, left, total);
        // The first turn is known before the first byte: a video that is opening right now
        // already has the line to itself.
        let turns = watch::channel(pace::turn(Turn::Full, pace::scene(app, self.settled).await)).0;
        let fetching = download::fetch(
            self.client(app)?,
            update.download_url.as_str(),
            file,
            &update.signature,
            room,
            Pace::new(turns.subscribe()),
            progress,
        );
        let got = tokio::select! {
            got = fetching => got,
            never = pace::follow(app, self.settled, turns) => match never {},
            () = becomes_metered(), if !manual => anyhow::bail!("update_metered"),
        };
        let fetched = match got {
            Ok(fetched) => fetched,
            Err(e) if download::is_no_space(&e) => anyhow::bail!("update_space: {e:#}"),
            Err(e) => return Err(e.context("update_download")),
        };
        let bad = {
            let (update, file) = (update.clone(), file.to_owned());
            tokio::task::spawn_blocking(move || {
                let bytes = std::fs::read(file)?;
                anyhow::Ok(update.verify(&bytes).err())
            })
            .await?
            .context("update_download")?
        };
        if let Some(e) = bad {
            tokio::fs::remove_file(file).await.ok();
            // Partly from a leftover: more likely damaged here (a power cut) than a broken
            // release. Not counted against the release; the next look downloads it whole.
            if fetched == download::Fetched::Resumed {
                tracing::warn!(version = %update.version, error = %e, "resumed update package failed its signature check");
                anyhow::bail!("update_download: resumed package failed its check: {e}");
            }
            let count = rejected
                .filter(|r| r.signature == update.signature)
                .map_or(0, |r| r.count)
                .saturating_add(1);
            let note = Rejected {
                signature: update.signature.clone(),
                count,
            };
            if let Ok(json) = serde_json::to_vec(&note) {
                tokio::fs::write(&rejected_path, json).await.ok();
            }
            tracing::warn!(version = %update.version, count, error = %e, "update package failed its signature check");
            anyhow::bail!("update_corrupt: {e}");
        }
        tokio::fs::remove_file(&rejected_path).await.ok();
        Ok(())
    }

    /// The download's HTTP client: the system's proxy, and the same certificate rule as the
    /// feed (`dangerousAcceptInvalidCerts` is only ever on in a local test build; the release
    /// config is pinned off by `scripts/desktop-updater-config.test.mjs`).
    fn client(&self, app: &AppHandle) -> anyhow::Result<&reqwest::Client> {
        if let Some(client) = self.client.get() {
            return Ok(client);
        }
        let insecure_test_feed =
            updater_config(app, "dangerousAcceptInvalidCerts").unwrap_or(false);
        let client = reqwest::Client::builder()
            .user_agent(format!(
                "Tutio/{} (Windows updater)",
                app.package_info().version
            ))
            .connect_timeout(CONNECT_TIMEOUT)
            .read_timeout(READ_TIMEOUT)
            .https_only(true)
            .tls_danger_accept_invalid_certs(insecure_test_feed)
            .build()
            .context("update_download")?;
        Ok(self.client.get_or_init(|| client))
    }
}

impl Updater for DesktopUpdater {
    fn start<'a>(&'a self, app: &'a AppHandle) -> BoxFuture<'a, Option<String>> {
        Box::pin(self.restore(app))
    }

    fn restored<'a>(&'a self, _app: &'a AppHandle) -> BoxFuture<'a, Option<String>> {
        Box::pin(async move { self.staged().map(|s| s.update.version) })
    }

    fn prepare<'a>(
        &'a self,
        app: &'a AppHandle,
        manual: bool,
        progress: Progress<'a>,
    ) -> BoxFuture<'a, anyhow::Result<Option<String>>> {
        Box::pin(self.prepare_inner(app, manual, progress))
    }

    /// What really is ready: a package whose file is gone (cleaned up by hand, an antivirus)
    /// isn't offered any more, and one whose quiet installs kept failing waits for the person.
    fn staged<'a>(&'a self, app: &'a AppHandle) -> BoxFuture<'a, Option<Staged>> {
        Box::pin(async move {
            let Some(package) = self.staged() else {
                return Some(Staged::default());
            };
            // Only said, not forgotten: `lost` has to find it gone to fetch it again, and
            // Settings asks here every few seconds.
            if !tokio::fs::try_exists(&package.file).await.unwrap_or(false) {
                return Some(Staged::default());
            }
            let version = package.update.version;
            let attempt = updates_dir(app)
                .ok()
                .and_then(|dir| installs::read_attempt(&dir));
            let blocked = installs::gave_up(attempt.as_ref(), &version).then_some(Blocked::Retry);
            Some(Staged {
                ready: Some(version),
                blocked,
            })
        })
    }

    /// "Restart and update" in Settings: save and let go of everything, then install and reopen.
    fn apply<'a>(&'a self, app: &'a AppHandle) -> BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(async move {
            let package = self.staged().context("no_pending_update")?;
            // An installer started moments ago (Tutio closed and reopened at once) may still be
            // at work: a second one on top of it would race it.
            if installing(app, &package.update.version) {
                anyhow::bail!("update_installing");
            }
            tutio_shell::wind_down(app).await;
            let app_clone = app.clone();
            tauri::async_runtime::spawn_blocking(move || install(&app_clone, &package, true))
                .await
                .context("update_install_task")??;
            // Windows never gets here (the installer took over); elsewhere the new files are
            // in place and the app has to start again.
            app.restart();
        })
    }

    fn schedule(&self) -> Schedule {
        Schedule {
            first: FIRST_CHECK,
            retry: RETRY,
            held: HELD,
        }
    }

    fn after_close(&self) -> Option<AfterClose> {
        Some(AFTER_CLOSE)
    }

    /// An antivirus that takes the package once will take it again: fetched again only once.
    fn lost(&self, _app: &AppHandle) -> bool {
        let gone = self.staged().is_some_and(|p| !p.file.exists());
        if !gone {
            return false;
        }
        self.set_staged(None);
        tracing::warn!("the update that was ready is gone from the disk");
        self.lost.fetch_add(1, Ordering::SeqCst) < MAX_LOST
    }

    fn on_exit(&self, app: &AppHandle) -> bool {
        let Some(package) = self.staged() else {
            return false;
        };
        let version = &package.update.version;
        let Ok(dir) = updates_dir(app) else {
            return false;
        };
        let tried = installs::read_attempt(&dir);
        if installs::gave_up(tried.as_ref(), version) || installing(app, version) {
            tracing::info!(%version, "not installing the update by itself this time");
            return false;
        }
        tracing::info!(%version, "installing the update as Tutio closes");
        let Err(e) = install(app, &package, false) else {
            return false;
        };
        // Not fatal: tried again in a moment, and by the next run at its close.
        tracing::warn!(error = %format!("{e:#}"), "update did not install");
        let _ = std::fs::remove_file(dir.join(installs::REOPEN_FILE));
        true
    }

    fn open_after_install(&self, app: &AppHandle) {
        if let Ok(dir) = updates_dir(app) {
            ask_to_reopen(&dir);
        }
    }
}

/// What an earlier run left, looked at before the window opens (and before anything touches the
/// database). Registered after the single-instance plugin, so only one Tutio does this, and
/// after the updater's, which it uses.
pub fn launch_plugin() -> TauriPlugin<Wry> {
    tauri::plugin::Builder::new("tutio-launch")
        .setup(|app, _| {
            launch(app);
            Ok(())
        })
        .build()
}

fn launch(app: &AppHandle) {
    let Ok(dir) = updates_dir(app) else { return };
    // Every ordinary launch: nothing to look at.
    if !dir.exists() {
        return;
    }
    // Opened by the installer as it ends: whatever became of it, Tutio opens now.
    let by_installer = std::env::args().any(|arg| arg == installs::AFTER_UPDATE);
    let last = last_install(app, &dir);
    let attempt = installs::read_attempt(&dir);
    let package = waiting_package(app, &dir, last);
    let ready = package.as_ref().map(|p| p.update.version.as_str());
    let launches = match ready {
        Some(version) if attempt.as_ref().is_none_or(|a| a.version != version) => {
            installs::note_waiting(&dir)
        }
        _ => 0,
    };
    let plan = if by_installer {
        Launch::Open
    } else {
        installs::at_launch(last, attempt.as_ref(), ready, launches)
    };
    if plan == Launch::MakeRoom {
        tracing::info!("an update is installing: it opens Tutio when it is done");
        ask_to_reopen(&dir);
        // Unless it just ended, and nobody would.
        if attempt.is_some_and(|a| installing(app, &a.version)) {
            app.cleanup_before_exit();
            std::process::exit(0);
        }
    }
    let _ = std::fs::remove_file(dir.join(installs::REOPEN_FILE));
    if plan == Launch::Install
        && let Some(package) = package
    {
        tracing::info!(version = %package.update.version, ?last, "installing the update before Tutio opens");
        // Ends the process; the installer opens the new version.
        if let Err(e) = install(app, &package, true) {
            tracing::warn!(error = %format!("{e:#}"), "update did not install");
        }
    }
}

/// Checks the package again (the file could have changed on disk since) and starts the
/// installer. On Windows this ends the process.
fn install(app: &AppHandle, package: &Package, restart: bool) -> anyhow::Result<()> {
    // The process ends in there, and "Restart and update" leaves the window open until then.
    place::keep(app);
    let bytes = std::fs::read(&package.file).context("update_missing")?;
    if let Ok(dir) = updates_dir(app) {
        installs::note_attempt(&dir, &package.update.version, clock::now(), !restart);
    }
    package
        .update
        .clone()
        .restart_after_install(restart)
        .install(bytes)
        .context("update_install")
}

/// Tells the installer at work to open Tutio when it ends (`installer/hooks.nsh`).
fn ask_to_reopen(dir: &Path) {
    if let Err(e) = std::fs::write(dir.join(installs::REOPEN_FILE), b"") {
        tracing::warn!(error = %e, "Tutio won't open by itself after the update");
    }
}

/// The plugin's builder, for everything here. Its default lets go of the app's resources, the
/// single-instance lock among them, right before the installer starts: a Tutio opened in that
/// instant would run beside this one. The process ends at once anyway.
///
/// The extra argument comes last, after `/ARGS`, whose rest the installer hands to the Tutio it
/// opens (`restart_after_install`); without that it means nothing to it.
///
/// After an install that was cut short (`last`), this very version is an update too: to put right
/// what is only half of it.
fn builder(app: &AppHandle, last: Option<LastInstall>) -> UpdaterBuilder {
    let builder = app
        .updater_builder()
        .on_before_exit(|| {})
        .installer_arg(installs::AFTER_UPDATE);
    if last == Some(LastInstall::CutShort) {
        builder.version_comparator(|current, release| release.version >= current)
    } else {
        builder
    }
}

/// A value of the updater's part of `tauri.conf.json`.
fn updater_config<T: serde::de::DeserializeOwned>(app: &AppHandle, key: &str) -> Option<T> {
    let value = app.config().plugins.0.get("updater")?.get(key)?;
    serde_json::from_value(value.clone()).ok()
}

/// What the first feed that answers says; the last one's error when none does. Asked one by one
/// here and not all by the plugin, where a feed that answers with something else (a web page, a
/// site put up wrong) ends the look and the next one is never tried.
async fn first_answer<T, F>(feeds: Vec<Url>, ask: impl Fn(Url) -> F) -> anyhow::Result<T>
where
    F: Future<Output = anyhow::Result<T>>,
{
    let mut failed = anyhow::anyhow!("no feed to ask");
    for feed in feeds {
        match ask(feed.clone()).await {
            Ok(answer) => return Ok(answer),
            Err(e) => {
                tracing::debug!(%feed, error = %format!("{e:#}"), "the feed did not answer");
                failed = e;
            }
        }
    }
    Err(failed)
}

/// What became of the install an earlier run started (`None`: it started none).
fn last_install(app: &AppHandle, dir: &Path) -> Option<LastInstall> {
    let attempt = installs::read_attempt(dir)?;
    let info = app.package_info();
    let uninstaller = std::env::current_exe()
        .ok()
        .and_then(|exe| installs::uninstaller_version(exe.parent()?));
    Some(installs::last_install(
        &attempt,
        &info.version.to_string(),
        uninstaller.as_deref(),
        installs::installer_running(&std::env::temp_dir(), &info.name, &attempt.version),
        clock::now(),
    ))
}

/// The installer of `version` is at work right now.
fn installing(app: &AppHandle, version: &str) -> bool {
    let attempt = updates_dir(app)
        .ok()
        .and_then(|dir| installs::read_attempt(&dir));
    let running =
        installs::installer_running(&std::env::temp_dir(), &app.package_info().name, version);
    installs::installing(attempt.as_ref(), version, running, clock::now())
}

/// The package an earlier run left ready, if it is newer than this app (or this very version,
/// when its install was cut short). Its file is there, not checked yet.
fn waiting_package(app: &AppHandle, dir: &Path, last: Option<LastInstall>) -> Option<Package> {
    let raw = std::fs::read(dir.join(RELEASE_FILE)).ok()?;
    let raw = serde_json::from_slice::<serde_json::Value>(&raw).ok()?;
    // `None` once this app is as new as the release (installed by hand meanwhile).
    let update = builder(app, last)
        .build()
        .ok()?
        .restore_update(raw)
        .ok()??;
    let file = dir.join(package_name(&update.version));
    file.exists().then_some(Package { update, file })
}

/// Whether the package at `file` carries the release's signature (`None`: no file to read). On
/// a blocking thread: it reads and hashes tens of MB, maybe beside a film.
async fn checks_out(update: &Update, file: &Path) -> Option<bool> {
    let (update, file) = (update.clone(), file.to_owned());
    tokio::task::spawn_blocking(move || {
        let bytes = std::fs::read(file).ok()?;
        Some(update.verify(&bytes).is_ok())
    })
    .await
    .ok()?
}

/// Returns once the connection is a metered one.
async fn becomes_metered() {
    loop {
        tokio::time::sleep(METERED_EVERY).await;
        if metered().await {
            return;
        }
    }
}

fn updates_dir(app: &AppHandle) -> anyhow::Result<PathBuf> {
    Ok(app.path().app_cache_dir()?.join("updates"))
}

/// Windows counts the connection by the megabyte (marked metered, roaming, over its limit).
/// Unknown counts as not metered: a desktop on Ethernet says nothing.
async fn metered() -> bool {
    let asked = tokio::time::timeout(
        Duration::from_secs(5),
        tokio::task::spawn_blocking(|| connection_is_metered().unwrap_or(false)),
    )
    .await;
    matches!(asked, Ok(Ok(true)))
}

#[cfg(windows)]
fn connection_is_metered() -> windows::core::Result<bool> {
    use windows::Networking::Connectivity::{NetworkCostType, NetworkInformation};
    let cost = NetworkInformation::GetInternetConnectionProfile()?.GetConnectionCost()?;
    let kind = cost.NetworkCostType()?;
    Ok(kind == NetworkCostType::Fixed
        || kind == NetworkCostType::Variable
        || cost.Roaming()?
        || cost.OverDataLimit()?)
}

#[cfg(not(windows))]
fn connection_is_metered() -> anyhow::Result<bool> {
    Ok(false)
}

/// Windows has no connection at all. Only asked after a look failed: some networks work without
/// Windows knowing it.
async fn offline() -> bool {
    #[cfg(windows)]
    {
        use windows::Networking::Connectivity::NetworkInformation;
        let asked = tokio::time::timeout(
            Duration::from_secs(5),
            tokio::task::spawn_blocking(|| {
                NetworkInformation::GetInternetConnectionProfile().is_err()
            }),
        )
        .await;
        matches!(asked, Ok(Ok(true)))
    }
    #[cfg(not(windows))]
    false
}

/// Whether a held feed answer from `since` still stands for a background look at `now`.
fn keeps_held_answer(since: SystemTime, now: SystemTime, manual: bool) -> bool {
    !manual && now.duration_since(since).is_ok_and(|held| held < RECHECK)
}

/// The release with this signature failed its check too often to fetch it again by itself.
fn set_aside(rejected: Option<&Rejected>, signature: &str) -> bool {
    rejected.is_some_and(|r| r.signature == signature && r.count >= MAX_BAD_DOWNLOADS)
}

/// A disk as far as room goes: which volume (`None`: unknown) and its free bytes.
#[derive(Clone, Debug, Default, PartialEq)]
struct Disk {
    volume: Option<PathBuf>,
    free: Option<u64>,
}

fn disk(path: &Path) -> Disk {
    Disk {
        volume: volume_of(path),
        free: free_space(path),
    }
}

/// Whether the update fits: `left` more bytes of a `total`-byte package in the cache, then the
/// installer's copy of it in %TEMP% (usually the same disk), each with [`SPACE_MARGIN`] to
/// spare. An unknown free space doesn't stop it.
fn has_room(cache: &Disk, temp: &Disk, left: u64, total: u64) -> bool {
    let fits = |disk: &Disk, needed: u64| {
        disk.free
            .is_none_or(|free| free >= needed.saturating_add(SPACE_MARGIN))
    };
    let same_disk = cache.volume.is_some() && cache.volume == temp.volume;
    if same_disk {
        fits(cache, left.saturating_add(total))
    } else {
        fits(cache, left) && fits(temp, total)
    }
}

/// The volume (`c:\`, a mount point) holding `path`.
#[cfg(windows)]
fn volume_of(path: &Path) -> Option<PathBuf> {
    use windows::Win32::Storage::FileSystem::GetVolumePathNameW;
    use windows::core::HSTRING;
    // MAX_PATH and its NUL; a volume path that doesn't fit fails the call (an unknown volume).
    let mut buf = [0u16; 261];
    // SAFETY: a valid, NUL-terminated path and a buffer whose length is passed with it.
    unsafe { GetVolumePathNameW(&HSTRING::from(path.as_os_str()), &mut buf) }.ok()?;
    let len = buf.iter().position(|&c| c == 0)?;
    Some(PathBuf::from(
        String::from_utf16_lossy(&buf[..len]).to_lowercase(),
    ))
}

#[cfg(not(windows))]
fn volume_of(_path: &Path) -> Option<PathBuf> {
    None
}

/// Free bytes for this user on the disk holding `path`.
#[cfg(windows)]
fn free_space(path: &Path) -> Option<u64> {
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    use windows::core::HSTRING;
    let mut free = 0u64;
    // SAFETY: a valid, NUL-terminated path and a pointer to a local that outlives the call.
    unsafe {
        GetDiskFreeSpaceExW(
            &HSTRING::from(path.as_os_str()),
            Some(&mut free),
            None,
            None,
        )
    }
    .ok()?;
    Some(free)
}

#[cfg(not(windows))]
fn free_space(_path: &Path) -> Option<u64> {
    None
}

/// One file per version, so a package never passes for another release's.
fn package_name(version: &str) -> String {
    let safe: String = version
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' {
                c
            } else {
                '_'
            }
        })
        .collect();
    format!("tutio-{safe}.pkg")
}

async fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    let bytes = tokio::fs::read(path).await.ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// Written whole or not at all: a crash halfway leaves a `.part`, never a short file, and a
/// failed write (a full disk) leaves nothing.
async fn write_atomically(dir: &Path, file: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    tokio::fs::create_dir_all(dir).await?;
    let part = file.with_extension("part");
    let written = async {
        tokio::fs::write(&part, bytes).await?;
        tokio::fs::rename(&part, file).await
    }
    .await;
    if written.is_err() {
        tokio::fs::remove_file(&part).await.ok();
    }
    Ok(written?)
}

/// Packages of older releases (and leftovers) only take space; the release and attempt notes
/// stay.
async fn remove_other_packages(dir: &Path, keep: &Path) {
    let Ok(mut entries) = tokio::fs::read_dir(dir).await else {
        return;
    };
    while let Ok(Some(entry)) = entries.next_entry().await {
        let path = entry.path();
        let note = path.file_name().is_some_and(|n| {
            [
                RELEASE_FILE,
                REJECTED_FILE,
                installs::ATTEMPT_FILE,
                installs::WAITING_FILE,
            ]
            .iter()
            .any(|note| n == *note)
        });
        if path != keep && !note {
            tokio::fs::remove_file(path).await.ok();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("tutio-desk-upd-{name}-{}", std::process::id()))
    }

    #[test]
    fn package_names_are_per_version_and_safe() {
        assert_eq!(package_name("1.1026892.2026"), "tutio-1.1026892.2026.pkg");
        assert_eq!(package_name("1.2.3-beta/../x"), "tutio-1.2.3_beta_.._x.pkg");
    }

    #[tokio::test]
    async fn packages_are_written_whole_and_old_ones_removed() {
        let dir = temp("files");
        let old = dir.join(package_name("1.1.2026"));
        let new = dir.join(package_name("1.2.2026"));
        write_atomically(&dir, &old, b"old").await.unwrap();
        tokio::fs::write(dir.join("tutio-x.part"), b"half")
            .await
            .unwrap();
        write_atomically(&dir, &dir.join(RELEASE_FILE), b"{}")
            .await
            .unwrap();
        write_atomically(&dir, &new, b"new").await.unwrap();
        remove_other_packages(&dir, &new).await;
        let mut left: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        assert_eq!(
            left,
            vec![RELEASE_FILE.to_owned(), package_name("1.2.2026")]
        );
        assert_eq!(std::fs::read(&new).unwrap(), b"new");
        std::fs::remove_dir_all(dir).ok();
    }

    #[tokio::test]
    async fn a_failed_write_leaves_no_part() {
        let dir = temp("failed-write");
        // The target is a folder: the rename fails after the part was written.
        let target = dir.join(package_name("1.2.2026"));
        std::fs::create_dir_all(target.join("in-the-way")).unwrap();
        assert!(write_atomically(&dir, &target, b"new").await.is_err());
        assert!(!target.with_extension("part").exists());
        std::fs::remove_dir_all(dir).ok();
    }

    #[tokio::test]
    async fn the_next_feed_is_asked_when_one_does_not_answer() {
        let feeds = |names: &[&str]| -> Vec<Url> {
            let url = |n: &&str| format!("https://{n}.test/latest.json").parse().unwrap();
            names.iter().map(url).collect()
        };
        let asked = Mutex::new(Vec::new());
        let ask = |feed: Url| {
            let host = feed.host_str().unwrap().to_owned();
            asked.lock().unwrap().push(host.clone());
            async move {
                match host.as_str() {
                    "page.test" => Err(anyhow::anyhow!("not a feed")),
                    "down.test" => Err(anyhow::anyhow!("no connection")),
                    _ => Ok(host),
                }
            }
        };
        let got = first_answer(feeds(&["page", "good", "spare"]), ask).await;
        assert_eq!(got.unwrap(), "good.test");
        assert_eq!(*asked.lock().unwrap(), ["page.test", "good.test"]);
        let got = first_answer(feeds(&["page", "down"]), ask).await;
        assert_eq!(got.unwrap_err().to_string(), "no connection");
        assert!(first_answer(vec![], ask).await.is_err());
    }

    #[test]
    fn a_held_feed_answer_expires_from_the_first_hold() {
        let first = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        assert!(keeps_held_answer(
            first,
            first + Duration::from_secs(60),
            false
        ));
        assert!(keeps_held_answer(
            first,
            first + RECHECK - Duration::from_secs(1),
            false
        ));
        // Held for hours: the feed is asked again (a newer release may be out).
        assert!(!keeps_held_answer(first, first + RECHECK, false));
        // The person's own check always asks the feed.
        assert!(!keeps_held_answer(
            first,
            first + Duration::from_secs(60),
            true
        ));
        // A clock put back ends it.
        assert!(!keeps_held_answer(
            first,
            first - Duration::from_secs(60),
            false
        ));
    }

    #[test]
    fn a_release_that_keeps_failing_its_signature_is_set_aside() {
        let bad = |count| Rejected {
            signature: "sig-a".into(),
            count,
        };
        assert!(!set_aside(None, "sig-a"));
        assert!(!set_aside(Some(&bad(1)), "sig-a"));
        assert!(set_aside(Some(&bad(MAX_BAD_DOWNLOADS)), "sig-a"));
        // A rebuilt release (another signature) gets its own chances.
        assert!(!set_aside(Some(&bad(MAX_BAD_DOWNLOADS)), "sig-b"));
    }

    #[test]
    fn room_counts_the_package_its_installer_copy_and_a_margin() {
        let mb = 1024 * 1024;
        let on = |volume: &str, free: u64| Disk {
            volume: Some(PathBuf::from(volume)),
            free: Some(free),
        };
        let unknown = Disk::default();
        assert!(
            has_room(&unknown, &unknown, 40 * mb, 40 * mb),
            "unknown free space doesn't stop it"
        );
        // One disk (the usual C:): the package and the installer's copy of it.
        let c = |free| on("c:\\", free);
        let enough = 80 * mb + SPACE_MARGIN;
        assert!(has_room(&c(enough), &c(enough), 40 * mb, 40 * mb));
        assert!(!has_room(&c(enough - 1), &c(enough - 1), 40 * mb, 40 * mb));
        // Most of it already downloaded: less is needed.
        let less = 41 * mb + SPACE_MARGIN;
        assert!(has_room(&c(less), &c(less), mb, 40 * mb));
        // %TEMP% on another disk: each needs only its own share.
        let d = |free| on("d:\\", free);
        let share = 40 * mb + SPACE_MARGIN;
        assert!(has_room(&c(share), &d(share), 40 * mb, 40 * mb));
        assert!(!has_room(&c(share), &d(share - 1), 40 * mb, 40 * mb));
        assert!(has_room(&c(u64::MAX), &c(u64::MAX), u64::MAX, u64::MAX));
    }

    #[cfg(windows)]
    #[test]
    fn windows_says_how_much_room_the_disk_has() {
        assert!(free_space(&std::env::temp_dir()).is_some_and(|free| free > 0));
        let volume = volume_of(&std::env::temp_dir()).unwrap();
        assert!(
            volume.to_string_lossy().ends_with('\\'),
            "{}",
            volume.display()
        );
        let missing = std::env::temp_dir().join("tutio-no-such-file");
        assert_eq!(volume_of(&missing), Some(volume));
        assert_eq!(free_space(Path::new(r"Q:\no\such\disk")), None);
    }

    /// WinRT answers from a plain thread (no COM set up by hand); offline is an error, not a
    /// crash.
    #[cfg(windows)]
    #[test]
    fn windows_says_whether_the_connection_is_metered() {
        match connection_is_metered() {
            Ok(metered) => println!("metered: {metered}"),
            Err(e) => println!("no connection profile: {e}"),
        }
    }
}
