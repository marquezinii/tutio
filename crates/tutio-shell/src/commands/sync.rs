//! Cloud sync: the account (sign-up, sign-in, password reset, sign-out, deletion), the
//! server, and running a sync cycle.

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use super::{CmdResult, err};
use crate::state::Shared;
use tutio_core::keys;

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
    /// The server stopped accepting this device's sign-in: the person has to sign in again
    /// (which keeps the changes not sent yet). Signing out instead would lose them.
    needs_sign_in: bool,
}

#[tauri::command]
pub fn sync_status(state: Shared<'_>) -> SyncInfo {
    // One lock at a time: holding several here could deadlock with `save_session`.
    let status = state.sync_status.lock().unwrap().clone();
    let cloud_url = state.cloud.lock().unwrap().as_ref().map(|c| c.url.clone());
    let available = cloud_url.is_some();
    let email = state
        .sync_session
        .lock()
        .unwrap()
        .as_ref()
        .map(|s| s.email.clone());
    let custom_set = state
        .setting(keys::SYNC_URL)
        .is_some_and(|u| !u.trim().is_empty());
    // The address actually in use: a self-hosted one that isn't valid leaves sync unavailable
    // (see `cloud_config`), so nothing is shown as if it were.
    let custom_url = cloud_url.filter(|_| custom_set);
    SyncInfo {
        available,
        email,
        last_sync: status.last_sync,
        error: status.error,
        custom_url,
        needs_sign_in: status.needs_sign_in,
    }
}

/// The sync server in use, or `sync_unavailable` when this build has none and Settings names
/// none that is valid.
fn configured_cloud(
    state: &crate::state::AppState,
) -> Result<tutio_core::sync::Cloud, &'static str> {
    state
        .cloud
        .lock()
        .unwrap()
        .clone()
        .ok_or("sync_unavailable")
}

fn save_session(state: &crate::state::AppState, session: Option<&tutio_core::sync::Session>) {
    let store = state.store.lock().unwrap();
    let value = session
        .and_then(|s| serde_json::to_string(s).ok())
        .unwrap_or_default();
    // Kept in memory either way; a failed write only costs the sign-in at the next start.
    if let Err(e) = store.set_setting(keys::SYNC_SESSION, &value) {
        tracing::warn!(error = %e, "the sync session couldn't be saved: signed out at the next start");
    }
    *state.sync_session.lock().unwrap() = session.cloned();
}

/// One full sync cycle (refreshing the session if needed). Safe to call from anywhere:
/// cycles are serialised and failures are recorded, never thrown at the UI loop.
pub async fn run_sync(app: &AppHandle) -> anyhow::Result<tutio_core::sync::SyncReport> {
    let state = app.state::<crate::state::AppState>();
    let _guard = state.sync_lock.lock().await;
    let cloud = configured_cloud(&state).map_err(anyhow::Error::msg)?;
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
                state.sync_status.lock().unwrap().failed(&e);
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
                    // Only an add-on actually saved leaves the waiting list: otherwise it would
                    // never be tried again.
                    if let Err(e) = store.upsert_addon(&addon) {
                        tracing::warn!(error = %e, "a synced add-on couldn't be saved: it waits for the next sync");
                        continue;
                    }
                    let _ = store.adopt_synced_addon(row);
                    let _ = store.drop_pending_addon(&session.user_id, &row.transport_url);
                    installed += 1;
                }
            }
            let _ = state.reload_addons().await;
            let switched = state.ensure_active_profile();
            state.sync_status.lock().unwrap().succeeded(
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs() as i64)
                    .unwrap_or_default(),
            );
            // Same as after signing out: no payload, screens just load again.
            if report.pulled > 0 || installed > 0 || switched {
                let _ = app.emit("sync-changed", ());
            }
            if let Some(e) = outcome.push_error {
                tracing::warn!(error = %e, "sync push failed");
                state.sync_status.lock().unwrap().failed(&e);
                return Err(e.into());
            }
            Ok(report)
        }
        Err(e) => {
            tracing::warn!(error = %e, "sync failed");
            state.sync_status.lock().unwrap().failed(&e);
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

/// What a sign-in means for the data on this device.
#[derive(Debug, PartialEq)]
enum Joining {
    /// No account here yet: the device's data joins the account.
    New,
    /// The same account again (the server had dropped this device's session): the data here
    /// is already the account's, and what wasn't sent is still marked to go. Nothing is wiped.
    Again,
    /// Another account while this one is still here: it would get this one's profiles and
    /// history. Signing out first clears them from the device (keeping a copy).
    Other,
}

fn joining(previous_user: Option<&str>, user: &str) -> Joining {
    match previous_user {
        None => Joining::New,
        Some(p) if p == user => Joining::Again,
        Some(_) => Joining::Other,
    }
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
        let previous = state
            .sync_session
            .lock()
            .unwrap()
            .as_ref()
            .map(|s| s.user_id.clone());
        match joining(previous.as_deref(), &session.user_id) {
            Joining::Again => {}
            Joining::Other => return Err("sync_other_account".into()),
            // Upload everything this device has; the pull merges in what the account holds.
            Joining::New => state.store.lock().unwrap().mark_all_dirty().map_err(err)?,
        }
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
    // A kids profile manages no account (R-PROF-10), whichever way it would sign in.
    state.check_manage_device()?;
    if password.chars().count() < 8 {
        return Err("sync_weak_password".into());
    }
    let cloud = configured_cloud(&state)?;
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
    // A kids profile manages no account (R-PROF-10), whichever way it would sign in.
    state.check_manage_device()?;
    let cloud = configured_cloud(&state)?;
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
    // A kids profile manages no account (R-PROF-10), whichever way it would sign in.
    state.check_manage_device()?;
    let cloud = configured_cloud(&state)?;
    let http = state.client.http().clone();
    let session = cloud
        .sign_in(&http, email.trim(), &password)
        .await
        .map_err(err)?;
    start_session(&app, &state, &cloud, session, locale.as_deref()).await
}

/// "Get a code by email instead": email a sign-in code to an account's address (R-SYNC-12).
/// Answers the same for an address without an account.
#[tauri::command]
pub async fn sync_request_code(state: Shared<'_>, email: String) -> CmdResult<()> {
    // A kids profile manages no account (R-PROF-10), whichever way it would sign in.
    state.check_manage_device()?;
    let cloud = configured_cloud(&state)?;
    let http = state.client.http().clone();
    cloud
        .request_sign_in_code(&http, email.trim())
        .await
        .map_err(err)
}

/// Sign this device in with the emailed code.
#[tauri::command]
pub async fn sync_sign_in_code(
    app: AppHandle,
    state: Shared<'_>,
    email: String,
    code: String,
    locale: Option<String>,
) -> CmdResult<SyncInfo> {
    // A kids profile manages no account (R-PROF-10), whichever way it would sign in.
    state.check_manage_device()?;
    let cloud = configured_cloud(&state)?;
    let http = state.client.http().clone();
    let session = cloud
        .sign_in_with_code(&http, email.trim(), &code)
        .await
        .map_err(err)?;
    start_session(&app, &state, &cloud, session, locale.as_deref()).await
}

/// "Forgot password": email a one-time code to the address.
#[tauri::command]
pub async fn sync_request_reset(state: Shared<'_>, email: String) -> CmdResult<()> {
    // A kids profile manages no account (R-PROF-10), whichever way it would sign in.
    state.check_manage_device()?;
    let cloud = configured_cloud(&state)?;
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
    // A kids profile manages no account (R-PROF-10), whichever way it would sign in.
    state.check_manage_device()?;
    if password.chars().count() < 8 {
        return Err("sync_weak_password".into());
    }
    let cloud = configured_cloud(&state)?;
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
    // Signing out leaves a fresh, unlimited profile: not a kids profile's way out.
    state.check_manage_device()?;
    if state.sync_session.lock().unwrap().is_none() {
        return Ok(());
    }
    let sent = tokio::time::timeout(std::time::Duration::from_secs(15), run_sync(&app)).await;
    let unsent = !matches!(sent, Ok(Ok(_)));
    if unsent && force != Some(true) {
        return Err("sync_unsent".into());
    }
    // No other sync may run while the account's data is being removed.
    let _guard = state.sync_lock.lock().await;
    // Everything below leaves the device: keep a full copy in the app's folder first, which
    // "Restore backup" can bring back. Even a sync that went through can leave rows here only
    // (profiles past the account's cap and their history, rows too big for the server). With
    // changes known to be unsent: no copy, no sign-out.
    let copied = state
        .store
        .lock()
        .unwrap()
        .export()
        .map_err(anyhow::Error::from)
        .and_then(|backup| {
            let dir = app.path().app_data_dir()?.join("backups");
            super::backup::save_safety_copy(&dir, "before-sign-out", &backup)
        });
    match copied {
        Ok(path) => tracing::info!(path = %path.display(), "saved a backup before signing out"),
        Err(e) if unsent => return Err(format!("sync_backup_failed: {e}")),
        Err(e) => tracing::warn!(error = %e, "could not save a backup before signing out"),
    }
    let cloud = state.cloud.lock().unwrap().clone();
    let session = state.sync_session.lock().unwrap().clone();
    if let (Some(c), Some(s)) = (cloud, session) {
        c.sign_out(state.client.http(), &s).await;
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
    *state.profile.lock().unwrap() = tutio_core::store::SEEDED_PROFILE;
    let _ = state.reload_addons().await;
    let _ = app.emit("addons-changed", ());
    let _ = app.emit("sync-changed", ());
    Ok(())
}

/// Delete the cloud account and its data. Local data on this device is kept.
#[tauri::command]
pub async fn sync_delete_account(state: Shared<'_>) -> CmdResult<()> {
    // A kids profile manages no account (R-PROF-10), whichever way it would sign in.
    state.check_manage_device()?;
    // The account is the whole household's: only the main profile deletes it (R-PROF-6).
    let active = state.profile();
    if !state
        .store
        .lock()
        .unwrap()
        .may_manage_account(active)
        .map_err(err)?
    {
        return Err("main_only".into());
    }
    let _guard = state.sync_lock.lock().await;
    let cloud = configured_cloud(&state)?;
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
    // Joining another account later must not reuse this one's cursors and cloud marks.
    if let Err(e) = state
        .store
        .lock()
        .unwrap()
        .forget_deleted_account(&session.user_id)
    {
        tracing::warn!(error = %e, "could not forget the deleted account's sync state");
    }
    save_session(&state, None);
    *state.sync_status.lock().unwrap() = crate::state::SyncStatus::default();
    Ok(())
}

/// Point sync at a self-hosted Supabase: both the address and the key, or both empty to go
/// back to the official backend. The address must be https (plain http only on this computer
/// or the local network), since passwords are sent to it.
#[tauri::command]
pub async fn sync_configure(state: Shared<'_>, url: String, key: String) -> CmdResult<SyncInfo> {
    state.check_manage_device()?;
    let (url, key) = crate::state::custom_server(&url, &key)?.unwrap_or_default();
    {
        // Not while a sign-in is saving its session (see start_session).
        let _guard = state.sync_lock.lock().await;
        // The data on this device belongs to the signed-in account; moving it to another
        // server would copy it there. Sign out first (which clears it), then switch.
        if state.sync_session.lock().unwrap().is_some() {
            return Err("sync_sign_out_first".into());
        }
        let store = state.store.lock().unwrap();
        store.set_setting(keys::SYNC_URL, &url).map_err(err)?;
        store.set_setting(keys::SYNC_KEY, &key).map_err(err)?;
        *state.cloud.lock().unwrap() = crate::state::cloud_config(&store);
        drop(store);
        save_session(&state, None);
    }
    Ok(sync_status(state))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signing_in_again_keeps_the_device_data() {
        assert_eq!(joining(None, "u1"), Joining::New);
        assert_eq!(joining(Some("u1"), "u1"), Joining::Again);
        assert_eq!(joining(Some("u1"), "u2"), Joining::Other);
    }
}
