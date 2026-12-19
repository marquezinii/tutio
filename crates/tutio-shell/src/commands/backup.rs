//! Importing from Nuvio and Stremio, and exporting and restoring backups.

use std::path::{Path, PathBuf};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tutio_core::import::{self, ImportPreview, ImportedProfile};
use tutio_core::store::{BACKUP_FORMAT, Backup, MergeCounts};

use super::{CmdResult, err};
use crate::BoxFuture;
use crate::state::Shared;
// ---- import & backup ------------------------------------------------------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportSources {
    /// Profiles found in a local Nuvio install, if any.
    nuvio: Option<Vec<ImportPreview>>,
}

#[tauri::command]
pub fn import_sources() -> ImportSources {
    let nuvio = import::nuvio_data_dir()
        .and_then(|dir| import::read_nuvio(&dir).ok())
        .map(|ps| ps.iter().map(ImportedProfile::preview).collect());
    ImportSources { nuvio }
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ImportReport {
    profiles: Vec<ProfileReport>,
    addons_added: usize,
    addons_failed: Vec<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileReport {
    name: String,
    #[serde(flatten)]
    counts: MergeCounts,
}

/// Lands each imported person's history: with `separate`, in the profile of the same name
/// (created when missing), else in the active profile (`active`). Returns what landed where and
/// the add-on addresses they used, without repeats.
fn merge_people(
    store: &tutio_core::Store,
    active: i64,
    imported: &[ImportedProfile],
    separate: bool,
) -> anyhow::Result<(Vec<ProfileReport>, Vec<String>)> {
    let mut reports = Vec::new();
    let mut urls: Vec<String> = Vec::new();
    let mut adopted = false;
    // The main profile before the restore. A fresh install has nothing to guard: the backup's
    // order (its main profile first) is restored as it was.
    let main = if store.is_pristine()? {
        None
    } else {
        store.owner_profile_id()?
    };
    for person in imported {
        // `own`: the person's own profile, which also takes their avatar and place in the
        // list (a backup has them); not the active one standing in for them.
        // A person without a name (a damaged or hand-edited file) can't have a profile of
        // their own: their history goes to the active profile, as when profiles are full.
        let (target, own) = if separate && !person.data.name.trim().is_empty() {
            match store
                .profiles()?
                .into_iter()
                .find(|p| p.name.eq_ignore_ascii_case(&person.data.name))
            {
                Some(p) => (p.id, true),
                // A fresh install (one profile, nothing watched, listed or saved): adopt the
                // first imported person as the main profile. A profile with a history of
                // its own keeps its name, and the person gets a profile of their own. Only
                // once: the adopted person may have no history either, and the next one
                // would rename them away.
                None if !adopted && store.is_pristine()? => {
                    adopted = true;
                    let color = person
                        .data
                        .color
                        .clone()
                        .unwrap_or_else(|| "#8CA0C8".into());
                    let avatar = person.data.avatar.clone().or_else(|| {
                        store
                            .profiles()
                            .ok()?
                            .into_iter()
                            .find(|p| p.id == active)
                            .and_then(|p| p.avatar)
                    });
                    store.update_profile(active, &person.data.name, &color, avatar.as_deref())?;
                    (active, true)
                }
                None => {
                    let color = person
                        .data
                        .color
                        .clone()
                        .unwrap_or_else(|| "#8CA0C8".into());
                    match store.create_profile(
                        &person.data.name,
                        &color,
                        person.data.avatar.as_deref(),
                    ) {
                        Ok(p) => (p.id, true),
                        // Over the profile limit: merge the rest into the active profile.
                        Err(tutio_core::Error::Invalid(why)) if why == "profile_limit" => {
                            (active, false)
                        }
                        Err(e) => return Err(e.into()),
                    }
                }
            }
        } else {
            (active, false)
        };
        if own {
            store.restore_profile_look(target, &person.data)?;
        }
        let counts = store.merge_profile_data(target, &person.data)?;
        reports.push(ProfileReport {
            name: person.data.name.clone(),
            counts,
        });
        for u in &person.addon_urls {
            if !urls.contains(u) {
                urls.push(u.clone());
            }
        }
    }
    // Restored places in the list never hand over the main profile (with none recorded, the
    // first one is it): the family lock and the "can't delete" guard stay where they were.
    if let Some(main) = main
        && store.owner_profile_id()? != Some(main)
    {
        store.keep_first(main)?;
    }
    Ok((reports, urls))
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
        let (reports, urls) = merge_people(&store, state.profile(), &imported, separate)?;
        report.profiles = reports;
        urls
    };

    // A locked family setup keeps its addons; the history still comes in.
    if state.check_addons_editable().is_err() {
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
                super::addons::retire_older_copies(&mut st, &addon)?;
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
                report.addons_failed.push(addon_label(url));
            }
        }
    }
    state.reload_addons().await?;
    Ok(report)
}

/// Host name only: addon URLs often embed personal tokens that must not be shown.
fn addon_label(url: &str) -> String {
    url::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_owned))
        .unwrap_or_else(|| "addon".into())
}

#[tauri::command]
pub async fn import_nuvio(
    app: AppHandle,
    state: Shared<'_>,
    separate: bool,
) -> CmdResult<ImportReport> {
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

/// Whether a backup's setting is restored here: never this device's sign-in, never choices
/// keyed by another device's profile ids, and account-wide ones only by the main profile.
fn restorable_setting(key: &str, owner: bool) -> bool {
    let account = key.starts_with(tutio_core::sync::ACCOUNT_PREFIX);
    // `subs.choice.<id>` is keyed by this device's profile ids, which mean other
    // people on another device.
    let per_profile = key.starts_with("subs.choice.");
    !tutio_core::store::is_device_secret(key) && !per_profile && (owner || !account)
}

/// Restore a backup produced by [`backup_export`] (merged, nothing is deleted).
#[tauri::command]
pub async fn backup_import(
    app: AppHandle,
    state: Shared<'_>,
    json: String,
) -> CmdResult<ImportReport> {
    let backup: Backup = serde_json::from_str(&json).map_err(|e| format!("backup_invalid: {e}"))?;
    if backup.format != BACKUP_FORMAT {
        return Err("backup_wrong_format".into());
    }
    {
        // Account-wide choices (the family lock, the main profile) are the main profile's to
        // restore, as when set by hand.
        let owner = state.is_owner_profile();
        let store = state.store.lock().unwrap();
        for (k, v) in &backup.settings {
            if restorable_setting(k, owner) {
                store.set_setting(k, v).map_err(err)?;
            }
        }
    }
    // Every add-on, switched-off ones too: they get their switch and order back below.
    let urls: Vec<String> = backup
        .addons
        .iter()
        .map(|a| a.transport_url.clone())
        .collect();
    let people = backup
        .profiles
        .into_iter()
        .enumerate()
        .map(|(i, data)| ImportedProfile {
            data,
            addon_urls: if i == 0 { urls.clone() } else { Vec::new() },
        })
        .collect();
    let report = apply_import(&state, people, true).await.map_err(err)?;
    if state.check_addons_editable().is_ok() {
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

    fn person(name: &str, listed: &[&str]) -> ImportedProfile {
        ImportedProfile {
            data: tutio_core::store::ProfileData {
                name: name.into(),
                library: listed
                    .iter()
                    .map(|id| tutio_core::store::LibraryItem {
                        meta_id: (*id).into(),
                        meta_type: "movie".into(),
                        name: (*id).into(),
                        poster: None,
                        added_at: 1,
                    })
                    .collect(),
                ..Default::default()
            },
            addon_urls: vec![],
        }
    }

    /// Restoring a family on a fresh install: the first person takes the device's empty
    /// profile, every other one gets their own. A first person with no history once left the
    /// device "fresh", so the second renamed that same profile and the first one was lost.
    #[test]
    fn restoring_on_a_fresh_install_keeps_every_person() {
        let store = tutio_core::Store::open_in_memory().unwrap();
        let active = store.profiles().unwrap()[0].id;
        let people = [
            person("Ana", &[]),
            person("Bia", &["tt1"]),
            person("Caio", &[]),
        ];
        let (reports, _) = merge_people(&store, active, &people, true).unwrap();
        assert_eq!(reports.len(), 3);
        let profiles = store.profiles().unwrap();
        let mut names: Vec<_> = profiles.iter().map(|p| p.name.as_str()).collect();
        names.sort_unstable();
        assert_eq!(names, ["Ana", "Bia", "Caio"]);
        let ana = profiles.iter().find(|p| p.name == "Ana").unwrap();
        assert_eq!(ana.id, active, "the first person took the device's profile");
        let bia = profiles.iter().find(|p| p.name == "Bia").unwrap();
        assert_eq!(store.library(bia.id).unwrap().len(), 1);
    }

    /// A restore never changes which profile is the main one. With no main profile recorded
    /// (a device that never signed in), the main one is the first in the list; restored places
    /// in the list once moved it, and with it the family lock and the "can't delete" guard: a
    /// child's profile could make itself the main one by importing a backup.
    #[test]
    fn a_restore_never_changes_the_main_profile() {
        let store = tutio_core::Store::open_in_memory().unwrap();
        let ana = store.profiles().unwrap()[0].id;
        store
            .add_to_library(ana, "tt0", "movie", "Mine", None)
            .unwrap();
        let bia = store.create_profile("Bia", "#8CA0C8", None).unwrap().id;
        assert_eq!(store.owner_profile_id().unwrap(), Some(ana));
        let mut first = person("Bia", &["tt1"]);
        first.data.position = Some(0);
        let mut later = person(&store.profiles().unwrap()[0].name, &[]);
        later.data.position = Some(5);
        merge_people(&store, bia, &[first, later], true).unwrap();
        assert_eq!(store.owner_profile_id().unwrap(), Some(ana));
        // Bia keeps her history and the rest of the restored order.
        assert_eq!(store.library(bia).unwrap().len(), 1);
    }

    /// On a fresh install the backup's order comes back as it was, its main profile first.
    #[test]
    fn a_fresh_install_takes_the_backups_order() {
        let store = tutio_core::Store::open_in_memory().unwrap();
        let active = store.profiles().unwrap()[0].id;
        let mut bia = person("Bia", &["tt1"]);
        bia.data.position = Some(1);
        let mut ana = person("Ana", &["tt2"]);
        ana.data.position = Some(0);
        merge_people(&store, active, &[bia, ana], true).unwrap();
        let main = store.owner_profile_id().unwrap().unwrap();
        let profiles = store.profiles().unwrap();
        let main = profiles.iter().find(|p| p.id == main).unwrap();
        assert_eq!(main.name, "Ana");
    }

    /// Past the profile limit, or without a name, a person lands in the active profile; any
    /// other failure to create their profile (the database) is an error, not a silent merge.
    #[test]
    fn only_the_profile_limit_merges_into_the_active_profile() {
        let store = tutio_core::Store::open_in_memory().unwrap();
        let active = store.profiles().unwrap()[0].id;
        store
            .add_to_library(active, "tt0", "movie", "Mine", None)
            .unwrap();
        let people: Vec<_> = (0..8).map(|i| person(&format!("p{i}"), &["tt9"])).collect();
        let (reports, _) = merge_people(&store, active, &people, true).unwrap();
        assert_eq!(reports.len(), 8);
        assert_eq!(
            store.profiles().unwrap().len(),
            tutio_core::store::MAX_PROFILES
        );
        assert!(
            store
                .library(active)
                .unwrap()
                .iter()
                .any(|i| i.meta_id == "tt9")
        );
        // A person without a name lands in the active profile too, and the rest still lands.
        let store = tutio_core::Store::open_in_memory().unwrap();
        store
            .add_to_library(active, "tt0", "movie", "Mine", None)
            .unwrap();
        let people = [person("   ", &["tt5"]), person("Dani", &["tt6"])];
        let (reports, _) = merge_people(&store, active, &people, true).unwrap();
        assert_eq!(reports.len(), 2);
        assert!(
            store
                .library(active)
                .unwrap()
                .iter()
                .any(|i| i.meta_id == "tt5")
        );
        assert_eq!(store.profiles().unwrap().len(), 2);
    }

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

    /// What a restored backup may set on this device.
    #[test]
    fn a_backup_restores_only_what_belongs_to_whoever_restores_it() {
        for key in ["player", "home", "ui.lang", "update.feed"] {
            assert!(restorable_setting(key, false), "{key}");
            assert!(restorable_setting(key, true), "{key}");
        }
        // Account-wide choices (the family lock, the main profile): the main profile's only.
        for key in ["account.addons_locked", "account.owner"] {
            assert!(!restorable_setting(key, false), "{key}");
            assert!(restorable_setting(key, true), "{key}");
        }
        // Never this device's sign-in, its active profile, or choices keyed by another
        // device's profile ids.
        for key in [
            "sync.session",
            "sync.cloud",
            "active_profile",
            "subs.choice.3",
        ] {
            assert!(!restorable_setting(key, true), "{key}");
            assert!(!restorable_setting(key, false), "{key}");
        }
    }

    /// Imports name add-ons by host only: their addresses often carry personal tokens.
    #[test]
    fn addons_are_named_by_host_only() {
        assert_eq!(
            addon_label("https://torrentio.example/realdebrid=KEY/manifest.json"),
            "torrentio.example"
        );
        assert_eq!(addon_label("http://127.0.0.1:7000/x"), "127.0.0.1");
        assert_eq!(addon_label("not a url"), "addon");
    }
}
