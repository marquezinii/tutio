//! Signed self-updates (minisign) from the release feed, through tauri-plugin-updater, without
//! a word to the person: the background loop (`tutio_shell::update`) finds a newer build, this
//! downloads and verifies it and keeps it on disk, and it installs when Tutio closes. The
//! installer runs quietly (`installMode: quiet`, per-user install: no UAC) and does not reopen
//! the app; next time Tutio opens, it is the new version.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use anyhow::Context;
use tauri::{AppHandle, Manager};
use tauri_plugin_updater::{Update, UpdaterExt};
use tutio_shell::BoxFuture;
use tutio_shell::update::{Progress, Updater};

/// Asking the feed is small: a dead connection should fail fast and retry later.
const CHECK_TIMEOUT: Duration = Duration::from_secs(30);
/// The installer is tens of MB: a slow line gets a long while, a stalled one doesn't hang.
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(20 * 60);

/// A verified package on disk and the release it belongs to (its signature, for the second
/// check right before installing).
#[derive(Clone)]
struct Staged {
    update: Update,
    file: PathBuf,
}

#[derive(Default)]
pub struct DesktopUpdater {
    staged: Mutex<Option<Staged>>,
}

impl DesktopUpdater {
    fn staged(&self) -> Option<Staged> {
        self.staged.lock().unwrap().clone()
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
            update.timeout = Some(DOWNLOAD_TIMEOUT);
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
        remove_other_packages(&dir, &file).await;
        *self.staged.lock().unwrap() = Some(Staged { update, file });
        Ok(Some(version))
    }

    /// Checks the package again (the file could have changed on disk since) and starts the
    /// installer. On Windows this ends the process.
    fn install(&self, restart: bool) -> anyhow::Result<()> {
        let staged = self.staged().context("no_pending_update")?;
        let bytes = std::fs::read(&staged.file).context("update_missing")?;
        staged
            .update
            .restart_after_install(restart)
            .install(bytes)
            .context("update_install")?;
        Ok(())
    }
}

impl Updater for DesktopUpdater {
    fn prepare<'a>(
        &'a self,
        app: &'a AppHandle,
        _manual: bool,
        progress: Progress<'a>,
    ) -> BoxFuture<'a, anyhow::Result<Option<String>>> {
        Box::pin(self.prepare_inner(app, progress))
    }

    /// "Restart to update" in Settings: save and let go of everything, then install and reopen.
    fn apply<'a>(&'a self, app: &'a AppHandle) -> BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(async move {
            tutio_shell::wind_down(app).await;
            self.install(true)?;
            // Windows never gets here (the installer took over); elsewhere the new files are
            // in place and the app has to start again.
            app.restart();
        })
    }

    fn on_exit(&self, _app: &AppHandle) {
        if self.staged().is_none() {
            return;
        }
        tracing::info!("installing the update as Tutio closes");
        if let Err(e) = self.install(false) {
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

/// Written whole or not at all: a crash halfway leaves a `.part`, never a short package.
async fn write_atomically(dir: &Path, file: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    tokio::fs::create_dir_all(dir).await?;
    let part = file.with_extension("part");
    tokio::fs::write(&part, bytes).await?;
    tokio::fs::rename(&part, file).await?;
    Ok(())
}

/// Packages of older releases (and leftovers) only take space.
async fn remove_other_packages(dir: &Path, keep: &Path) {
    let Ok(mut entries) = tokio::fs::read_dir(dir).await else {
        return;
    };
    while let Ok(Some(entry)) = entries.next_entry().await {
        let path = entry.path();
        if path != keep {
            tokio::fs::remove_file(path).await.ok();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn package_names_are_per_version_and_safe() {
        assert_eq!(package_name("1.1026892.2026"), "tutio-1.1026892.2026.pkg");
        assert_eq!(package_name("1.2.3-beta/../x"), "tutio-1.2.3_beta_.._x.pkg");
    }

    #[tokio::test]
    async fn packages_are_written_whole_and_old_ones_removed() {
        let dir = std::env::temp_dir().join(format!("tutio-desk-upd-{}", std::process::id()));
        let old = dir.join(package_name("1.1.2026"));
        let new = dir.join(package_name("1.2.2026"));
        write_atomically(&dir, &old, b"old").await.unwrap();
        tokio::fs::write(dir.join("tutio-x.part"), b"half")
            .await
            .unwrap();
        write_atomically(&dir, &new, b"new").await.unwrap();
        remove_other_packages(&dir, &new).await;
        let mut left: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        assert_eq!(left, vec![package_name("1.2.2026")]);
        assert_eq!(std::fs::read(&new).unwrap(), b"new");
        std::fs::remove_dir_all(dir).ok();
    }
}
