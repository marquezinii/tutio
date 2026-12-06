//! Tauri commands exposed to the UI. Errors cross the IPC boundary as strings.

use std::fmt::Display;

use futures_lite::StreamExt;
use serde::{Deserialize, Serialize};
use tauri::ipc::Channel;
use tauri::{AppHandle, Emitter, Manager};
use tutio_core::Addon;
use tutio_core::aggregate::{self, AddonResult, CatalogRef};
use tutio_core::import::{self, ImportPreview, ImportedProfile};
use tutio_core::store::{
    BACKUP_FORMAT, Backup, LibraryItem, MergeCounts, Profile, Progress, WatchedItem,
};
use tutio_core::types::{Meta, MetaPreview, Stream, StreamSource};
use tutio_stream::TorrentSource;

use crate::state::Shared;

type CmdResult<T> = Result<T, String>;

fn err(e: impl Display) -> String {
    format!("{e:#}")
}

// ---- addons -----------------------------------------------------------------

#[tauri::command]
pub async fn addons_list(state: Shared<'_>) -> CmdResult<Vec<Addon>> {
    Ok(state.addons.read().await.clone())
}

#[tauri::command]
pub async fn addon_install(state: Shared<'_>, url: String) -> CmdResult<Addon> {
    state.install_addon(&url).await.map_err(err)
}

#[tauri::command]
pub async fn addon_remove(state: Shared<'_>, transport_url: String) -> CmdResult<()> {
    state
        .store
        .lock()
        .unwrap()
        .remove_addon(&transport_url)
        .map_err(err)?;
    state
        .addons
        .write()
        .await
        .retain(|a| a.transport_url != transport_url);
    Ok(())
}

#[tauri::command]
pub async fn addon_set_enabled(
    state: Shared<'_>,
    transport_url: String,
    enabled: bool,
) -> CmdResult<()> {
    state
        .store
        .lock()
        .unwrap()
        .set_addon_enabled(&transport_url, enabled)
        .map_err(err)?;
    state.reload_addons().await.map_err(err)
}

#[tauri::command]
pub async fn addons_reorder(state: Shared<'_>, transport_urls: Vec<String>) -> CmdResult<()> {
    state
        .store
        .lock()
        .unwrap()
        .reorder_addons(&transport_urls)
        .map_err(err)?;
    state.reload_addons().await.map_err(err)
}

// ---- browsing -----------------------------------------------------------------

#[tauri::command]
pub async fn board(state: Shared<'_>) -> CmdResult<Vec<CatalogRef>> {
    Ok(aggregate::board_catalogs(&state.enabled_addons().await))
}

#[tauri::command]
pub async fn catalog(
    state: Shared<'_>,
    transport_url: String,
    kind: String,
    id: String,
    skip: Option<u32>,
    genre: Option<String>,
) -> CmdResult<Vec<MetaPreview>> {
    let addon = state
        .addons
        .read()
        .await
        .iter()
        .find(|a| a.transport_url == transport_url)
        .cloned()
        .ok_or("addon is not installed")?;
    let skip = skip.filter(|s| *s > 0).map(|s| s.to_string());
    let mut extra: Vec<(&str, &str)> = Vec::new();
    if let Some(g) = genre.as_deref() {
        extra.push(("genre", g));
    }
    if let Some(s) = skip.as_deref() {
        extra.push(("skip", s));
    }
    state
        .client
        .catalog(&addon, &kind, &id, &extra)
        .await
        .map_err(err)
}

#[tauri::command]
pub async fn meta(state: Shared<'_>, kind: String, id: String) -> CmdResult<Meta> {
    let addons = state.enabled_addons().await;
    aggregate::first_meta(&state.client, &addons, &kind, &id)
        .await
        .map_err(err)
}

/// Streams arrive on `on_result` addon by addon, so fast addons show up immediately.
#[tauri::command]
pub async fn streams(
    state: Shared<'_>,
    kind: String,
    id: String,
    on_result: Channel<AddonResult<Vec<Stream>>>,
) -> CmdResult<usize> {
    let addons = state.enabled_addons().await;
    let mut results = std::pin::pin!(aggregate::streams_from_all(
        &state.client,
        &addons,
        &kind,
        &id
    ));
    let mut count = 0;
    while let Some(result) = results.next().await {
        count += 1;
        on_result.send(result).map_err(err)?;
    }
    Ok(count)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchRow {
    catalog: CatalogRef,
    result: AddonResult<Vec<MetaPreview>>,
}

#[tauri::command]
pub async fn search(state: Shared<'_>, query: String) -> CmdResult<Vec<SearchRow>> {
    let query = query.trim();
    if query.is_empty() {
        return Ok(Vec::new());
    }
    let addons = state.enabled_addons().await;
    Ok(aggregate::search(&state.client, &addons, query)
        .await
        .into_iter()
        .map(|(catalog, result)| SearchRow { catalog, result })
        .collect())
}

// ---- profiles ---------------------------------------------------------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfilesState {
    profiles: Vec<Profile>,
    active: i64,
}

#[tauri::command]
pub fn profiles_list(state: Shared<'_>) -> CmdResult<ProfilesState> {
    Ok(ProfilesState {
        profiles: state.store.lock().unwrap().profiles().map_err(err)?,
        active: state.profile(),
    })
}

#[tauri::command]
pub fn profile_create(
    state: Shared<'_>,
    name: String,
    color: String,
    avatar: Option<String>,
) -> CmdResult<Profile> {
    state
        .store
        .lock()
        .unwrap()
        .create_profile(&name, &color, avatar.as_deref())
        .map_err(err)
}

#[tauri::command]
pub fn profile_update(
    state: Shared<'_>,
    id: i64,
    name: String,
    color: String,
    avatar: Option<String>,
) -> CmdResult<()> {
    state
        .store
        .lock()
        .unwrap()
        .update_profile(id, &name, &color, avatar.as_deref())
        .map_err(err)
}

#[tauri::command]
pub fn profile_delete(state: Shared<'_>, id: i64) -> CmdResult<()> {
    let store = state.store.lock().unwrap();
    store.delete_profile(id).map_err(err)?;
    let mut active = state.profile.lock().unwrap();
    if *active == id {
        *active = store.profiles().map_err(err)?[0].id;
        store
            .set_setting("active_profile", &active.to_string())
            .map_err(err)?;
    }
    Ok(())
}

#[tauri::command]
pub fn profile_switch(state: Shared<'_>, id: i64) -> CmdResult<()> {
    let store = state.store.lock().unwrap();
    if !store.profiles().map_err(err)?.iter().any(|p| p.id == id) {
        return Err("profile not found".into());
    }
    store
        .set_setting("active_profile", &id.to_string())
        .map_err(err)?;
    *state.profile.lock().unwrap() = id;
    Ok(())
}

// ---- library, progress & seen marks -------------------------------------------

#[tauri::command]
pub fn continue_watching(state: Shared<'_>) -> CmdResult<Vec<Progress>> {
    let p = state.profile();
    state
        .store
        .lock()
        .unwrap()
        .continue_watching(p, 20)
        .map_err(err)
}

#[tauri::command]
pub fn progress_get(state: Shared<'_>, video_id: String) -> CmdResult<Option<Progress>> {
    let p = state.profile();
    state
        .store
        .lock()
        .unwrap()
        .progress(p, &video_id)
        .map_err(err)
}

#[tauri::command]
pub fn progress_save(state: Shared<'_>, progress: Progress) -> CmdResult<()> {
    let p = state.profile();
    state
        .store
        .lock()
        .unwrap()
        .save_progress(p, &progress)
        .map_err(err)
}

#[tauri::command]
pub fn progress_remove(state: Shared<'_>, meta_id: String) -> CmdResult<()> {
    let p = state.profile();
    state
        .store
        .lock()
        .unwrap()
        .remove_progress(p, &meta_id)
        .map_err(err)
}

#[tauri::command]
pub fn library_list(state: Shared<'_>) -> CmdResult<Vec<LibraryItem>> {
    let p = state.profile();
    state.store.lock().unwrap().library(p).map_err(err)
}

#[tauri::command]
pub fn library_add(
    state: Shared<'_>,
    meta_id: String,
    meta_type: String,
    name: String,
    poster: Option<String>,
) -> CmdResult<()> {
    let p = state.profile();
    state
        .store
        .lock()
        .unwrap()
        .add_to_library(p, &meta_id, &meta_type, &name, poster.as_deref())
        .map_err(err)
}

#[tauri::command]
pub fn library_remove(state: Shared<'_>, meta_id: String) -> CmdResult<()> {
    let p = state.profile();
    state
        .store
        .lock()
        .unwrap()
        .remove_from_library(p, &meta_id)
        .map_err(err)
}

#[tauri::command]
pub fn watched_for(state: Shared<'_>, meta_id: String) -> CmdResult<Vec<String>> {
    let p = state.profile();
    state
        .store
        .lock()
        .unwrap()
        .watched_for(p, &meta_id)
        .map_err(err)
}

#[tauri::command]
pub fn watched_set(state: Shared<'_>, items: Vec<WatchedItem>, seen: bool) -> CmdResult<()> {
    let p = state.profile();
    let store = state.store.lock().unwrap();
    for item in &items {
        if seen {
            store.set_watched(p, item).map_err(err)?;
        } else {
            store.unset_watched(p, &item.item_id).map_err(err)?;
        }
    }
    Ok(())
}

// ---- settings -------------------------------------------------------------------

#[tauri::command]
pub fn setting_get(state: Shared<'_>, key: String) -> CmdResult<Option<String>> {
    state.store.lock().unwrap().setting(&key).map_err(err)
}

#[tauri::command]
pub fn setting_set(state: Shared<'_>, key: String, value: String) -> CmdResult<()> {
    state
        .store
        .lock()
        .unwrap()
        .set_setting(&key, &value)
        .map_err(err)
}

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

/// Merge imported profiles. With `separate`, each one lands in a Tutio profile of the
/// same name (created when missing); otherwise everything goes to the active profile.
async fn apply_import(
    state: &Shared<'_>,
    imported: Vec<ImportedProfile>,
    separate: bool,
) -> anyhow::Result<ImportReport> {
    let mut report = ImportReport::default();
    let mut urls: Vec<String> = Vec::new();
    {
        let store = state.store.lock().unwrap();
        let active = state.profile();
        for person in &imported {
            let target = if separate {
                match store
                    .profiles()?
                    .into_iter()
                    .find(|p| p.name.eq_ignore_ascii_case(&person.data.name))
                {
                    Some(p) => p.id,
                    None if store.profiles()?.len() == 1 && store.library(active)?.is_empty() => {
                        // A fresh install: adopt the first imported person as the main profile.
                        let color = person
                            .data
                            .color
                            .clone()
                            .unwrap_or_else(|| "#8CA0C8".into());
                        store.update_profile(active, &person.data.name, &color, None)?;
                        active
                    }
                    None => {
                        let color = person
                            .data
                            .color
                            .clone()
                            .unwrap_or_else(|| "#8CA0C8".into());
                        match store.create_profile(&person.data.name, &color, None) {
                            Ok(p) => p.id,
                            // Over the profile limit: merge the rest into the active profile.
                            Err(_) => active,
                        }
                    }
                }
            } else {
                active
            };
            let counts = store.merge_profile_data(target, &person.data)?;
            report.profiles.push(ProfileReport {
                name: person.data.name.clone(),
                counts,
            });
            for u in &person.addon_urls {
                if !urls.contains(u) {
                    urls.push(u.clone());
                }
            }
        }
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
                state.store.lock().unwrap().upsert_addon(&addon)?;
                report.addons_added += 1;
            }
            Err(e) => {
                tracing::warn!(%url, error = %e, "imported addon could not be installed");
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

/// Write a full backup to the Downloads folder and return its path.
#[tauri::command]
pub fn backup_export(app: AppHandle, state: Shared<'_>) -> CmdResult<String> {
    let backup = state.store.lock().unwrap().export().map_err(err)?;
    let dir = app
        .path()
        .download_dir()
        .or_else(|_| app.path().document_dir())
        .map_err(err)?;
    let stamp = backup.exported_at;
    let path = dir.join(format!("tutio-backup-{stamp}.json"));
    let json = serde_json::to_string_pretty(&backup).map_err(err)?;
    std::fs::write(&path, json).map_err(err)?;
    Ok(path.display().to_string())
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
        let store = state.store.lock().unwrap();
        for (k, v) in &backup.settings {
            if k != "active_profile" {
                store.set_setting(k, v).map_err(err)?;
            }
        }
    }
    let enabled: Vec<String> = backup
        .addons
        .iter()
        .filter(|a| a.enabled)
        .map(|a| a.transport_url.clone())
        .collect();
    let people = backup
        .profiles
        .into_iter()
        .enumerate()
        .map(|(i, data)| ImportedProfile {
            data,
            addon_urls: if i == 0 { enabled.clone() } else { Vec::new() },
        })
        .collect();
    let report = apply_import(&state, people, true).await.map_err(err)?;
    let _ = app.emit("addons-changed", ());
    Ok(report)
}

// ---- playback -----------------------------------------------------------------

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayRequest {
    stream: Stream,
    resume_at: Option<f64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaybackInfo {
    url: String,
    info_hash: Option<String>,
    file_name: Option<String>,
}

async fn release_torrent(state: &Shared<'_>) {
    let previous = state.active_torrent.lock().unwrap().take();
    if let (Some(hash), Some(engine)) = (previous, state.engine.get())
        && let Err(e) = engine.close(&hash).await
    {
        tracing::warn!(error = %e, "closing torrent failed");
    }
}

/// mpv expects `Key: Value` pairs, comma separated.
fn header_fields(stream: &Stream) -> String {
    stream
        .behavior_hints
        .proxy_headers
        .as_ref()
        .and_then(|h| h.get("request"))
        .and_then(|r| r.as_object())
        .map(|headers| {
            headers
                .iter()
                .filter_map(|(k, v)| {
                    v.as_str()
                        .map(|v| format!("{k}: {}", v.replace(',', "\\,")))
                })
                .collect::<Vec<_>>()
                .join(",")
        })
        .unwrap_or_default()
}

/// Player preferences saved by the settings screen (JSON under the `player` key).
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct PlayerPrefs {
    audio_langs: Option<String>,
    sub_langs: Option<String>,
    sub_scale: Option<f64>,
    hwdec: Option<bool>,
}

/// Audio/subtitle preference list that follows the app language when the person set none.
fn default_langs(language: &str) -> &'static str {
    match language {
        "pt-BR" => "pt-BR,pt,por,en,eng",
        "es" => "es,spa,en,eng",
        "fr" => "fr,fre,fra,en,eng",
        "de" => "de,ger,deu,en,eng",
        _ => "en,eng",
    }
}

fn apply_player_prefs(state: &Shared<'_>, player: &tutio_player::Player) {
    let prefs: PlayerPrefs = state
        .store
        .lock()
        .unwrap()
        .setting("player")
        .ok()
        .flatten()
        .and_then(|v| serde_json::from_str(&v).ok())
        .unwrap_or_default();
    let language = state
        .store
        .lock()
        .unwrap()
        .setting("language")
        .ok()
        .flatten()
        .unwrap_or_default();
    let set = |k: &str, v: &str| {
        if let Err(e) = player.set_property(k, v) {
            tracing::warn!(property = k, error = %e, "could not apply player preference");
        }
    };
    let default_langs = default_langs(&language);
    let audio = prefs.audio_langs.filter(|s| !s.trim().is_empty());
    set(
        "alang",
        audio.as_deref().map(str::trim).unwrap_or(default_langs),
    );
    let subs = prefs.sub_langs.filter(|s| !s.trim().is_empty());
    set(
        "slang",
        subs.as_deref().map(str::trim).unwrap_or(default_langs),
    );
    if let Some(scale) = prefs.sub_scale {
        set("sub-scale", &format!("{:.2}", scale.clamp(0.5, 2.5)));
    }
    if let Some(hw) = prefs.hwdec {
        set("hwdec", if hw { "auto-safe" } else { "no" });
    }
}

#[tauri::command]
pub async fn play(
    app: AppHandle,
    state: Shared<'_>,
    request: PlayRequest,
) -> CmdResult<PlaybackInfo> {
    release_torrent(&state).await;
    let stream = &request.stream;

    let (url, info_hash, file_name) = match stream.source() {
        StreamSource::Http(url) => (url.to_owned(), None, stream.behavior_hints.filename.clone()),
        StreamSource::Torrent {
            info_hash,
            file_idx,
        } => {
            let source = TorrentSource::InfoHash {
                info_hash: info_hash.to_owned(),
                file_idx,
                sources: stream.sources.clone(),
            };
            let opened = state
                .engine()
                .await
                .map_err(err)?
                .open(&source)
                .await
                .map_err(err)?;
            (opened.url, Some(opened.info_hash), Some(opened.file_name))
        }
        StreamSource::Magnet(magnet) => {
            let source = TorrentSource::Magnet(magnet.to_owned());
            let opened = state
                .engine()
                .await
                .map_err(err)?
                .open(&source)
                .await
                .map_err(err)?;
            (opened.url, Some(opened.info_hash), Some(opened.file_name))
        }
        StreamSource::YouTube(_) => return Err("youtube_unsupported".into()),
        StreamSource::External(url) => return Err(format!("external link: {url}")),
        StreamSource::Unsupported => return Err("no_playable_source".into()),
    };
    *state.active_torrent.lock().unwrap() = info_hash.clone();

    let player = state.player(&app).map_err(err)?;
    player
        .set_property("http-header-fields", &header_fields(stream))
        .map_err(err)?;
    apply_player_prefs(&state, &player);
    player.load(&url, request.resume_at).map_err(err)?;
    for sub in &stream.subtitles {
        let _ = player.command(&["sub-add", &sub.url, "auto", &sub.lang, &sub.lang]);
    }
    Ok(PlaybackInfo {
        url,
        info_hash,
        file_name,
    })
}

#[tauri::command]
pub fn player_command(app: AppHandle, state: Shared<'_>, args: Vec<String>) -> CmdResult<()> {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    state.player(&app).map_err(err)?.command(&args).map_err(err)
}

#[tauri::command]
pub fn player_set(app: AppHandle, state: Shared<'_>, name: String, value: String) -> CmdResult<()> {
    state
        .player(&app)
        .map_err(err)?
        .set_property(&name, &value)
        .map_err(err)
}

#[tauri::command]
pub async fn player_stop(state: Shared<'_>) -> CmdResult<()> {
    let player = state.player.lock().unwrap().clone();
    if let Some(player) = player {
        player.command(&["stop"]).map_err(err)?;
    }
    release_torrent(&state).await;
    Ok(())
}

#[tauri::command]
pub fn torrent_stats(state: Shared<'_>) -> Option<serde_json::Value> {
    let hash = state.active_torrent.lock().unwrap().clone()?;
    state.engine.get()?.stats(&hash)
}

// ---- updates --------------------------------------------------------------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    version: String,
    current_version: String,
    notes: Option<String>,
}

/// Ask the release feed whether a newer signed build exists. Remembers it for install.
#[tauri::command]
pub async fn update_check(app: AppHandle, state: Shared<'_>) -> CmdResult<Option<UpdateInfo>> {
    use tauri_plugin_updater::UpdaterExt;
    let update = app.updater().map_err(err)?.check().await.map_err(err)?;
    let info = update.as_ref().map(|u| UpdateInfo {
        version: u.version.clone(),
        current_version: u.current_version.clone(),
        notes: u.body.clone(),
    });
    *state.pending_update.lock().unwrap() = update;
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
pub async fn update_install(app: AppHandle, state: Shared<'_>) -> CmdResult<()> {
    let update = state
        .pending_update
        .lock()
        .unwrap()
        .take()
        .ok_or("no_pending_update")?;
    let progress = app.clone();
    let mut downloaded = 0u64;
    update
        .download_and_install(
            move |chunk, total| {
                downloaded += chunk as u64;
                let _ = progress.emit("update-progress", UpdateProgress { downloaded, total });
            },
            || {},
        )
        .await
        .map_err(err)?;
    app.restart();
}
