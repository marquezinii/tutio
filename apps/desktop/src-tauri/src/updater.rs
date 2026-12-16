//! Signed self-updates (minisign) from GitHub Releases, through tauri-plugin-updater.

use std::sync::Mutex;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_updater::{Update, UpdaterExt};

/// Update found by the last check, waiting for the person to accept it.
#[derive(Default)]
pub struct Pending(Mutex<Option<Update>>);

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
    *pending.0.lock().unwrap() = update;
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
    let update = pending
        .0
        .lock()
        .unwrap()
        .take()
        .ok_or("no_pending_update")?;
    let progress = app.clone();
    let mut downloaded = 0u64;
    let bytes = update
        .download(
            move |chunk, total| {
                downloaded += chunk as u64;
                let _ = progress.emit("update-progress", UpdateProgress { downloaded, total });
            },
            || {},
        )
        .await
        .map_err(err)?;
    // On Windows the installer ends this process at once, past the usual exit handler: do its
    // cleanup now (stop playback, drop torrents and their cache). The page already synced.
    let state = app.state::<tutio_shell::state::AppState>();
    let player = state.player.lock().unwrap().clone();
    if let Some(player) = player {
        let _ = player.command(&["stop"]);
    }
    if let Some(engine) = state.engine.get() {
        engine.shutdown().await;
    }
    if let Err(e) = update.install(bytes) {
        // Offered again, so Install can be tried once more without a new check.
        *pending.0.lock().unwrap() = Some(update);
        return Err(err(e));
    }
    app.restart();
}
