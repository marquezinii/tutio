//! Importing from Nuvio and Stremio, and exporting and restoring backups.

use std::path::{Path, PathBuf};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tutio_core::import::{self, ImportPreview, ImportedProfile, MergedPerson};
use tutio_core::keys;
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

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ImportReport {
    profiles: Vec<MergedPerson>,
    addons_added: usize,
    addons_failed: Vec<String>,
}

/// Merge imported profiles. With `separate`, each one lands in a Tutio profile of the
/// same name (created when missing); otherwise everything goes to the active profile.
async fn apply_import(
    state: &Shared<'_>,
    imported: Vec<ImportedProfile>,
    separate: bool,
) -> anyhow::Result<ImportReport> {
    let mut report = ImportReport::default();
    let mut urls = {
        let store = state.store.lock().unwrap();
        let (reports, urls) = import::merge_people(&store, state.profile(), &imported, separate)?;
        report.profiles = reports;
        urls
    };

    // A locked family setup keeps its addons; the history still comes in.
    if state.check_family_lock().is_err() {
        urls.clear();
    }
    let installed: Vec<String> = state
        .addons
        .read()
        .await
        .iter()
        .map(|a| a.transport_url.clone())
        .collect();
    let wanted: Vec<String> = urls
        .into_iter()
        .filter(|u| {
            let normalized =
                tutio_core::addon::normalize_transport_url(u).unwrap_or_else(|_| u.clone());
            !installed.contains(&normalized)
        })
        .collect();
    let fetched = futures::future::join_all(wanted.iter().map(|u| state.client.install(u))).await;
    for (url, res) in wanted.iter().zip(fetched) {
        match res {
            Ok(addon) => {
                let mut st = state.store.lock().unwrap();
                st.upsert_addon(&addon)?;
                // The same add-on under another address (a reconfigured key): the imported one
                // takes its place, as in Stremio, instead of every list showing it twice.
                st.retire_older_copies(&addon)?;
                drop(st);
                report.addons_added += 1;
            }
            Err(e) => {
                // `InvalidUrl` repeats the address as given, personal key included.
                let error = match &e {
                    tutio_core::Error::InvalidUrl(_) => "invalid addon URL".to_owned(),
                    e => e.to_string(),
                };
                tracing::warn!(url = %tutio_core::error::redact(url), %error, "imported addon could not be installed");
                report.addons_failed.push(import::addon_label(url));
            }
        }
    }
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
    std::fs::write(&path, json).map_err(err)?;
    Ok(path.display().to_string())
}

/// How many safety copies of each kind stay in the app's `backups` folder.
const SAFETY_COPIES: usize = 3;

/// A full backup that Tutio keeps by itself before it removes data (signing out with changes
/// that never reached the account): `<dir>/<kind>-<unix time>.json`. Only the newest
/// [`SAFETY_COPIES`] of that kind stay. "Restore backup" reads them like any other.
pub fn save_safety_copy(dir: &Path, kind: &str, backup: &Backup) -> anyhow::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join(format!("{kind}-{}.json", backup.exported_at));
    // Written whole and then renamed: a copy cut short must not pass for a good one.
    let partial = path.with_extension("json.tmp");
    std::fs::write(&partial, serde_json::to_vec_pretty(backup)?)?;
    std::fs::rename(&partial, &path)?;
    prune_safety_copies(dir, kind, SAFETY_COPIES);
    Ok(path)
}

fn prune_safety_copies(dir: &Path, kind: &str, keep: usize) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let prefix = format!("{kind}-");
    let mut copies: Vec<(i64, PathBuf)> = entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let stamp = name
                .strip_prefix(&prefix)?
                .strip_suffix(".json")?
                .parse()
                .ok()?;
            Some((stamp, e.path()))
        })
        .collect();
    copies.sort_by_key(|(stamp, _)| std::cmp::Reverse(*stamp));
    for (_, path) in copies.into_iter().skip(keep) {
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
    let backup = import::read_backup(&json).map_err(err)?;
    {
        // Account-wide choices are the main profile's to restore, as when set by hand (the main
        // profile itself and the family lock never come from a backup).
        let main = state.is_main_profile();
        let store = state.store.lock().unwrap();
        for (k, v) in &backup.settings {
            if keys::restored_from_backup(k, main) {
                store.set_setting(k, v).map_err(err)?;
            }
        }
    }
    // Every add-on, switched-off ones too: they get their switch and order back below.
    let people = import::backup_people(backup.profiles, &backup.addons);
    let report = apply_import(&state, people, true).await.map_err(err)?;
    if state.check_family_lock().is_ok() {
        state
            .store
            .lock()
            .unwrap()
            .restore_addon_choices(&backup.addons)
            .map_err(err)?;
        state.reload_addons().await.map_err(err)?;
    }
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
            save_safety_copy(&dir, "before-sign-out", &backup).unwrap();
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
