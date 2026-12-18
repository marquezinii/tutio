//! Signed self-updates (minisign) from the release feed, through tauri-plugin-updater, without
//! a word to the person: the background loop (`tutio_shell::update`) finds a newer build, this
//! downloads and verifies it and keeps it on disk, and it installs when Tutio closes. The
//! installer runs quietly (`installMode: quiet`, per-user install: no UAC) and does not reopen
//! the app; next time Tutio opens, it is the new version.
//!
//! What is kept in `<cache>/updates`:
//! - `tutio-<version>.pkg`: the package, written whole (`.part` then renamed).
//! - `release.json`: the feed entry it came from (signature included), so the next run can
//!   install it on close even if it never reaches the feed (offline, closed within a minute).
//! - `attempt.json`: written right before the installer starts; still there on the next run
//!   with the old version means the install didn't go through.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use anyhow::Context;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};
use tauri_plugin_updater::{Update, UpdaterExt};
use tutio_shell::BoxFuture;
use tutio_shell::update::{Progress, Updater};

/// Asking the feed is small: a dead connection should fail fast and retry later.
const CHECK_TIMEOUT: Duration = Duration::from_secs(30);
/// No overall limit on the download (a slow line takes as long as it takes), but a connection
/// that stops sending fails instead of hanging.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const READ_TIMEOUT: Duration = Duration::from_secs(60);

const RELEASE_FILE: &str = "release.json";
const ATTEMPT_FILE: &str = "attempt.json";

/// A verified package on disk and the release it belongs to (its signature, for the second
/// check right before installing).
#[derive(Clone)]
struct Staged {
    update: Update,
    file: PathBuf,
}

#[derive(Serialize, Deserialize, Debug, PartialEq)]
struct Attempt {
    version: String,
    count: u32,
}

#[derive(Default)]
pub struct DesktopUpdater {
    staged: Mutex<Option<Staged>>,
}

impl DesktopUpdater {
    fn staged(&self) -> Option<Staged> {
        self.staged.lock().unwrap().clone()
    }

    /// At launch: what the last run left. A package from a release newer than this app,
    /// still checking out, is ready to install on close again, without waiting for the feed.
    async fn restore(&self, app: &AppHandle) -> Option<String> {
        let dir = updates_dir(app).ok()?;
        let current = app.package_info().version.to_string();
        let mut problem = None;
        if let Some(attempt) = read_json::<Attempt>(&dir.join(ATTEMPT_FILE)).await {
            if attempt.version == current {
                // It went through: this is the new version.
                tokio::fs::remove_dir_all(&dir).await.ok();
                return None;
            }
            tracing::warn!(version = %attempt.version, count = attempt.count, "last update did not install");
            problem = Some("update_install_failed".to_owned());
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
        *self.staged.lock().unwrap() = Some(Staged { update, file });
        problem
    }

    async fn prepare_inner(
        &self,
        app: &AppHandle,
        progress: Progress<'_>,
    ) -> anyhow::Result<Option<String>> {
        let dir = updates_dir(app)?;
        let found = app
            .updater_builder()
            .timeout(CHECK_TIMEOUT)
            .configure_client(|c| {
                c.connect_timeout(CONNECT_TIMEOUT)
                    .read_timeout(READ_TIMEOUT)
            })
            .build()?
            .check()
            .await
            .context("update_check")?;
        let Some(mut update) = found else {
            // Up to date: whatever an earlier version left to install is spent.
            *self.staged.lock().unwrap() = None;
            tokio::fs::remove_dir_all(&dir).await.ok();
            return Ok(None);
        };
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
            update.timeout = None; // the check's limit; the download only has the read one
            let mut downloaded = 0u64;
            let bytes = update
                .download(
                    |chunk, total| {
                        downloaded += chunk as u64;
                        progress(downloaded, total);
                    },
                    || {},
                )
                .await
                .context("update_download")?; // also fails on a bad signature
            write_atomically(&dir, &file, &bytes).await?;
        }
        let release = serde_json::to_vec(&update.raw_json)?;
        write_atomically(&dir, &dir.join(RELEASE_FILE), &release).await?;
        remove_other_packages(&dir, &file).await;
        *self.staged.lock().unwrap() = Some(Staged { update, file });
        Ok(Some(version))
    }

    /// Checks the package again (the file could have changed on disk since) and starts the
    /// installer. On Windows this ends the process.
    fn install(&self, app: &AppHandle, restart: bool) -> anyhow::Result<()> {
        let staged = self.staged().context("no_pending_update")?;
        let bytes = std::fs::read(&staged.file).context("update_missing")?;
        if let Ok(dir) = updates_dir(app) {
            note_attempt(&dir, &staged.update.version);
        }
        staged
            .update
            .restart_after_install(restart)
            .install(bytes)
            .context("update_install")?;
        // Only reached where installing doesn't end the process (not Windows): it is done.
        *self.staged.lock().unwrap() = None;
        Ok(())
    }
}

impl Updater for DesktopUpdater {
    fn start<'a>(&'a self, app: &'a AppHandle) -> BoxFuture<'a, Option<String>> {
        Box::pin(self.restore(app))
    }

    fn restored<'a>(&'a self, _app: &'a AppHandle) -> BoxFuture<'a, Option<String>> {
        Box::pin(async move { self.staged().map(|s| s.update.version.clone()) })
    }

    fn prepare<'a>(
        &'a self,
        app: &'a AppHandle,
        _manual: bool,
        progress: Progress<'a>,
    ) -> BoxFuture<'a, anyhow::Result<Option<String>>> {
        Box::pin(self.prepare_inner(app, progress))
    }

    /// "Restart and update" in Settings: save and let go of everything, then install and reopen.
    fn apply<'a>(&'a self, app: &'a AppHandle) -> BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(async move {
            tutio_shell::wind_down(app).await;
            self.install(app, true)?;
            // Windows never gets here (the installer took over); elsewhere the new files are
            // in place and the app has to start again.
            app.restart();
        })
    }

    fn on_exit(&self, app: &AppHandle) {
        if self.staged().is_none() {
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
fn note_attempt(dir: &Path, version: &str) {
    let path = dir.join(ATTEMPT_FILE);
    let count = std::fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice::<Attempt>(&b).ok())
        .filter(|a| a.version == version)
        .map_or(0, |a| a.count);
    let attempt = Attempt {
        version: version.to_owned(),
        count: count + 1,
    };
    if let Ok(json) = serde_json::to_vec(&attempt) {
        let _ = std::fs::write(path, json);
    }
}

/// Written whole or not at all: a crash halfway leaves a `.part`, never a short file.
async fn write_atomically(dir: &Path, file: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    tokio::fs::create_dir_all(dir).await?;
    let part = file.with_extension("part");
    tokio::fs::write(&part, bytes).await?;
    tokio::fs::rename(&part, file).await?;
    Ok(())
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
            .is_some_and(|n| n == RELEASE_FILE || n == ATTEMPT_FILE);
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
    async fn attempts_count_per_version() {
        let dir = temp("attempts");
        std::fs::create_dir_all(&dir).unwrap();
        note_attempt(&dir, "1.2.2026");
        note_attempt(&dir, "1.2.2026");
        let a: Attempt = read_json(&dir.join(ATTEMPT_FILE)).await.unwrap();
        assert_eq!(
            a,
            Attempt {
                version: "1.2.2026".into(),
                count: 2
            }
        );
        note_attempt(&dir, "1.3.2026");
        let a: Attempt = read_json(&dir.join(ATTEMPT_FILE)).await.unwrap();
        assert_eq!(a.count, 1);
        std::fs::remove_dir_all(dir).ok();
    }
}
