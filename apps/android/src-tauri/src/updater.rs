//! Android side of the update flow: same commands and events as the desktop updater
//! (`update_check`, `update_install`, `update-progress`), so the page's dialog is shared.

use std::sync::Mutex;

use serde::Serialize;
use serde_json::json;
use tauri::plugin::{Builder, PluginHandle, TauriPlugin};
use tauri::{AppHandle, Emitter, Manager, State, Wry};

use crate::update::{self, Feed};

struct Handle(PluginHandle<Wry>);

/// Feed found by the last check, waiting for the person to accept it.
#[derive(Default)]
pub struct Pending(Mutex<Option<Feed>>);

/// Registers the Kotlin `UpdatePlugin` (hands the APK to the system installer).
pub fn plugin() -> TauriPlugin<Wry> {
    Builder::new("tutio-update")
        .setup(|app, api| {
            let handle = api.register_android_plugin("app.tutio.android", "UpdatePlugin")?;
            app.manage(Handle(handle));
            app.manage(Pending::default());
            Ok(())
        })
        .build()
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

/// The release feed. Debug builds may point at a test feed with the `update.feed` setting.
fn feed_url(app: &AppHandle) -> String {
    if cfg!(debug_assertions) {
        let state = app.state::<tutio_shell::state::AppState>();
        let custom = state
            .store
            .lock()
            .unwrap()
            .setting("update.feed")
            .ok()
            .flatten();
        if let Some(url) = custom.filter(|u| !u.is_empty()) {
            return url;
        }
    }
    update::FEED_URL.to_owned()
}

#[tauri::command]
pub async fn update_check(
    app: AppHandle,
    pending: State<'_, Pending>,
) -> Result<Option<UpdateInfo>, String> {
    // An APK left from an earlier update (installed or abandoned) only takes space. Not a
    // fresh one: the system installer may still be open on it (the person came back to check
    // again), and deleting it would make Install fail with "problem parsing the package".
    if let Ok(dir) = app.path().app_cache_dir() {
        let updates = dir.join("updates");
        let stale = tokio::fs::metadata(updates.join("tutio.apk"))
            .await
            .and_then(|m| m.modified())
            .map(|at| at.elapsed().unwrap_or_default() > std::time::Duration::from_secs(3600))
            .unwrap_or(true);
        if stale {
            tokio::fs::remove_dir_all(updates).await.ok();
        }
    }
    let current = app.package_info().version.to_string();
    let current_code = update::version_code(&current).unwrap_or(0);
    let feed = update::fetch(&http(), &feed_url(&app))
        .await
        .map_err(err)?
        .filter(|f| update::newer(f, current_code));
    let info = feed.as_ref().map(|f| UpdateInfo {
        version: f.version.clone(),
        current_version: current.clone(),
        notes: f.notes.clone(),
    });
    *pending.0.lock().unwrap() = feed;
    Ok(info)
}

#[derive(Clone, Serialize)]
struct UpdateProgress {
    downloaded: u64,
    total: Option<u64>,
}

/// Downloads and checks the APK, then opens the system installer. Returns once the
/// installer is up: Android replaces and restarts the app after the person confirms.
#[tauri::command]
pub async fn update_install(app: AppHandle, pending: State<'_, Pending>) -> Result<(), String> {
    let feed = pending
        .0
        .lock()
        .unwrap()
        .clone()
        .ok_or("no_pending_update")?;
    let handle = app.state::<Handle>().0.clone();
    handle
        .run_mobile_plugin_async::<serde_json::Value>("canInstall", json!({}))
        .await
        .map_err(err)?;
    let dest = app
        .path()
        .app_cache_dir()
        .map_err(err)?
        .join("updates")
        .join("tutio.apk");
    let progress = app.clone();
    let apk = update::download_verified(
        &http(),
        &feed.url,
        &feed.sha256,
        &dest,
        move |downloaded, total| {
            let _ = progress.emit("update-progress", UpdateProgress { downloaded, total });
        },
    )
    .await
    .map_err(err)?;
    handle
        .run_mobile_plugin_async::<serde_json::Value>(
            "install",
            json!({ "path": apk.to_string_lossy() }),
        )
        .await
        .map_err(err)?;
    Ok(())
}

/// A server that stops answering mid-download must not leave "Updating Tutio..." up for good:
/// the error brings the offer back instead.
fn http() -> reqwest::Client {
    reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(15))
        .read_timeout(std::time::Duration::from_secs(30))
        .build()
        .unwrap_or_default()
}
