//! Cloud sync: the account (sign-up, sign-in, password reset, sign-out, deletion), the
//! server, and running a sync cycle.

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use super::{CmdResult, err};
use crate::state::Shared;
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
