//! Importing from Nuvio and Stremio, and exporting and restoring backups.

use std::path::{Path, PathBuf};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tutio_core::import::{self, ImportPreview, ImportedProfile};
use tutio_core::store::Backup;

use super::{CmdResult, err};
use crate::BoxFuture;
use crate::state::Shared;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportOrigins {
    /// Profiles found in a local Nuvio install, if any.
    nuvio: Option<Vec<ImportPreview>>,
}

#[tauri::command]
pub fn import_origins() -> ImportOrigins {
    let nuvio = import::nuvio_data_dir()
        .and_then(|dir| import::read_nuvio(&dir).ok())
        .map(|ps| ps.iter().map(ImportedProfile::preview).collect());
    ImportOrigins { nuvio }
}

pub use tutio_core::import::ImportReport;

/// Merge imported profiles (`tutio_core::import::apply_import`), then reload the add-ons.
async fn apply_import(
    state: &Shared<'_>,
    imported: Vec<ImportedProfile>,
    separate: bool,
) -> anyhow::Result<ImportReport> {
    let report = import::apply_import(
        &state.client,
        &state.store,
        state.profile(),
        imported,
        separate,
    )
    .await?;
    state.reload_addons().await?;
    Ok(report)
}

#[tauri::command]
pub async fn import_nuvio(
    app: AppHandle,
    state: Shared<'_>,
    separate: bool,
) -> CmdResult<ImportReport> {
    state.check_manage_device()?;
    let dir = import::nuvio_data_dir().ok_or("nuvio_not_found")?;
    let imported = import::read_nuvio(&dir).map_err(err)?;
    let report = apply_import(&state, imported, separate)
        .await
        .map_err(err)?;
    let _ = app.emit("addons-changed", ());
    Ok(report)
}

#[tauri::command]
pub async fn import_stremio(
    app: AppHandle,
    state: Shared<'_>,
    email: Option<String>,
    password: Option<String>,
    auth_key: Option<String>,
) -> CmdResult<ImportReport> {
    state.check_manage_device()?;
    let http = state.client.http().clone();
    let key = match (auth_key.filter(|k| !k.trim().is_empty()), email, password) {
        (Some(key), _, _) => key.trim().to_owned(),
        (None, Some(email), Some(password)) => {
            import::stremio_login(&http, email.trim(), &password)
                .await
                .map_err(err)?
        }
        _ => return Err("stremio_credentials".into()),
    };
    let profile = import::read_stremio(&http, &key).await.map_err(err)?;
    // Stremio took its time to answer: a kids profile may be the one in use by now.
    state.check_manage_device()?;
    let report = apply_import(&state, vec![profile], false)
        .await
        .map_err(err)?;
    let _ = app.emit("addons-changed", ());
    Ok(report)
}

/// How an app saves a file where the person will find it in their files app, when its
/// downloads folder isn't such a place: on Android `download_dir()` is the app's own folder,
/// which no files app shows and which is deleted with the app. An app that needs one manages
/// it (`app.manage`, Android: `apps/android/src-tauri/src/files.rs`); without one, files go to
/// the downloads folder. Takes the file name and its contents, answers where the file went as
/// the person would look for it ("Downloads/…").
pub struct DownloadSaver(
    pub fn(AppHandle, String, Vec<u8>) -> BoxFuture<'static, anyhow::Result<String>>,
);

/// Write a full backup to the Downloads folder and return where it went.
#[tauri::command]
pub async fn backup_export(app: AppHandle, state: Shared<'_>) -> CmdResult<String> {
    let backup = state.store.lock().unwrap().export().map_err(err)?;
    let name = format!("tutio-backup-{}.json", backup.exported_at);
    let json = serde_json::to_string_pretty(&backup).map_err(err)?;
    let saver = app.try_state::<DownloadSaver>().map(|s| s.0);
    if let Some(save) = saver {
        match save(app.clone(), name.clone(), json.clone().into_bytes()).await {
            Ok(place) => return Ok(place),
            // Older Android has no shared Downloads to write to without a permission: the
            // app's own folder, as before.
            Err(e) => tracing::warn!(error = %e, "backup not saved to the shared Downloads"),
        }
    }
    let dir = app
        .path()
        .download_dir()
        .or_else(|_| app.path().document_dir())
        .map_err(err)?;
    let path = dir.join(name);
    tokio::fs::write(&path, json).await.map_err(err)?;
    Ok(path.display().to_string())
}

/// What a safety copy's file name starts with, before its time.
const SAFETY_PREFIX: &str = "before-sign-out-";
/// How many safety copies stay in the app's `backups` folder.
const SAFETY_COPIES: usize = 3;

/// A full backup that Tutio keeps by itself before it removes data (signing out with changes
/// that never reached the account): `<dir>/before-sign-out-<unix time>.json`. Only the newest
/// [`SAFETY_COPIES`] stay. "Restore backup" would read one like any other, but no screen promises
/// it: on Android nobody can pick a file from that folder (R-SYNC-5).
pub fn save_safety_copy(dir: &Path, backup: &Backup) -> anyhow::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join(format!("{SAFETY_PREFIX}{}.json", backup.exported_at));
    // Written whole and then renamed: a copy cut short must not pass for a good one.
    let partial = path.with_extension("json.tmp");
    std::fs::write(&partial, serde_json::to_vec_pretty(backup)?)?;
    if let Err(e) = std::fs::rename(&partial, &path) {
        let _ = std::fs::remove_file(&partial);
        return Err(e.into());
    }
    prune_safety_copies(dir);
    Ok(path)
}

fn prune_safety_copies(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut copies: Vec<(i64, PathBuf)> = entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let stamp = name
                .strip_prefix(SAFETY_PREFIX)?
                .strip_suffix(".json")?
                .parse()
                .ok()?;
            Some((stamp, e.path()))
        })
        .collect();
    copies.sort_by_key(|(stamp, _)| std::cmp::Reverse(*stamp));
    for (_, path) in copies.into_iter().skip(SAFETY_COPIES) {
        let _ = std::fs::remove_file(path);
    }
}

/// Restore a backup produced by [`backup_export`] (merged, nothing is deleted).
#[tauri::command]
pub async fn backup_import(
    app: AppHandle,
    state: Shared<'_>,
    json: String,
) -> CmdResult<ImportReport> {
    state.check_manage_device()?;
    let report = import::restore_backup(&state.client, &state.store, state.profile(), &json)
        .await
        .map_err(err)?;
    state.reload_addons().await.map_err(err)?;
    let _ = app.emit("addons-changed", ());
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tutio_core::store::BACKUP_FORMAT;

    #[test]
    fn only_the_newest_safety_copies_stay() {
        let dir = std::env::temp_dir().join(format!("tutio-safety-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("tutio-backup-1.json"), "{}").unwrap();
        for stamp in [100, 300, 200, 400] {
            let backup = Backup {
                format: BACKUP_FORMAT.into(),
                version: 1,
                exported_at: stamp,
                ..Default::default()
            };
            save_safety_copy(&dir, &backup).unwrap();
        }
        let mut names: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(
            names,
            [
                "before-sign-out-200.json",
                "before-sign-out-300.json",
                "before-sign-out-400.json",
                "tutio-backup-1.json",
            ]
        );
        let back: Backup = serde_json::from_str(
            &std::fs::read_to_string(dir.join("before-sign-out-400.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(back.exported_at, 400);
        std::fs::remove_dir_all(dir).ok();
    }
}
