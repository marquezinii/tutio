//! Signed self-updates (minisign) from the release feed, through tauri-plugin-updater, without
//! a word to the person: the background loop (`tutio_shell::update`) finds a newer build, this
//! downloads and verifies it and keeps it on disk, and it installs when Tutio closes. The
//! installer runs quietly (`installMode: quiet` = NSIS `/S /UPDATE`, per-user install: no UAC,
//! no window, shortcuts left as they are) and does not reopen the app; next time Tutio opens, it
//! is the new version. `scripts/desktop-updater-config.test.mjs` keeps the config that way.
//!
//! The download waits while a video plays (it would compete with the stream), on a metered
//! connection (a phone's hotspot) and when the disk has no room for it, unless the person
//! pressed "Check for updates" (the disk still has to have room). A download cut short
//! continues where it stopped (`download.rs`).
//!
//! What is kept in `<cache>/updates`:
//! - `tutio-<version>.pkg`: the package, checked against the release's signature (a half
//!   download sits beside it as `.part`, with the signature it belongs to in `.part.sig`).
//! - `release.json`: the feed entry it came from (signature included), so the next run can
//!   install it on close even if it never reaches the feed (offline, closed within a minute).
//! - `attempt.json`: written right before the installer starts; still there on the next run
//!   with an older version means the install didn't go through. After [`MAX_ATTEMPTS`] of the
//!   same version Tutio stops trying by itself (Settings offers "Restart and update").
//! - `rejected.json`: a release whose package failed its signature check, and how often. After
//!   [`MAX_BAD_DOWNLOADS`] it isn't downloaded again by itself: the release is broken (or not
//!   ours), and the next one is awaited.
//!
//! The plugin writes each installer it runs to `%TEMP%\<app>-<version>-updater-*` and never
//! removes it (the process exits right after starting it); the next launch sweeps them.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::OnceLock;
use std::time::{Duration, SystemTime};

use anyhow::Context;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};
use tauri_plugin_updater::{Update, UpdaterExt};
use tutio_shell::BoxFuture;
use tutio_shell::update::{Progress, RECHECK, Staged, Updater};

use crate::download;

/// Asking the feed is small: a dead connection should fail fast and retry later.
const CHECK_TIMEOUT: Duration = Duration::from_secs(30);
/// No overall limit on the download (a slow line takes as long as it takes), but a connection
/// that stops sending fails instead of hanging.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const READ_TIMEOUT: Duration = Duration::from_secs(60);

const RELEASE_FILE: &str = "release.json";
const ATTEMPT_FILE: &str = "attempt.json";
const REJECTED_FILE: &str = "rejected.json";

/// Downloads of one release that failed the signature check before Tutio stops fetching it by
/// itself (40 MB at every retry otherwise).
const MAX_BAD_DOWNLOADS: u32 = 2;
/// Free space kept on a disk beyond what the update puts there (the installer unpacks and
/// replaces the installed files; Windows needs room too).
const SPACE_MARGIN: u64 = 128 * 1024 * 1024;

/// Quiet installs of one version that didn't go through before Tutio stops starting the
/// installer by itself at every close (an antivirus or a locked file that keeps it failing).
const MAX_ATTEMPTS: u32 = 3;
/// An install started this recently may still be running: Tutio was closed and opened again
/// at once. Not a failure yet, and no second installer on top of it.
const INSTALL_GRACE_SECS: i64 = 180;
/// The plugin's installer copies in %TEMP% are swept once this old (one may still be running).
const TEMP_MIN_AGE: Duration = Duration::from_secs(10 * 60);

/// A verified package on disk and the release it belongs to (its signature, for the second
/// check right before installing).
#[derive(Clone)]
struct Package {
    update: Update,
    file: PathBuf,
}

#[derive(Serialize, Deserialize, Debug, PartialEq)]
struct Attempt {
    version: String,
    count: u32,
    /// Unix seconds of the last start (0 in notes from older builds).
    #[serde(default)]
    at: i64,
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

/// What became of the install an earlier run started.
#[derive(Debug, PartialEq)]
enum LastInstall {
    /// This is that version, or a newer one installed some other way since.
    Done,
    /// Started moments ago: the installer may still be at work.
    Running,
    Failed,
}

#[derive(Default)]
pub struct DesktopUpdater {
    staged: Mutex<Option<Package>>,
    /// The feed's answer while its download waits (a video, a metered connection): the looks
    /// every few minutes until it may go ahead don't ask the feed again (tutio.online counts
    /// feed requests as a rough number of installed copies).
    held: Mutex<Option<Held>>,
    client: OnceLock<reqwest::Client>,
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
            sweep_installer_copies(&temp, &name, TEMP_MIN_AGE, SystemTime::now())
        })
        .await
        .unwrap_or(0);
        if swept > 0 {
            tracing::info!(swept, "removed installer copies left by earlier updates");
        }
        let dir = updates_dir(app).ok()?;
        let current = app.package_info().version.to_string();
        let mut problem = None;
        if let Some(attempt) = read_json::<Attempt>(&dir.join(ATTEMPT_FILE)).await {
            match last_install(&attempt, &current, now()) {
                LastInstall::Done => {
                    tokio::fs::remove_dir_all(&dir).await.ok();
                    return None;
                }
                LastInstall::Running => {
                    tracing::info!(version = %attempt.version, "an update may still be installing");
                }
                LastInstall::Failed => {
                    tracing::warn!(version = %attempt.version, count = attempt.count, "last update did not install");
                    problem = Some("update_install_failed".to_owned());
                }
            }
        }
        let raw = read_json::<serde_json::Value>(&dir.join(RELEASE_FILE)).await?;
        // `None` once this app is as new as the release (installed by hand meanwhile).
        let update = app.updater().ok()?.restore_update(raw).ok()??;
        let file = dir.join(package_name(&update.version));
        let bytes = tokio::fs::read(&file).await.ok()?;
        if update.verify(&bytes).is_err() {
            tokio::fs::remove_file(&file).await.ok();
            return problem;
        }
        self.set_staged(Some(Package { update, file }));
        problem
    }

    /// Asks the feed for a build newer than this one.
    async fn ask_feed(&self, app: &AppHandle) -> anyhow::Result<Option<Update>> {
        app.updater_builder()
            .timeout(CHECK_TIMEOUT)
            .configure_client(|c| {
                c.connect_timeout(CONNECT_TIMEOUT)
                    .read_timeout(READ_TIMEOUT)
            })
            .build()?
            .check()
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
            None => self.ask_feed(app).await?,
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
        let reused = match tokio::fs::read(&file).await {
            Ok(bytes) => update.verify(&bytes).is_ok(),
            Err(_) => false,
        };
        if !reused {
            // Tens of MB nobody asked for: not in the middle of a film (the stream needs the
            // line) and not on a metered connection. The person's own check goes ahead.
            let wait = if manual {
                None
            } else if watching(app).await {
                Some("update_watching")
            } else if metered().await {
                Some("update_metered")
            } else {
                None
            };
            if let Some(why) = wait {
                *self.held.lock().unwrap() = Some(Held { update, since });
                anyhow::bail!(why);
            }
            self.download(app, &dir, &file, &update, manual, progress)
                .await?;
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

    /// Downloads the package to `file` (continuing a download cut short) and checks it against
    /// the release's signature. A release whose package keeps failing that check is set aside.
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
        let got = download::fetch(
            self.client(app)?,
            update.download_url.as_str(),
            file,
            &update.signature,
            room,
            progress,
        )
        .await;
        let fetched = match got {
            Ok(fetched) => fetched,
            Err(e) if download::is_no_space(&e) => anyhow::bail!("update_space: {e:#}"),
            Err(e) => return Err(e.context("update_download")),
        };
        let bytes = tokio::fs::read(file).await.context("update_download")?;
        if let Err(e) = update.verify(&bytes) {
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
        let insecure_test_feed = app
            .config()
            .plugins
            .0
            .get("updater")
            .and_then(|u| u.get("dangerousAcceptInvalidCerts"))
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);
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

    /// Checks the package again (the file could have changed on disk since) and starts the
    /// installer. On Windows this ends the process.
    fn install(&self, app: &AppHandle, restart: bool) -> anyhow::Result<()> {
        let staged = self.staged().context("no_pending_update")?;
        let bytes = std::fs::read(&staged.file).context("update_missing")?;
        if let Ok(dir) = updates_dir(app) {
            note_attempt(&dir, &staged.update.version, now());
        }
        staged
            .update
            .restart_after_install(restart)
            .install(bytes)
            .context("update_install")?;
        // Only reached where installing doesn't end the process (not Windows): it is done.
        self.set_staged(None);
        Ok(())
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
            if !tokio::fs::try_exists(&package.file).await.unwrap_or(false) {
                self.set_staged(None);
                return Some(Staged::default());
            }
            let version = package.update.version;
            let attempt = match updates_dir(app) {
                Ok(dir) => read_json::<Attempt>(&dir.join(ATTEMPT_FILE)).await,
                Err(_) => None,
            };
            let blocked = gave_up(attempt.as_ref(), &version).then(|| "retry".to_owned());
            Some(Staged {
                ready: Some(version),
                blocked,
            })
        })
    }

    /// "Restart and update" in Settings: save and let go of everything, then install and reopen.
    fn apply<'a>(&'a self, app: &'a AppHandle) -> BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(async move {
            // An installer started moments ago (Tutio closed and reopened at once) may still be
            // at work: a second one on top of it would race it.
            if let Some(package) = self.staged()
                && read_attempt(app).is_some_and(|a| {
                    a.version == package.update.version && started_recently(&a, now())
                })
            {
                anyhow::bail!("update_installing");
            }
            tutio_shell::wind_down(app).await;
            self.install(app, true)?;
            // Windows never gets here (the installer took over); elsewhere the new files are
            // in place and the app has to start again.
            app.restart();
        })
    }

    fn on_exit(&self, app: &AppHandle) {
        let Some(package) = self.staged() else {
            return;
        };
        let attempt = read_attempt(app);
        if !installs_on_exit(attempt.as_ref(), &package.update.version, now()) {
            tracing::info!(version = %package.update.version, "not installing the update by itself this time");
            return;
        }
        tracing::info!("installing the update as Tutio closes");
        if let Err(e) = self.install(app, false) {
            // Not fatal: the next run finds the package again and retries at its exit.
            tracing::warn!(error = %format!("{e:#}"), "update did not install");
        }
    }
}

fn updates_dir(app: &AppHandle) -> anyhow::Result<PathBuf> {
    Ok(app.path().app_cache_dir()?.join("updates"))
}

/// The note of the last install started (synchronous: also read as the process ends).
fn read_attempt(app: &AppHandle) -> Option<Attempt> {
    let bytes = std::fs::read(updates_dir(app).ok()?.join(ATTEMPT_FILE)).ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// A video is open (playing or paused) or a torrent feeds it.
async fn watching(app: &AppHandle) -> bool {
    let Some(state) = app.try_state::<tutio_shell::state::AppState>() else {
        return false;
    };
    if state.active_torrent.lock().unwrap().is_some() {
        return true;
    }
    let player = state.player.lock().unwrap().clone();
    let Some(player) = player else {
        return false;
    };
    // libmpv answers synchronously: on a blocking thread, so a busy player only delays this
    // look, never one of the runtime's workers.
    let asked = tokio::task::spawn_blocking(move || {
        tauri::async_runtime::block_on(player.get("idle-active"))
    });
    match tokio::time::timeout(Duration::from_secs(2), asked).await {
        Ok(Ok(Ok(Some(idle)))) => idle == "no",
        // A player too busy to answer is most likely opening or playing a stream.
        Err(_) => true,
        _ => false,
    }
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

/// What became of `attempt`, for this app at version `current`.
fn last_install(attempt: &Attempt, current: &str, now: i64) -> LastInstall {
    let done = match (
        semver::Version::parse(&attempt.version),
        semver::Version::parse(current),
    ) {
        (Ok(tried), Ok(running)) => running >= tried,
        // A note nobody can read is no failure to report.
        (Err(_), _) => true,
        (Ok(_), Err(_)) => attempt.version == current,
    };
    if done {
        LastInstall::Done
    } else if started_recently(attempt, now) {
        LastInstall::Running
    } else {
        LastInstall::Failed
    }
}

fn started_recently(attempt: &Attempt, now: i64) -> bool {
    (0..INSTALL_GRACE_SECS).contains(&now.saturating_sub(attempt.at))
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

/// Quiet installs of `version` kept failing: it waits for the person's "Restart and update".
fn gave_up(attempt: Option<&Attempt>, version: &str) -> bool {
    attempt.is_some_and(|a| a.version == version && a.count >= MAX_ATTEMPTS)
}

/// Whether the ready `version` installs by itself as Tutio closes.
fn installs_on_exit(attempt: Option<&Attempt>, version: &str, now: i64) -> bool {
    let same = attempt.filter(|a| a.version == version);
    !gave_up(same, version) && !same.is_some_and(|a| started_recently(a, now))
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

/// Counts installs started for `version` (synchronous: the process may end right after).
fn note_attempt(dir: &Path, version: &str, now: i64) {
    let path = dir.join(ATTEMPT_FILE);
    let count = std::fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice::<Attempt>(&b).ok())
        .filter(|a| a.version == version)
        .map_or(0, |a| a.count);
    let attempt = Attempt {
        version: version.to_owned(),
        count: count.saturating_add(1),
        at: now,
    };
    if let Ok(json) = serde_json::to_vec(&attempt) {
        let _ = std::fs::create_dir_all(dir);
        let _ = std::fs::write(path, json);
    }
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
        let note = path
            .file_name()
            .is_some_and(|n| n == RELEASE_FILE || n == ATTEMPT_FILE || n == REJECTED_FILE);
        if path != keep && !note {
            tokio::fs::remove_file(path).await.ok();
        }
    }
}

/// Removes the installer copies tauri-plugin-updater leaves in `temp`
/// (`<app>-<version>-updater-<random>`, about 45 MB each), once older than `min_age`. Only
/// folders named exactly so: nothing else in %TEMP% is touched. Returns how many went.
fn sweep_installer_copies(temp: &Path, app: &str, min_age: Duration, now: SystemTime) -> usize {
    let Ok(entries) = std::fs::read_dir(temp) else {
        return 0;
    };
    let prefix = format!("{app}-");
    let mut swept = 0;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        let ours = name
            .strip_prefix(&prefix)
            .and_then(|rest| rest.rsplit_once("-updater-"))
            .is_some_and(|(version, _)| semver::Version::parse(version).is_ok());
        if !ours {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        // Not through a link, and not one an installer may still be running from.
        if !meta.is_dir() || meta.file_type().is_symlink() {
            continue;
        }
        let old_enough = meta
            .modified()
            .ok()
            .and_then(|m| now.duration_since(m).ok())
            .is_some_and(|age| age >= min_age);
        if old_enough && std::fs::remove_dir_all(entry.path()).is_ok() {
            swept += 1;
        }
    }
    swept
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

    fn temp(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("tutio-desk-upd-{name}-{}", std::process::id()))
    }

    fn attempt(version: &str, count: u32, at: i64) -> Attempt {
        Attempt {
            version: version.into(),
            count,
            at,
        }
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

    #[test]
    fn attempts_count_per_version_and_note_when() {
        let dir = temp("attempts");
        note_attempt(&dir, "1.2.2026", 100);
        note_attempt(&dir, "1.2.2026", 200);
        let a: Attempt =
            serde_json::from_slice(&std::fs::read(dir.join(ATTEMPT_FILE)).unwrap()).unwrap();
        assert_eq!(a, attempt("1.2.2026", 2, 200));
        note_attempt(&dir, "1.3.2026", 300);
        let a: Attempt =
            serde_json::from_slice(&std::fs::read(dir.join(ATTEMPT_FILE)).unwrap()).unwrap();
        assert_eq!(a, attempt("1.3.2026", 1, 300));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn notes_from_older_builds_still_read() {
        let a: Attempt = serde_json::from_str(r#"{"version":"1.2.2026","count":1}"#).unwrap();
        assert_eq!(a, attempt("1.2.2026", 1, 0));
    }

    #[test]
    fn the_last_install_went_through_when_this_build_is_as_new_or_newer() {
        let now = 1_000_000;
        let tried = attempt("1.200.2026", 1, now - 3600);
        assert_eq!(last_install(&tried, "1.200.2026", now), LastInstall::Done);
        // Installed by hand from tutio.online meanwhile: no "didn't install" for that.
        assert_eq!(last_install(&tried, "1.250.2026", now), LastInstall::Done);
        assert_eq!(last_install(&tried, "1.100.2026", now), LastInstall::Failed);
        // Builds compare as numbers, not as text.
        let tried = attempt("1.99.2026", 1, now - 3600);
        assert_eq!(last_install(&tried, "1.100.2026", now), LastInstall::Done);
        // A note nobody can read is no failure.
        let junk = attempt("not a version", 1, now - 3600);
        assert_eq!(last_install(&junk, "1.100.2026", now), LastInstall::Done);
    }

    #[test]
    fn an_install_started_moments_ago_may_still_be_running() {
        let now = 1_000_000;
        let tried = attempt("1.200.2026", 1, now - 30);
        assert_eq!(
            last_install(&tried, "1.100.2026", now),
            LastInstall::Running
        );
        let tried = attempt("1.200.2026", 1, now - INSTALL_GRACE_SECS);
        assert_eq!(last_install(&tried, "1.100.2026", now), LastInstall::Failed);
        // A damaged note can't overflow the arithmetic.
        let tried = attempt("1.200.2026", 1, i64::MIN);
        assert_eq!(last_install(&tried, "1.100.2026", now), LastInstall::Failed);
        // A clock put back doesn't make an old attempt look fresh.
        let tried = attempt("1.200.2026", 1, now + 3600);
        assert_eq!(last_install(&tried, "1.100.2026", now), LastInstall::Failed);
    }

    #[test]
    fn quiet_installs_stop_after_a_few_failures_of_the_same_version() {
        let now = 1_000_000;
        let v = "1.200.2026";
        assert!(installs_on_exit(None, v, now));
        assert!(installs_on_exit(Some(&attempt(v, 1, now - 3600)), v, now));
        assert!(installs_on_exit(
            Some(&attempt(v, MAX_ATTEMPTS - 1, now - 3600)),
            v,
            now
        ));
        assert!(!installs_on_exit(
            Some(&attempt(v, MAX_ATTEMPTS, now - 3600)),
            v,
            now
        ));
        assert!(gave_up(Some(&attempt(v, MAX_ATTEMPTS, 0)), v));
        // A newer release starts its own count.
        let newer = "1.300.2026";
        assert!(installs_on_exit(
            Some(&attempt(v, MAX_ATTEMPTS, now - 3600)),
            newer,
            now
        ));
        assert!(!gave_up(Some(&attempt(v, MAX_ATTEMPTS, 0)), newer));
        // No second installer on top of one that may still be running.
        assert!(!installs_on_exit(Some(&attempt(v, 1, now - 10)), v, now));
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

    #[test]
    fn only_the_plugins_old_installer_copies_are_swept() {
        let root = temp("sweep");
        let ours = root.join("Tutio-1.200.2026-updater-AbC123");
        let fresh = root.join("Tutio-1.201.2026-updater-XyZ789");
        let others = [
            root.join("Tutio-notes"),
            root.join("Other-1.0.0-updater-abc"),
            root.join("Tutio-x.y-updater-abc"),
            root.join("tutio-desk-upd-sweep"),
        ];
        std::fs::create_dir_all(&ours).unwrap();
        std::fs::write(ours.join("Tutio-1.200.2026-installer.exe"), b"MZ").unwrap();
        for dir in &others {
            std::fs::create_dir_all(dir).unwrap();
        }
        // A file with the right name is not a folder the plugin made.
        std::fs::write(root.join("Tutio-1.0.0-updater-file"), b"x").unwrap();
        let later = SystemTime::now() + Duration::from_secs(3600);
        std::fs::create_dir_all(&fresh).unwrap();

        // Everything here is new: nothing is old enough yet.
        assert_eq!(
            sweep_installer_copies(&root, "Tutio", TEMP_MIN_AGE, SystemTime::now()),
            0
        );
        assert!(ours.exists() && fresh.exists());

        assert_eq!(
            sweep_installer_copies(&root, "Tutio", TEMP_MIN_AGE, later),
            2
        );
        assert!(!ours.exists() && !fresh.exists());
        for dir in &others {
            assert!(dir.exists(), "{} was removed", dir.display());
        }
        assert!(root.join("Tutio-1.0.0-updater-file").exists());
        std::fs::remove_dir_all(root).ok();
    }
}
