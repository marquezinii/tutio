//! Signed self-updates (minisign) from GitHub Releases, through tauri-plugin-updater.

use std::sync::Mutex;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_updater::{Update, UpdaterExt};

/// Update found by the last check, waiting for the person to accept it.
pub type Pending = PendingSlot<Update>;

/// The update on offer. It stays there until its download succeeds, so a download that fails
/// halfway (the network drops) can be retried with the same Install button.
pub struct PendingSlot<T>(Mutex<Option<T>>);

impl<T> Default for PendingSlot<T> {
    fn default() -> Self {
        Self(Mutex::new(None))
    }
}

impl<T: Clone> PendingSlot<T> {
    pub fn set(&self, value: Option<T>) {
        *self.0.lock().unwrap() = value;
    }

    pub fn peek(&self) -> Option<T> {
        self.0.lock().unwrap().clone()
    }
}

/// A finished download takes the update off offer; a failed one leaves it there.
fn after_download<T: Clone, B, E>(slot: &PendingSlot<T>, result: Result<B, E>) -> Result<B, E> {
    if result.is_ok() {
        slot.set(None);
    }
    result
}

fn err(e: impl std::fmt::Display) -> String {
    format!("{e:#}")
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    version: String,
    current_version: String,
    notes: Option<String>,
}

/// Ask the release feed whether a newer signed build exists. Remembers it for install.
#[tauri::command]
pub async fn update_check(
    app: AppHandle,
    pending: State<'_, Pending>,
) -> Result<Option<UpdateInfo>, String> {
    // Without a limit a stalled download would leave "Updating Tutio..." up for good. Ten
    // minutes per request still lets a slow line fetch the installer.
    let update = app
        .updater_builder()
        .timeout(std::time::Duration::from_secs(600))
        .build()
        .map_err(err)?
        .check()
        .await
        .map_err(err)?;
    let info = update.as_ref().map(|u| UpdateInfo {
        version: u.version.clone(),
        current_version: u.current_version.clone(),
        notes: u.body.clone(),
    });
    pending.set(update);
    Ok(info)
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct UpdateProgress {
    downloaded: u64,
    total: Option<u64>,
}

/// Download, verify (minisign) and install the pending update, then restart.
/// On Windows the installer takes over and relaunches Tutio when it finishes.
#[tauri::command]
pub async fn update_install(app: AppHandle, pending: State<'_, Pending>) -> Result<(), String> {
    let update = pending.peek().ok_or("no_pending_update")?;
    let progress = app.clone();
    let mut downloaded = 0u64;
    let download = update
        .download(
            move |chunk, total| {
                downloaded += chunk as u64;
                let _ = progress.emit("update-progress", UpdateProgress { downloaded, total });
            },
            || {},
        )
        .await;
    let bytes = after_download(&pending, download).map_err(err)?;
    // On Windows the installer ends this process at once, past the usual exit handler: do its
    // cleanup now (stop playback, drop torrents and their cache). The page already synced.
    let state = app.state::<tutio_shell::state::AppState>();
    let player = state.player.lock().unwrap().clone();
    if let Some(player) = player {
        let _ = player.command(&["stop"]);
    }
    // The engine is taken out, not just stopped: if the install fails, the next torrent
    // starts a new one.
    state.stop_engine().await;
    if let Err(e) = update.install(bytes) {
        // Offered again, so Install can be tried once more without a new check.
        pending.set(Some(update));
        return Err(err(e));
    }
    app.restart();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_install_keeps_the_update_pending() {
        let slot = PendingSlot::<String>::default();
        slot.set(Some("1.2".into()));
        let update = slot.peek().expect("pending");
        assert_eq!(update, "1.2");
        let failed: Result<Vec<u8>, &str> = Err("connection reset");
        assert!(after_download(&slot, failed).is_err());
        assert_eq!(slot.peek().as_deref(), Some("1.2"));
        let done: Result<Vec<u8>, &str> = Ok(vec![1, 2, 3]);
        assert_eq!(after_download(&slot, done), Ok(vec![1, 2, 3]));
        assert_eq!(slot.peek(), None);
    }
}
