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
use tutio_stream::{FileHint, TorrentSource};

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
    state.check_addons_editable()?;
    state.install_addon(&url).await.map_err(err)
}

#[tauri::command]
pub async fn addon_remove(state: Shared<'_>, transport_url: String) -> CmdResult<()> {
    state.check_addons_editable()?;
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
    state.check_addons_editable()?;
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
    state.check_addons_editable()?;
    state
        .store
        .lock()
        .unwrap()
        .reorder_addons(&transport_urls)
        .map_err(err)?;
    state.reload_addons().await.map_err(err)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AddonsAccess {
    /// This profile may install/remove/reorder addons.
    editable: bool,
    /// The owner turned on the family lock.
    locked: bool,
    is_owner: bool,
    owner_name: String,
    owner_id: Option<i64>,
}

#[tauri::command]
pub fn addons_editable(state: Shared<'_>) -> AddonsAccess {
    let is_owner = state.is_owner_profile();
    let (locked, owner_name, owner_id) = {
        let st = state.store.lock().unwrap();
        let locked = st
            .setting(crate::state::ADDONS_LOCKED)
            .ok()
            .flatten()
            .is_some_and(|v| v == "1");
        let owner_id = st.owner_profile_id().ok().flatten();
        let owner = st
            .profiles()
            .ok()
            .and_then(|ps| ps.into_iter().find(|p| Some(p.id) == owner_id))
            .map(|p| p.name)
            .unwrap_or_default();
        (locked, owner, owner_id)
    };
    AddonsAccess {
        editable: !locked || is_owner,
        locked,
        is_owner,
        owner_name,
        owner_id,
    }
}

// ---- browsing -----------------------------------------------------------------

#[tauri::command]
pub async fn board(state: Shared<'_>) -> CmdResult<Vec<CatalogRef>> {
    Ok(aggregate::board_catalogs(&state.enabled_addons().await))
}

/// Catalogs for the Explore page (genre/year filters, endless scrolling).
#[tauri::command]
pub async fn discover_catalogs(state: Shared<'_>) -> CmdResult<Vec<aggregate::DiscoverCatalog>> {
    Ok(aggregate::discover_catalogs(&state.enabled_addons().await))
}

/// Settings → Data: drop cached catalogs and title pages so they are fetched fresh.
#[tauri::command]
pub fn cache_clear(state: Shared<'_>) -> CmdResult<usize> {
    state.store.lock().unwrap().cache_clear().map_err(err)
}

/// Serve the last good response at once and refresh it in the background when it is
/// older than `max_age` seconds; fetch synchronously only when nothing is cached yet.
/// This is what lets the home screen paint full rows the instant the app opens.
async fn cached_json<T, F, Fut>(
    app: &AppHandle,
    key: String,
    max_age: i64,
    fetch: F,
) -> anyhow::Result<T>
where
    T: Serialize + serde::de::DeserializeOwned + Send + 'static,
    F: FnOnce() -> Fut + Send + 'static,
    Fut: std::future::Future<Output = anyhow::Result<T>> + Send + 'static,
{
    let state = app.state::<crate::state::AppState>();
    let hit = state.store.lock().unwrap().cache_get(&key).ok().flatten();
    if let Some((json, age)) = hit
        && let Ok(value) = serde_json::from_str::<T>(&json)
    {
        if age > max_age {
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                if let Ok(fresh) = fetch().await
                    && let Ok(json) = serde_json::to_string(&fresh)
                {
                    let state = app.state::<crate::state::AppState>();
                    let _ = state.store.lock().unwrap().cache_put(&key, &json);
                }
            });
        }
        return Ok(value);
    }
    let fresh = fetch().await?;
    if let Ok(json) = serde_json::to_string(&fresh) {
        let _ = state.store.lock().unwrap().cache_put(&key, &json);
    }
    Ok(fresh)
}

#[tauri::command]
pub async fn catalog(
    app: AppHandle,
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
    let skip = skip.filter(|s| *s > 0);
    let key = format!(
        "catalog|{transport_url}|{kind}|{id}|{}|{}",
        skip.unwrap_or(0),
        genre.as_deref().unwrap_or("")
    );
    let client = state.client.clone();
    cached_json(&app, key, 15 * 60, move || async move {
        let skip = skip.map(|s| s.to_string());
        let mut extra: Vec<(&str, &str)> = Vec::new();
        if let Some(g) = genre.as_deref() {
            extra.push(("genre", g));
        }
        if let Some(s) = skip.as_deref() {
            extra.push(("skip", s));
        }
        Ok(client.catalog(&addon, &kind, &id, &extra).await?)
    })
    .await
    .map_err(err)
}

#[tauri::command]
pub async fn meta(app: AppHandle, state: Shared<'_>, kind: String, id: String) -> CmdResult<Meta> {
    let addons = state.enabled_addons().await;
    let order: Vec<&str> = addons.iter().map(|a| a.transport_url.as_str()).collect();
    // The key includes the addon order so reordering add-ons changes which metadata wins.
    let key = format!("meta|{kind}|{id}|{}", order.join(","));
    let client = state.client.clone();
    cached_json(&app, key, 6 * 3600, move || async move {
        Ok(aggregate::first_meta(&client, &addons, &kind, &id).await?)
    })
    .await
    .map_err(err)
}

/// Called by the UI once the home screen has painted: logs time since process start.
/// Opens a web page in the system browser. Links with `target="_blank"` do nothing in the
/// Android WebView, so the page sends them here. Only https: nothing local or odd.
#[tauri::command]
pub fn open_link(app: AppHandle, url: String) -> CmdResult<()> {
    use tauri_plugin_opener::OpenerExt;
    if !url::Url::parse(&url).is_ok_and(|u| u.scheme() == "https" && u.host_str().is_some()) {
        return Err("invalid_url".into());
    }
    app.opener().open_url(url, None::<&str>).map_err(err)
}

#[tauri::command]
pub fn app_ready(stage: String) {
    let ms = crate::STARTED
        .get()
        .map(|t| t.elapsed().as_millis())
        .unwrap_or(0);
    tracing::info!(%stage, ms, "startup");
    // stderr goes nowhere on Android: scripts/android-measure.ps1 reads this from logcat.
    #[cfg(target_os = "android")]
    logcat(&format!("startup stage={stage} ms={ms}"));
    if let Some(path) = std::env::var_os("TUTIO_TRACE_STARTUP") {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
        {
            let _ = writeln!(f, "{stage} {ms}");
        }
    }
}

/// One info line in logcat, tag `Tutio`.
#[cfg(target_os = "android")]
fn logcat(line: &str) {
    use std::ffi::{CString, c_char, c_int};
    #[link(name = "log")]
    unsafe extern "C" {
        fn __android_log_write(prio: c_int, tag: *const c_char, text: *const c_char) -> c_int;
    }
    const INFO: c_int = 4;
    if let Ok(text) = CString::new(line) {
        // SAFETY: both pointers are NUL-terminated strings that outlive the call.
        unsafe { __android_log_write(INFO, c"Tutio".as_ptr(), text.as_ptr()) };
    }
}

/// Automatic mode: every addon's streams for `id`, ranked best-first for this person and
/// device. Links in `exclude` (already tried) are left out.
#[tauri::command]
pub async fn auto_sources(
    state: Shared<'_>,
    kind: String,
    id: String,
    exclude: Option<Vec<String>>,
) -> CmdResult<Vec<tutio_core::autopick::Candidate>> {
    use std::time::Duration;
    use tutio_core::autopick;
    let addons = state.enabled_addons().await;
    let found = autopick::gather(
        &state.client,
        &addons,
        &kind,
        &id,
        Duration::from_millis(2500),
        Duration::from_secs(12),
    )
    .await;
    let pp = player_prefs(&state);
    let (stats, language) = {
        let st = state.store.lock().unwrap();
        (
            st.source_stats().unwrap_or_default(),
            st.setting("language").ok().flatten().unwrap_or_default(),
        )
    };
    let mut prefs = autopick::Prefs::for_language(pp.quality.unwrap_or_default(), &language);
    prefs.torrents = pp.torrents.unwrap_or_default();
    prefs.max_size_gb = pp.max_size_gb.filter(|g| *g > 0.0);
    prefs.hide_low_quality = pp.hide_cam.unwrap_or(false);
    prefs.exclude_words = pp
        .exclude_words
        .unwrap_or_default()
        .split(',')
        .map(|w| w.trim().to_lowercase())
        .filter(|w| !w.is_empty())
        .collect();
    let exclude = exclude.unwrap_or_default();
    Ok(autopick::rank(&found, &stats, &prefs)
        .into_iter()
        .filter(|c| !exclude.iter().any(|e| stream_key(&c.stream) == *e))
        .take(12)
        .collect())
}

/// Stable identity of a link, so the player can tell the backend which ones it already tried.
fn stream_key(s: &Stream) -> String {
    match s.source() {
        StreamSource::Torrent {
            info_hash,
            file_idx,
        } => format!(
            "{}:{}",
            info_hash.to_lowercase(),
            file_idx.unwrap_or(u32::MAX)
        ),
        StreamSource::Magnet(m) | StreamSource::Http(m) => m.to_owned(),
        _ => String::new(),
    }
}

/// The player reports how each attempt went; this is what makes automatic mode learn.
#[tauri::command]
pub fn source_report(state: Shared<'_>, addon_url: String, ok: bool, ms: u64) -> CmdResult<()> {
    if addon_url.is_empty() {
        return Ok(());
    }
    state
        .store
        .lock()
        .unwrap()
        .record_source(&addon_url, ok, ms)
        .map_err(err)
}

#[tauri::command]
pub fn source_stats_clear(state: Shared<'_>) -> CmdResult<()> {
    state
        .store
        .lock()
        .unwrap()
        .clear_source_stats()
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
    let is_owner = state.is_owner_profile();
    let store = state.store.lock().unwrap();
    let target_is_owner = store.owner_profile_id().map_err(err)? == Some(id);
    if !may_edit_profile(is_owner, target_is_owner) {
        return Err("owner_only".into());
    }
    store
        .update_profile(id, &name, &color, avatar.as_deref())
        .map_err(err)
}

/// The main profile (it holds the family's add-on setup) is renamed only by itself; any
/// profile edits the others, as before.
fn may_edit_profile(active_is_owner: bool, target_is_owner: bool) -> bool {
    active_is_owner || !target_is_owner
}

#[tauri::command]
pub fn profile_delete(state: Shared<'_>, id: i64) -> CmdResult<()> {
    let is_owner = state.is_owner_profile();
    let store = state.store.lock().unwrap();
    // As on Netflix, the main profile stays: it holds the family's add-on setup.
    if store.owner_profile_id().map_err(err)? == Some(id) {
        return Err("main_profile".into());
    }
    // With the family setup locked, only the main profile removes other people's profiles.
    let locked = store
        .setting(crate::state::ADDONS_LOCKED)
        .map_err(err)?
        .is_some_and(|v| v == "1");
    if locked && !is_owner && *state.profile.lock().unwrap() != id {
        return Err("owner_only".into());
    }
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

/// The session token, the sync server and the active profile have their own commands with their
/// own rules (sign out first, switch profiles): the page never reads or writes them as settings.
fn page_may_use_setting(key: &str) -> bool {
    !tutio_core::store::is_device_secret(key)
}

#[tauri::command]
pub fn setting_get(state: Shared<'_>, key: String) -> CmdResult<Option<String>> {
    if !page_may_use_setting(&key) {
        return Err("not_allowed".into());
    }
    state.store.lock().unwrap().setting(&key).map_err(err)
}

#[tauri::command]
pub fn setting_set(state: Shared<'_>, key: String, value: String) -> CmdResult<()> {
    if !page_may_use_setting(&key) {
        return Err("not_allowed".into());
    }
    // Account-wide choices (synced to the whole family) belong to the owner profile.
    if key.starts_with(tutio_core::sync::ACCOUNT_PREFIX) && !state.is_owner_profile() {
        return Err("owner_only".into());
    }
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
                    // A fresh install (one profile, nothing watched, listed or saved): adopt the
                    // first imported person as the main profile. A profile with a history of
                    // its own keeps its name, and the person gets a profile of their own.
                    None if store.is_pristine()? => {
                        let color = person
                            .data
                            .color
                            .clone()
                            .unwrap_or_else(|| "#8CA0C8".into());
                        let avatar = store
                            .profiles()?
                            .into_iter()
                            .find(|p| p.id == active)
                            .and_then(|p| p.avatar);
                        store.update_profile(
                            active,
                            &person.data.name,
                            &color,
                            avatar.as_deref(),
                        )?;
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
                state.store.lock().unwrap().upsert_addon(&addon)?;
                report.addons_added += 1;
            }
            Err(e) => {
                tracing::warn!(url = %tutio_core::error::redact(url), error = %e, "imported addon could not be installed");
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
        // Account-wide choices (the family lock, the main profile) are the main profile's to
        // restore, as when set by hand.
        let owner = state.is_owner_profile();
        let store = state.store.lock().unwrap();
        for (k, v) in &backup.settings {
            let account = k.starts_with(tutio_core::sync::ACCOUNT_PREFIX);
            // `subs.choice.<id>` is keyed by this device's profile ids, which mean other
            // people on another device.
            let per_profile = k.starts_with("subs.choice.");
            if !tutio_core::store::is_device_secret(k) && !per_profile && (owner || !account) {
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
    /// Content type and video id, so subtitle addons (OpenSubtitles…) can be asked too.
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    video_id: Option<String>,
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
    if let (Some(hash), Some(engine)) = (previous, state.running_engine())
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
    #[serde(deserialize_with = "lenient")]
    audio_langs: Option<String>,
    #[serde(deserialize_with = "lenient")]
    sub_langs: Option<String>,
    /// Start every title with subtitles off (the person can still turn them on).
    #[serde(deserialize_with = "lenient")]
    subs_off: Option<bool>,
    #[serde(deserialize_with = "lenient")]
    sub_scale: Option<f64>,
    /// `#RRGGBB`.
    #[serde(deserialize_with = "lenient")]
    sub_color: Option<String>,
    /// `outline` (default), `shadow` or `box`.
    #[serde(deserialize_with = "lenient")]
    sub_style: Option<String>,
    /// Vertical position, 100 = bottom edge.
    #[serde(deserialize_with = "lenient")]
    sub_pos: Option<u32>,
    #[serde(deserialize_with = "lenient")]
    sub_bold: Option<bool>,
    #[serde(deserialize_with = "lenient")]
    hwdec: Option<bool>,
    /// Volume each title starts at (0-130).
    #[serde(deserialize_with = "lenient")]
    volume: Option<u32>,
    /// Even out loud explosions and quiet dialogue.
    #[serde(deserialize_with = "lenient")]
    normalize: Option<bool>,
    #[serde(deserialize_with = "lenient")]
    quality: Option<tutio_core::autopick::Quality>,
    #[serde(deserialize_with = "lenient")]
    torrents: Option<tutio_core::autopick::TorrentPolicy>,
    #[serde(deserialize_with = "lenient")]
    max_size_gb: Option<f64>,
    #[serde(deserialize_with = "lenient")]
    hide_cam: Option<bool>,
    /// Comma-separated words that rule a link out.
    #[serde(deserialize_with = "lenient")]
    exclude_words: Option<String>,
}

/// A field saved with another type (an older or newer app wrote it) reads as unset, so one bad
/// value doesn't reset every other preference.
fn lenient<'de, D, T>(d: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::de::DeserializeOwned,
{
    let value = serde_json::Value::deserialize(d)?;
    Ok(serde_json::from_value(value).ok())
}

/// Never fails: unreadable fields fall back one by one, broken JSON gives the defaults (logged).
fn parse_player_prefs(json: &str) -> PlayerPrefs {
    serde_json::from_str(json).unwrap_or_else(|e| {
        tracing::warn!(error = %e, "player preferences unreadable, using defaults");
        PlayerPrefs::default()
    })
}

fn player_prefs(state: &Shared<'_>) -> PlayerPrefs {
    state
        .store
        .lock()
        .unwrap()
        .setting("player")
        .ok()
        .flatten()
        .map(|v| parse_player_prefs(&v))
        .unwrap_or_default()
}

/// Audio/subtitle preference list that follows the app language when the person set none.
fn default_langs(language: &str) -> &'static str {
    match language {
        // Brazilian before European Portuguese ("pob" is OpenSubtitles' code for pt-BR).
        "pt-BR" => "pt-BR,pob,pt,por,en,eng",
        "es" => "es,spa,en,eng",
        "fr" => "fr,fre,fra,en,eng",
        "de" => "de,ger,deu,en,eng",
        _ => "en,eng",
    }
}

/// What the active profile last did in the player's subtitle menu, Netflix-style: titles
/// start the way it left them. `Off`, `On(lang)` (lang may be empty when the track had no
/// language), or `Unset` when it never touched the menu (then the settings decide).
#[derive(Debug, Clone, PartialEq)]
enum SubsChoice {
    Unset,
    Off,
    On(String),
}

fn subs_choice_key(profile: i64) -> String {
    format!("subs.choice.{profile}")
}

fn subs_choice(state: &Shared<'_>) -> SubsChoice {
    let key = subs_choice_key(state.profile());
    match state.store.lock().unwrap().setting(&key).ok().flatten() {
        None => SubsChoice::Unset,
        Some(v) if v == "off" => SubsChoice::Off,
        Some(v) => SubsChoice::On(v.strip_prefix("on:").unwrap_or("").to_owned()),
    }
}

/// Remembers the subtitle choice made in the player for the active profile (`None` = off).
#[tauri::command]
pub fn subs_remember(state: Shared<'_>, lang: Option<String>) -> CmdResult<()> {
    let value = match lang {
        None => "off".to_owned(),
        Some(l) => format!("on:{}", l.trim()),
    };
    state
        .store
        .lock()
        .unwrap()
        .set_setting(&subs_choice_key(state.profile()), &value)
        .map_err(err)
}

/// Subtitle languages to try, the profile's last pick first.
fn sub_langs_for(prefs: &PlayerPrefs, choice: &SubsChoice, language: &str) -> String {
    let base = prefs
        .sub_langs
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| default_langs(language));
    match choice {
        SubsChoice::On(l) if !l.is_empty() => format!("{l},{base}"),
        _ => base.to_owned(),
    }
}

/// Audio without a language tag is usually the original (often English), but Brazilian and
/// Latin releases named "dublado", "dual" or "nacional" carry the local dub untagged: subtitles
/// in that language would then sit on top of dialogue the person already understands.
fn dubbed_hint(file_name: Option<&str>, language: &str) -> Option<String> {
    let name = file_name?.to_lowercase();
    // Words that mark a dub by themselves.
    let marks: &[&str] = match base_lang(language).as_str() {
        "pt" => &[
            "dublado", "dublada", "dual", "nacional", "pt-br", "ptbr", "dub",
        ],
        "es" => &["latino", "castellano", "dual", "doblad"],
        "fr" => &["vff", "vf2", "truefrench"],
        "de" => &[],
        _ => return None,
    };
    // The language's own name, which can just as well be part of a title ("French Kiss").
    let names: &[&str] = match base_lang(language).as_str() {
        "fr" => &["french"],
        "de" => &["german", "deutsch"],
        _ => &[],
    };
    let tokens: Vec<&str> = name
        .split(|c: char| !c.is_alphanumeric() && c != '-')
        .filter(|t| !t.is_empty())
        .collect();
    let is = |token: &str, w: &str| token == w || (w.len() > 4 && token.starts_with(w));
    if tokens.iter().any(|t| marks.iter().any(|w| is(t, w))) {
        return Some(base_lang(language));
    }
    // Release names put the year after the title and the tags after the year.
    let year = tokens.iter().position(|t| {
        t.len() == 4
            && (t.starts_with("19") || t.starts_with("20"))
            && t.chars().all(|c| c.is_ascii_digit())
    });
    let dub_word = tokens
        .iter()
        .any(|t| matches!(*t, "dub" | "dubbed" | "dual" | "multi" | "dl"));
    let named = tokens
        .iter()
        .enumerate()
        .any(|(i, t)| names.iter().any(|w| is(t, w)) && (dub_word || year.is_some_and(|y| i > y)));
    named.then(|| base_lang(language))
}

/// Whether this session already started a title at the volume chosen in Settings.
static STARTING_VOLUME_SET: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// `file_name`: the file (or the add-on's name for the link), used to tell a local dub apart.
fn apply_player_prefs(
    state: &Shared<'_>,
    player: &crate::player::SharedPlayer,
    file_name: Option<&str>,
) {
    let prefs = player_prefs(state);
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
    let audio = prefs.audio_langs.clone().filter(|s| !s.trim().is_empty());
    set(
        "alang",
        audio.as_deref().map(str::trim).unwrap_or(default_langs),
    );
    let choice = subs_choice(state);
    set("slang", &sub_langs_for(&prefs, &choice, &language));
    // Explicit "auto" undoes a previous title's "subtitles off". The profile's own last choice
    // wins over the setting; the setting decides until the profile picks something.
    // A dub in the subtitle language (untagged audio, so mpv can't tell) needs no subtitles:
    // otherwise mpv switches on the file's own subtitles in that language.
    let dub = dubbed_hint(file_name, &language);
    let off = match &choice {
        SubsChoice::Off => true,
        SubsChoice::On(l) => {
            let wanted = if l.is_empty() {
                base_lang(&language)
            } else {
                base_lang(l)
            };
            dub.as_deref() == Some(wanted.as_str())
        }
        SubsChoice::Unset => prefs.subs_off == Some(true) || dub.is_some(),
    };
    set("sid", if off { "no" } else { "auto" });
    // mpv's default turns on subtitles even when they match the audio (English subtitles on
    // an English film, Portuguese ones on a dub). Like Netflix, only forced ones (signs,
    // foreign-language lines) show in that case.
    #[cfg(not(target_os = "android"))]
    set("subs-with-matching-audio", "forced");
    // A track picked by hand in the last title must not carry over (it may not even exist here).
    set("aid", "auto");
    set(
        "sub-scale",
        &format!("{:.2}", prefs.sub_scale.unwrap_or(1.0).clamp(0.5, 2.5)),
    );
    let color = prefs
        .sub_color
        .filter(|c| {
            c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|h| h.is_ascii_hexdigit())
        })
        .unwrap_or_else(|| "#FFFFFF".into());
    set("sub-color", &color);
    set(
        "sub-bold",
        if prefs.sub_bold == Some(true) {
            "yes"
        } else {
            "no"
        },
    );
    set(
        "sub-pos",
        &prefs.sub_pos.unwrap_or(100).clamp(50, 100).to_string(),
    );
    match prefs.sub_style.as_deref() {
        // Every branch sets every property, so one style never leaks into the next.
        Some("box") => {
            set("sub-border-style", "background-box");
            set("sub-back-color", "#B0000000");
            set("sub-border-size", "3");
            set("sub-shadow-offset", "0");
            set("sub-shadow-color", "#00000000");
        }
        Some("shadow") => {
            set("sub-border-style", "outline-and-shadow");
            set("sub-back-color", "#00000000");
            set("sub-border-size", "0");
            set("sub-shadow-offset", "3");
            set("sub-shadow-color", "#C0000000");
        }
        _ => {
            set("sub-border-style", "outline-and-shadow");
            set("sub-back-color", "#00000000");
            set("sub-border-size", "3");
            set("sub-shadow-offset", "1");
            set("sub-shadow-color", "#80000000");
        }
    }
    set(
        "hwdec",
        if prefs.hwdec == Some(false) {
            "no"
        } else {
            "auto-safe"
        },
    );
    // The starting volume applies once per session; after that the volume the person set in
    // the player carries on to the next episode and to source switches. Counted per session,
    // not per player: the page creates the player (subtitle margin) before the first play.
    if let Some(v) = prefs.volume
        && !STARTING_VOLUME_SET.swap(true, std::sync::atomic::Ordering::SeqCst)
    {
        set("volume", &v.min(130).to_string());
    }
    set(
        "af",
        if prefs.normalize == Some(true) {
            "lavfi=[dynaudnorm=f=150:g=15:p=0.6]"
        } else {
            ""
        },
    );
}

#[tauri::command]
pub async fn play(
    app: AppHandle,
    state: Shared<'_>,
    request: PlayRequest,
) -> CmdResult<PlaybackInfo> {
    use std::sync::atomic::Ordering;
    let generation = state.play_gen.fetch_add(1, Ordering::SeqCst) + 1;
    let stream = &request.stream;
    // Season packs: which file is this episode. The torrent playing now stays open until the
    // new one is ready, so the next episode of the same pack carries on with the same torrent.
    let hint = FileHint {
        name: stream.behavior_hints.filename.clone(),
        episode: request.video_id.as_deref().and_then(season_episode),
    };

    let (url, info_hash, file_name) = match stream.source() {
        StreamSource::Http(url) if web_url(url) => {
            (url.to_owned(), None, stream.behavior_hints.filename.clone())
        }
        StreamSource::Http(_) => return Err("no_playable_source".into()),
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
                .open(&source, &hint)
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
                .open(&source, &hint)
                .await
                .map_err(err)?;
            (opened.url, Some(opened.info_hash), Some(opened.file_name))
        }
        StreamSource::YouTube(_) => return Err("youtube_unsupported".into()),
        StreamSource::External(url) => return Err(format!("external link: {url}")),
        StreamSource::Unsupported => return Err("no_playable_source".into()),
    };
    // Checked and swapped under one lock, so a stop arriving meanwhile either cancels this
    // attempt or releases what it opened.
    let (to_close, cancelled) = {
        let mut active = state.active_torrent.lock().unwrap();
        if state.play_gen.load(Ordering::SeqCst) != generation {
            // The player moved on while this source was connecting (skipped or stopped).
            (info_hash.clone(), true)
        } else {
            (std::mem::replace(&mut *active, info_hash.clone()), false)
        }
    };
    // Each open is matched by one close; the engine deletes a torrent nobody holds.
    if let (Some(hash), Some(engine)) = (to_close, state.running_engine())
        && let Err(e) = engine.close(&hash).await
    {
        tracing::warn!(error = %e, "closing torrent failed");
    }
    if cancelled {
        return Err("cancelled".into());
    }

    let player = state.player(&app).map_err(err)?;
    // The file's name (or what the add-on calls the link) tells a local dub apart.
    let name = file_name
        .clone()
        .or_else(|| stream.behavior_hints.filename.clone())
        .or_else(|| {
            let parts: Vec<&str> = [stream.name.as_deref(), stream.title.as_deref()]
                .into_iter()
                .flatten()
                .collect();
            (!parts.is_empty()).then(|| parts.join(" "))
        });
    apply_player_prefs(&state, &player, name.as_deref());
    {
        // Still the current attempt? Checked together with the load, under the lock a stop
        // also takes, so a stop can't land in between and leave this video playing after it.
        // (A newer play swaps in its own torrent and releases this one.)
        let _turn = state.play_lock.lock().unwrap();
        if state.play_gen.load(Ordering::SeqCst) != generation {
            return Err("cancelled".into());
        }
        // The add-on's headers (often a debrid key) go with this file only. Set under the
        // lock: other add-ons' subtitles clear them under it too (see add_addon_subtitles).
        player
            .set_property("http-header-fields", &header_fields(stream))
            .map_err(err)?;
        // mpv carries `pause` over from the previous file (and keep-open pauses at the end),
        // so a new title would otherwise open frozen on its first frame.
        let _ = player.set_property("pause", "no");
        player.load(&url, request.resume_at).map_err(err)?;
    }
    // Subtitles go on once the new file is loaded: `loadfile` returns before that, and a
    // `sub-add` sent right away lands on the file being replaced and is lost with it.
    let stream_subs: Vec<(String, String)> = stream
        .subtitles
        .iter()
        .filter(|s| web_url(&s.url))
        .map(|s| (s.url.clone(), s.lang.clone()))
        .collect();
    let addon_query = request.kind.clone().zip(request.video_id.clone());
    if !stream_subs.is_empty() || addon_query.is_some() {
        let handle = app.clone();
        let name = name.clone();
        let loaded_url = url.clone();
        tauri::async_runtime::spawn(async move {
            let state = handle.state::<crate::state::AppState>();
            let Ok(player) = state.player(&handle) else {
                return;
            };
            if !wait_until_loaded(&state, &player, generation, &loaded_url).await {
                return;
            }
            for (url, lang) in &stream_subs {
                let _ = player.command(&["sub-add", url, "auto", lang, lang]);
            }
            if let Some((kind, video_id)) = addon_query {
                add_addon_subtitles(handle.clone(), generation, kind, video_id, name, loaded_url)
                    .await;
            }
        });
    }
    Ok(PlaybackInfo {
        url,
        info_hash,
        file_name,
    })
}

/// Subtitles from subtitle addons (OpenSubtitles and others), added while the video already
/// plays so a slow addon never delays the picture. The person's subtitle languages come
/// first; one of those is switched on when the video has no subtitle selected.
/// Wait (up to a minute: torrents can take a while) until the player has `url` loaded, for
/// this attempt. Right after `loadfile` the player still reports the previous file, so its
/// duration alone would say "loaded" too early.
async fn wait_until_loaded(
    state: &crate::state::AppState,
    player: &crate::player::SharedPlayer,
    generation: u64,
    url: &str,
) -> bool {
    use std::sync::atomic::Ordering;
    for _ in 0..120 {
        if state.play_gen.load(Ordering::SeqCst) != generation {
            return false;
        }
        // Players that don't report the path (Android) open files synchronously.
        let path = player.get("path").await.ok().flatten();
        if path.as_deref().is_none_or(|p| p == url)
            && player.get("duration").await.ok().flatten().is_some()
        {
            return true;
        }
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }
    false
}

async fn add_addon_subtitles(
    app: AppHandle,
    generation: u64,
    kind: String,
    video_id: String,
    file_name: Option<String>,
    loaded_url: String,
) {
    use std::sync::atomic::Ordering;
    use std::time::Duration;
    use tutio_core::Resource;

    let state = app.state::<crate::state::AppState>();
    let addons: Vec<Addon> = state
        .enabled_addons()
        .await
        .into_iter()
        .filter(|a| a.supports(Resource::Subtitles, &kind, &video_id))
        .collect();
    if addons.is_empty() {
        return;
    }
    let prefs = player_prefs(&state);
    let language = state
        .store
        .lock()
        .unwrap()
        .setting("language")
        .ok()
        .flatten()
        .unwrap_or_default();
    let choice = subs_choice(&state);
    let mut wanted: Vec<String> = sub_langs_for(&prefs, &choice, &language)
        .split(',')
        .map(|l| l.trim().to_lowercase())
        .filter(|l| !l.is_empty())
        .collect();
    // Choices saved before "pob" moved up still list it after European Portuguese.
    if let (Some(br), Some(pob)) = (
        wanted.iter().position(|l| l == "pt-br"),
        wanted.iter().position(|l| l == "pob"),
    ) && pob > br + 1
    {
        let code = wanted.remove(pob);
        wanted.insert(br + 1, code);
    }

    // `sub-add` needs the file loaded; torrents can take a while to start.
    let Ok(player) = state.player(&app) else {
        return;
    };
    if !wait_until_loaded(&state, &player, generation, &loaded_url).await {
        return;
    }
    // What mpv chose on its own (embedded tracks). If this changes while the addons answer,
    // the person picked something in the menu and their choice stands.
    let sid_at_load = player.get("sid").await.ok().flatten();

    let client = state.client.clone();
    let extra: Vec<(&str, &str)> = file_name
        .as_deref()
        .map(|f| vec![("filename", f)])
        .unwrap_or_default();
    let answers = futures::future::join_all(addons.iter().map(|a| {
        tokio::time::timeout(
            Duration::from_secs(10),
            client.subtitles(a, &kind, &video_id, &extra),
        )
    }))
    .await;
    let mut seen = std::collections::HashSet::new();
    // Each subtitle keeps the name of the add-on it came from, shown in the player menu.
    let mut subs: Vec<(usize, &str, tutio_core::types::Subtitle)> = answers
        .into_iter()
        .zip(addons.iter())
        .filter_map(|(r, a)| Some((a.manifest.name.as_str(), r.ok()?.ok()?)))
        .flat_map(|(name, list)| list.into_iter().map(move |s| (name, s)))
        .filter(|(_, s)| web_url(&s.url) && seen.insert(s.url.clone()))
        .map(|(name, s)| {
            let rank = wanted
                .iter()
                .position(|w| *w == s.lang.to_lowercase())
                .unwrap_or(usize::MAX);
            (rank, name, s)
        })
        .collect();
    subs.sort_by_key(|(rank, _, _)| *rank);
    // A few per language is plenty; hundreds would only clutter the menu.
    let mut per_lang: std::collections::HashMap<String, usize> = Default::default();
    subs.retain(|(_, _, s)| {
        let n = per_lang.entry(s.lang.to_lowercase()).or_default();
        *n += 1;
        *n <= 3
    });
    subs.truncate(24);
    if subs.is_empty() || state.play_gen.load(Ordering::SeqCst) != generation {
        return;
    }

    let sid_now = player.get("sid").await.ok().flatten();
    let untouched = sid_now == sid_at_load;
    let none_selected = matches!(sid_now.as_deref(), None | Some("no") | Some("auto"));
    // No subtitles needed when the audio is already in that language (English film, English
    // speaker). Untagged audio is usually the English original, unless the file is named as a
    // local dub.
    let audio = player
        .get("current-tracks/audio/lang")
        .await
        .ok()
        .flatten()
        .filter(|l| !l.trim().is_empty() && !matches!(l.trim(), "und" | "unknown"))
        .map(|l| base_lang(&l))
        .or_else(|| dubbed_hint(file_name.as_deref(), &language))
        .unwrap_or_else(|| "en".into());
    let wants_subs = match &choice {
        SubsChoice::Off => false,
        SubsChoice::On(_) => true,
        SubsChoice::Unset => prefs.subs_off != Some(true),
    };
    let mut select = wants_subs && untouched && none_selected;
    // Only the person's own language is switched on: English (the list's fallback) on a
    // Portuguese dub would be noise.
    // mpv sends its `http-header-fields` with every request, subtitles included: the video
    // add-on's headers (a debrid key, a cookie) must not reach other add-ons' servers. The
    // video is already open with them, so they go now, unless a newer play has started.
    {
        let _turn = state.play_lock.lock().unwrap();
        if state.play_gen.load(std::sync::atomic::Ordering::SeqCst) != generation {
            return;
        }
        let _ = player.set_property("http-header-fields", "");
    }
    let top = wanted.first().map(|w| base_lang(w));
    for (_rank, addon_name, s) in &subs {
        let lang = base_lang(&s.lang);
        let flag = if select && Some(&lang) == top.as_ref() && lang != audio {
            select = false;
            "select"
        } else {
            "auto"
        };
        let _ = player.command(&["sub-add", &s.url, flag, addon_name, &s.lang]);
    }
}

/// "eng", "en-US" and "en" are the same language; so are "por", "pob" and "pt-BR".
fn base_lang(code: &str) -> String {
    let c = code.trim().to_lowercase();
    let head = c.split(['-', '_']).next().unwrap_or("");
    let two = match head {
        "eng" => "en",
        "por" | "pob" | "pb" => "pt",
        "spa" | "spl" | "spn" => "es",
        "fre" | "fra" => "fr",
        "ger" | "deu" => "de",
        "ita" => "it",
        "jpn" => "ja",
        "kor" => "ko",
        "chi" | "zho" => "zh",
        "rus" => "ru",
        "dut" | "nld" => "nl",
        "pol" => "pl",
        "tur" => "tr",
        "ara" => "ar",
        other => other,
    };
    two.to_owned()
}

#[tauri::command]
pub fn player_command(app: AppHandle, state: Shared<'_>, args: Vec<String>) -> CmdResult<()> {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    if !allowed_command(&args) {
        return Err("player_command_refused".into());
    }
    state.player(&app).map_err(err)?.command(&args).map_err(err)
}

/// The page may only ask the player for what its controls do. mpv itself can run programs
/// (`run`, `subprocess`), load scripts or read files, so nothing else goes through.
fn allowed_command(args: &[&str]) -> bool {
    let number = |v: &str| v.parse::<f64>().is_ok_and(f64::is_finite);
    match args {
        ["cycle", "pause" | "mute"] | ["stop"] => true,
        ["seek", amount] => number(amount),
        ["seek", amount, "relative" | "absolute" | "absolute-percent"] => number(amount),
        _ => false,
    }
}

/// Properties the page may set; the rest (scripts, input, network options...) stay Tutio's.
fn allowed_property(name: &str) -> bool {
    matches!(
        name,
        "volume"
            | "mute"
            | "pause"
            | "speed"
            | "aid"
            | "sid"
            | "fullscreen"
            | "brightness"
            | "sub-margin-y"
            | "time-pos"
    )
}

/// Only web addresses reach the player. A `file:` path or a Windows share (`\\host\share`)
/// from an add-on would make the system open local files or connect to a remote SMB server
/// (and hand it the Windows password hash).
fn web_url(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
}

#[tauri::command]
pub fn player_set(app: AppHandle, state: Shared<'_>, name: String, value: String) -> CmdResult<()> {
    if !allowed_property(&name) {
        return Err("player_command_refused".into());
    }
    state
        .player(&app)
        .map_err(err)?
        .set_property(&name, &value)
        .map_err(err)
}

#[tauri::command]
pub async fn player_stop(app: AppHandle, state: Shared<'_>) -> CmdResult<()> {
    // The torrent is let go even if the player refuses to stop.
    let stopped = {
        let _turn = state.play_lock.lock().unwrap();
        state
            .play_gen
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let player = state.player.lock().unwrap().clone();
        player.map(|p| p.command(&["stop"]))
    };
    release_torrent(&state).await;
    if let Some(Err(e)) = stopped {
        return Err(err(e));
    }
    // Leaving the player is when "where I stopped" matters most to other devices.
    if state.sync_session.lock().unwrap().is_some() {
        spawn_sync(&app);
    }
    Ok(())
}

#[tauri::command]
pub fn torrent_stats(state: Shared<'_>) -> Option<serde_json::Value> {
    let hash = state.active_torrent.lock().unwrap().clone()?;
    state.running_engine()?.stats(&hash)
}

// ---- cloud sync -----------------------------------------------------------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncInfo {
    /// A backend is configured (official build or self-hosted).
    available: bool,
    email: Option<String>,
    last_sync: Option<i64>,
    error: Option<String>,
    /// Self-hosted backend URL, when one is set.
    custom_url: Option<String>,
}

#[tauri::command]
pub fn sync_status(state: Shared<'_>) -> SyncInfo {
    // One lock at a time: holding several here could deadlock with `save_session`.
    let status = state.sync_status.lock().unwrap().clone();
    let available = state.cloud.lock().unwrap().is_some();
    let email = state
        .sync_session
        .lock()
        .unwrap()
        .as_ref()
        .map(|s| s.email.clone());
    let custom_url = state
        .store
        .lock()
        .unwrap()
        .setting("sync.url")
        .ok()
        .flatten()
        .filter(|u| !u.is_empty());
    SyncInfo {
        available,
        email,
        last_sync: status.last_sync,
        error: status.error,
        custom_url,
    }
}

fn save_session(state: &crate::state::AppState, session: Option<&tutio_core::sync::Session>) {
    let store = state.store.lock().unwrap();
    let value = session
        .and_then(|s| serde_json::to_string(s).ok())
        .unwrap_or_default();
    let _ = store.set_setting("sync.session", &value);
    *state.sync_session.lock().unwrap() = session.cloned();
}

/// One full sync cycle (refreshing the session if needed). Safe to call from anywhere:
/// cycles are serialised and failures are recorded, never thrown at the UI loop.
pub async fn run_sync(app: &AppHandle) -> anyhow::Result<tutio_core::sync::SyncReport> {
    let state = app.state::<crate::state::AppState>();
    let _guard = state.sync_lock.lock().await;
    let cloud = state
        .cloud
        .lock()
        .unwrap()
        .clone()
        .ok_or_else(|| anyhow::anyhow!("sync_unavailable"))?;
    let mut session = state
        .sync_session
        .lock()
        .unwrap()
        .clone()
        .ok_or_else(|| anyhow::anyhow!("sync_signed_out"))?;
    let http = state.client.http().clone();
    if session.needs_refresh() {
        match cloud.refresh(&http, &session).await {
            Ok(fresh) => {
                session = fresh;
                save_session(&state, Some(&session));
            }
            Err(e) => {
                state.sync_status.lock().unwrap().error = Some(e.to_string());
                return Err(e.into());
            }
        }
    }
    let result = tutio_core::sync::sync_once(&http, &cloud, &session, &state.store).await;
    match result {
        Ok(outcome) => {
            let report = outcome.report;
            // Add-ons installed on another device: fetch their manifests here. One that
            // fails stays pending and is tried again on the next sync.
            let mut installed = 0;
            for row in &outcome.install {
                if let Ok(addon) = state.client.install(&row.transport_url).await {
                    let store = state.store.lock().unwrap();
                    let _ = store.upsert_addon(&addon);
                    let _ = store.adopt_synced_addon(row);
                    let _ = store.drop_pending_addon(&session.user_id, &row.transport_url);
                    installed += 1;
                }
            }
            let _ = state.reload_addons().await;
            let switched = state.ensure_active_profile();
            {
                let mut status = state.sync_status.lock().unwrap();
                status.last_sync = Some(
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_secs() as i64)
                        .unwrap_or_default(),
                );
                status.error = None;
            }
            if report.pulled > 0 || installed > 0 || switched {
                let _ = app.emit("sync-changed", report);
            }
            if let Some(e) = outcome.push_error {
                tracing::warn!(error = %e, "sync push failed");
                state.sync_status.lock().unwrap().error = Some(e.to_string());
                return Err(e.into());
            }
            Ok(report)
        }
        Err(e) => {
            tracing::warn!(error = %e, "sync failed");
            state.sync_status.lock().unwrap().error = Some(e.to_string());
            Err(e.into())
        }
    }
}

/// Kick a sync in the background (after playback, sign-in, ...).
pub fn spawn_sync(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let _ = run_sync(&app).await;
    });
}

async fn start_session(
    app: &AppHandle,
    state: &Shared<'_>,
    server: &tutio_core::sync::Cloud,
    session: tutio_core::sync::Session,
    locale: Option<&str>,
) -> CmdResult<SyncInfo> {
    if let Some(locale) = locale {
        let http = state.client.http().clone();
        server.set_locale(&http, &session, locale).await;
    }
    {
        // Not while a sign-out, an account deletion or a server switch is running: those
        // would clear this session or mix it with the other server's data.
        let _guard = state.sync_lock.lock().await;
        let current = state.cloud.lock().unwrap().as_ref().map(|c| c.url.clone());
        if current.as_deref() != Some(server.url.as_str()) {
            return Err("sync_unavailable".into());
        }
        // Upload everything this device has; the pull merges in what the account holds.
        state.store.lock().unwrap().mark_all_dirty().map_err(err)?;
        save_session(state, Some(&session));
    }
    let _ = run_sync(app).await;
    Ok(sync_status(state.clone()))
}

/// Start an account. `None`: a code was emailed, finish with `sync_confirm_sign_up` (the
/// answer is the same when the address already has an account, and then no email comes).
/// `Some`: an older server made the account at once and this device is signed in.
#[tauri::command]
pub async fn sync_sign_up(
    app: AppHandle,
    state: Shared<'_>,
    email: String,
    password: String,
    locale: Option<String>,
) -> CmdResult<Option<SyncInfo>> {
    if password.chars().count() < 8 {
        return Err("sync_weak_password".into());
    }
    let cloud = state
        .cloud
        .lock()
        .unwrap()
        .clone()
        .ok_or("sync_unavailable")?;
    let http = state.client.http().clone();
    let started = cloud
        .sign_up(
            &http,
            email.trim(),
            &password,
            locale.as_deref().unwrap_or("en"),
        )
        .await
        .map_err(err)?;
    match started {
        tutio_core::sync::SignUp::CodeSent => Ok(None),
        tutio_core::sync::SignUp::SignedIn(session) => {
            start_session(&app, &state, &cloud, session, None)
                .await
                .map(Some)
        }
    }
}

/// Finish an account with the emailed code and the password chosen at sign-up.
#[tauri::command]
pub async fn sync_confirm_sign_up(
    app: AppHandle,
    state: Shared<'_>,
    email: String,
    code: String,
    password: String,
    locale: Option<String>,
) -> CmdResult<SyncInfo> {
    let cloud = state
        .cloud
        .lock()
        .unwrap()
        .clone()
        .ok_or("sync_unavailable")?;
    let http = state.client.http().clone();
    let session = cloud
        .confirm_sign_up(&http, email.trim(), &code, &password)
        .await
        .map_err(err)?;
    start_session(&app, &state, &cloud, session, locale.as_deref()).await
}

#[tauri::command]
pub async fn sync_sign_in(
    app: AppHandle,
    state: Shared<'_>,
    email: String,
    password: String,
    locale: Option<String>,
) -> CmdResult<SyncInfo> {
    let cloud = state
        .cloud
        .lock()
        .unwrap()
        .clone()
        .ok_or("sync_unavailable")?;
    let http = state.client.http().clone();
    let session = cloud
        .sign_in(&http, email.trim(), &password)
        .await
        .map_err(err)?;
    start_session(&app, &state, &cloud, session, locale.as_deref()).await
}

/// "Forgot password": email a one-time code to the address.
#[tauri::command]
pub async fn sync_request_reset(state: Shared<'_>, email: String) -> CmdResult<()> {
    let cloud = state
        .cloud
        .lock()
        .unwrap()
        .clone()
        .ok_or("sync_unavailable")?;
    let http = state.client.http().clone();
    cloud
        .request_password_reset(&http, email.trim())
        .await
        .map_err(err)
}

/// Set a new password with the emailed code; signs this device in.
#[tauri::command]
pub async fn sync_reset_password(
    app: AppHandle,
    state: Shared<'_>,
    email: String,
    code: String,
    password: String,
    locale: Option<String>,
) -> CmdResult<SyncInfo> {
    if password.chars().count() < 8 {
        return Err("sync_weak_password".into());
    }
    let cloud = state
        .cloud
        .lock()
        .unwrap()
        .clone()
        .ok_or("sync_unavailable")?;
    let http = state.client.http().clone();
    let session = cloud
        .reset_password(&http, email.trim(), &code, &password)
        .await
        .map_err(err)?;
    start_session(&app, &state, &cloud, session, locale.as_deref()).await
}

#[tauri::command]
pub async fn sync_now(app: AppHandle) -> CmdResult<tutio_core::sync::SyncReport> {
    run_sync(&app).await.map_err(err)
}

/// Stop syncing on this device, like signing out of Netflix or Stremio: the account's profiles,
/// library and history leave the device (the account keeps them), so the next account to sign
/// in here starts clean. Pending changes are sent first; when that fails the call returns
/// `sync_unsent` and the UI asks before calling again with `force`.
#[tauri::command]
pub async fn sync_sign_out(
    app: AppHandle,
    state: Shared<'_>,
    default_name: Option<String>,
    force: Option<bool>,
) -> CmdResult<()> {
    if state.sync_session.lock().unwrap().is_none() {
        return Ok(());
    }
    let sent = tokio::time::timeout(std::time::Duration::from_secs(15), run_sync(&app)).await;
    if !matches!(sent, Ok(Ok(_))) && force != Some(true) {
        return Err("sync_unsent".into());
    }
    // No other sync may run while the account's data is being removed.
    let _guard = state.sync_lock.lock().await;
    let cloud = state.cloud.lock().unwrap().clone();
    let session = state.sync_session.lock().unwrap().clone();
    if let (Some(c), Some(s)) = (cloud, session) {
        c.sign_out(&state.client.http().clone(), &s).await;
    }
    save_session(&state, None);
    *state.sync_status.lock().unwrap() = crate::state::SyncStatus::default();
    let name = default_name
        .map(|n| n.trim().to_owned())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "Me".into());
    state
        .store
        .lock()
        .unwrap()
        .forget_account(
            &name,
            &[tutio_core::CINEMETA_URL, tutio_core::OPENSUBTITLES_URL],
        )
        .map_err(err)?;
    *state.profile.lock().unwrap() = tutio_core::store::DEFAULT_PROFILE;
    let _ = state.reload_addons().await;
    let _ = app.emit("addons-changed", ());
    let _ = app.emit("sync-changed", ());
    Ok(())
}

/// Delete the cloud account and its data. Local data on this device is kept.
#[tauri::command]
pub async fn sync_delete_account(state: Shared<'_>) -> CmdResult<()> {
    let _guard = state.sync_lock.lock().await;
    let cloud = state
        .cloud
        .lock()
        .unwrap()
        .clone()
        .ok_or("sync_unavailable")?;
    let session = state
        .sync_session
        .lock()
        .unwrap()
        .clone()
        .ok_or("sync_signed_out")?;
    let http = state.client.http().clone();
    let session = if session.needs_refresh() {
        let fresh = cloud.refresh(&http, &session).await.map_err(err)?;
        // The old refresh token is spent: keep the new one in case deleting fails.
        save_session(&state, Some(&fresh));
        fresh
    } else {
        session
    };
    cloud.delete_account(&http, &session).await.map_err(err)?;
    save_session(&state, None);
    *state.sync_status.lock().unwrap() = crate::state::SyncStatus::default();
    Ok(())
}

/// Point sync at a self-hosted Supabase (empty values go back to the official backend).
#[tauri::command]
pub async fn sync_configure(state: Shared<'_>, url: String, key: String) -> CmdResult<SyncInfo> {
    {
        // Not while a sign-in is saving its session (see start_session).
        let _guard = state.sync_lock.lock().await;
        // The data on this device belongs to the signed-in account; moving it to another
        // server would copy it there. Sign out first (which clears it), then switch.
        if state.sync_session.lock().unwrap().is_some() {
            return Err("sync_sign_out_first".into());
        }
        let store = state.store.lock().unwrap();
        store.set_setting("sync.url", url.trim()).map_err(err)?;
        store.set_setting("sync.key", key.trim()).map_err(err)?;
        *state.cloud.lock().unwrap() = crate::state::cloud_config(&store);
        drop(store);
        save_session(&state, None);
    }
    Ok(sync_status(state))
}

#[cfg(test)]
mod subtitle_tests {
    use super::*;

    #[test]
    fn the_page_cannot_touch_device_secrets() {
        for key in ["sync.session", "sync.url", "sync.key", "active_profile"] {
            assert!(!page_may_use_setting(key), "{key}");
        }
        assert!(page_may_use_setting("player"));
        assert!(page_may_use_setting("account.owner"));
    }

    #[test]
    fn a_wrong_field_keeps_the_other_player_prefs() {
        let p =
            parse_player_prefs(r#"{"volume":"loud","subScale":1.5,"quality":"8k","subsOff":true}"#);
        assert_eq!(p.volume, None);
        assert_eq!(p.sub_scale, Some(1.5));
        assert!(p.quality.is_none());
        assert_eq!(p.subs_off, Some(true));
    }

    #[test]
    fn unknown_fields_are_ignored() {
        let p = parse_player_prefs(r#"{"newThing":1,"hwdec":false}"#);
        assert_eq!(p.hwdec, Some(false));
    }

    #[test]
    fn broken_json_gives_defaults() {
        let p = parse_player_prefs("{");
        assert_eq!(p.volume, None);
        assert_eq!(p.hwdec, None);
        assert!(p.quality.is_none());
    }

    #[test]
    fn the_page_only_gets_the_player_commands_it_uses() {
        assert!(allowed_command(&["cycle", "pause"]));
        assert!(allowed_command(&["seek", "-10", "relative"]));
        assert!(allowed_command(&["seek", "1234.5", "absolute"]));
        assert!(allowed_command(&["stop"]));
        assert!(!allowed_command(&["run", "cmd.exe"]));
        assert!(!allowed_command(&["subprocess", "calc"]));
        assert!(!allowed_command(&["loadfile", "C:/Windows/win.ini"]));
        assert!(!allowed_command(&["seek", "NaN", "absolute"]));
        assert!(!allowed_command(&["seek", "10", "exact; run x"]));
        assert!(allowed_property("volume"));
        assert!(!allowed_property("scripts"));
        assert!(!allowed_property("input-ipc-server"));
    }

    #[test]
    fn only_web_addresses_reach_the_player() {
        assert!(web_url("https://debrid.example/f.mkv"));
        assert!(web_url("HTTP://127.0.0.1:1234/x"));
        assert!(!web_url("\\\\evil.example\\share\\x.mkv"));
        assert!(!web_url("file:///C:/Windows/win.ini"));
        assert!(!web_url("smb://host/x"));
        assert!(!web_url("C:/Users/x.mkv"));
    }

    #[test]
    fn dub_names_count_as_local_audio() {
        assert_eq!(
            dubbed_hint(Some("Filme.2024.1080p.DUBLADO.mkv"), "pt-BR").as_deref(),
            Some("pt")
        );
        assert_eq!(
            dubbed_hint(Some("Serie.S01E01.DUAL.Audio.mkv"), "pt-BR").as_deref(),
            Some("pt")
        );
        assert_eq!(dubbed_hint(Some("Movie.2024.1080p.WEB.mkv"), "pt-BR"), None);
        // "dub" only as a whole word: "Dubai" is not a dub.
        assert_eq!(dubbed_hint(Some("Dubai.Nights.2024.mkv"), "pt-BR"), None);
        assert_eq!(
            dubbed_hint(Some("Pelicula.LATINO.mkv"), "es").as_deref(),
            Some("es")
        );
        assert_eq!(dubbed_hint(None, "pt-BR"), None);
        assert_eq!(dubbed_hint(Some("Movie.DUAL.mkv"), "en"), None);
    }

    /// A language's name in the title itself ("French Kiss") is not a dub; after the year
    /// (where release names put their tags) or next to a dub marker it is.
    #[test]
    fn a_language_in_a_title_is_not_a_dub() {
        assert_eq!(dubbed_hint(Some("French Kiss 1995 1080p"), "fr"), None);
        assert_eq!(dubbed_hint(Some("German.Shepherd.2019.mkv"), "de"), None);
        assert_eq!(
            dubbed_hint(Some("Movie DUAL Audio French Dub"), "fr").as_deref(),
            Some("fr")
        );
        assert_eq!(
            dubbed_hint(Some("Film.2019.German.DL.1080p.mkv"), "de").as_deref(),
            Some("de")
        );
        assert_eq!(
            dubbed_hint(Some("Film.2019.TRUEFRENCH.mkv"), "fr").as_deref(),
            Some("fr")
        );
    }

    #[test]
    fn only_the_owner_renames_the_main_profile() {
        assert!(may_edit_profile(true, true));
        assert!(may_edit_profile(true, false));
        assert!(may_edit_profile(false, false));
        assert!(!may_edit_profile(false, true));
    }

    #[test]
    fn the_profiles_last_language_comes_first() {
        let prefs = PlayerPrefs::default();
        assert_eq!(sub_langs_for(&prefs, &SubsChoice::Unset, "en"), "en,eng");
        assert_eq!(
            sub_langs_for(&prefs, &SubsChoice::On("spa".into()), "en"),
            "spa,en,eng"
        );
        assert_eq!(
            sub_langs_for(&prefs, &SubsChoice::On(String::new()), "en"),
            "en,eng"
        );
        assert_eq!(sub_langs_for(&prefs, &SubsChoice::Off, "en"), "en,eng");
    }
}

/// Season and episode from a Stremio video id (`tt0944947:1:2`).
fn season_episode(video_id: &str) -> Option<(u32, u32)> {
    let mut parts = video_id.rsplitn(3, ':');
    let episode = parts.next()?.parse().ok()?;
    let season = parts.next()?.parse().ok()?;
    parts.next()?;
    Some((season, episode))
}

#[cfg(test)]
mod torrent_tests {
    use super::season_episode;

    #[test]
    fn reads_season_and_episode_from_the_video_id() {
        assert_eq!(season_episode("tt0944947:1:2"), Some((1, 2)));
        assert_eq!(season_episode("kitsu:1376:12"), Some((1376, 12)));
        assert_eq!(season_episode("tt0111161"), None);
        assert_eq!(season_episode("kitsu:12"), None);
    }
}
