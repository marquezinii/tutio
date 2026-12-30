//! Cloud sync: the account (sign-up, sign-in, password reset, sign-out), the server, and
//! running a sync cycle.

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use super::{CmdResult, err};
use crate::state::Shared;
use tutio_core::keys;
use tutio_core::sync::Joining;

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
    /// Anything that belongs to the account but hasn't reached it, including a deletion.
    pending: bool,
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
    let pending = state.store.lock().unwrap().has_unsent().unwrap_or(true);
    SyncInfo {
        available,
        email,
        last_sync: status.last_sync,
        error: status.error,
        custom_url,
        needs_sign_in: status.needs_sign_in,
        pending,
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
    tutio_core::sync::save_session(&state.store.lock().unwrap(), session);
    *state.sync_session.lock().unwrap() = session.cloned();
}

/// One full sync cycle (`tutio_core::sync::run_cycle`: refreshing the session if needed,
/// installing add-ons from other devices). Safe to call from anywhere: cycles are serialised
/// and failures are recorded, never thrown at the UI loop.
pub async fn run_sync(app: &AppHandle) -> anyhow::Result<tutio_core::sync::SyncReport> {
    let state = app.state::<crate::state::AppState>();
    let _guard = state.sync_lock.lock().await;
    let cloud = configured_cloud(&state).map_err(anyhow::Error::msg)?;
    let refused = state.sync_status.lock().unwrap().needs_sign_in;
    let mut session = state
        .sync_session
        .lock()
        .unwrap()
        .clone()
        .ok_or_else(|| anyhow::anyhow!("sync_signed_out"))?;
    let result =
        tutio_core::sync::run_cycle(&state.client, &cloud, &mut session, &state.store).await;
    // A refresh that went through is kept even when the rest of the cycle failed.
    *state.sync_session.lock().unwrap() = Some(session);
    let outcome = match result {
        Ok(cycle) => {
            let _ = state.reload_addons().await;
            let switched = state.ensure_active_profile();
            state
                .sync_status
                .lock()
                .unwrap()
                .succeeded(tutio_core::clock::now());
            // Same as after signing out: no payload, screens just load again.
            if cycle.changed() || switched {
                let _ = app.emit("sync-changed", ());
            }
            match cycle.push_error {
                Some(e) => {
                    tracing::warn!(error = %e, "sync push failed");
                    state.sync_status.lock().unwrap().failed(&e);
                    Err(e.into())
                }
                None => Ok(cycle.report),
            }
        }
        Err(e) => {
            tracing::warn!(error = %e, "sync failed");
            state.sync_status.lock().unwrap().failed(&e);
            Err(e.into())
        }
    };
    // The device was signed out from elsewhere, or is back: the screens say so (E-4).
    if state.sync_status.lock().unwrap().needs_sign_in != refused {
        let _ = app.emit("sync-changed", ());
    }
    outcome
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
        // Not while a sign-out or a server switch is running: those would clear this session
        // or mix it with the other server's data.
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
        match tutio_core::sync::joining(previous.as_deref(), &session.user_id) {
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
/// in here starts clean. Pending changes are sent first; when something stays here only (the sync
/// failed, or the account didn't take it all: `Store::signing_out_asks`) the call returns
/// `sync_unsent` and the UI asks before calling again with `force`. When the account was deleted
/// (or the person says so, `keep`) everything stays here instead, without an account
/// (`Store::signing_out`): then the answer is true.
#[tauri::command]
pub async fn sync_sign_out(
    app: AppHandle,
    state: Shared<'_>,
    default_name: Option<String>,
    force: Option<bool>,
    keep: Option<bool>,
) -> CmdResult<bool> {
    // Signing out leaves a fresh, unlimited profile: not a kids profile's way out.
    state.check_manage_device()?;
    let Some(session) = state.sync_session.lock().unwrap().clone() else {
        return Ok(false);
    };
    let keep = keep == Some(true);
    let cloud = state.cloud.lock().unwrap().clone();
    let gone = match &cloud {
        Some(c) => c.account_gone(state.client.http(), &session).await,
        None => false,
    };
    let (mut failed, mut refused) = (false, false);
    if !gone {
        let sent = tokio::time::timeout(std::time::Duration::from_secs(15), run_sync(&app)).await;
        failed = !matches!(sent, Ok(Ok(_)));
        let asks = state
            .store
            .lock()
            .unwrap()
            .signing_out_asks(failed, keep, force == Some(true))
            .map_err(err)?;
        if asks {
            return Err("sync_unsent".into());
        }
        refused = failed && state.sync_status.lock().unwrap().needs_sign_in;
    }
    // No other sync may run while the account's data is being removed.
    let _guard = state.sync_lock.lock().await;
    // Re-check after acquiring the lock so a concurrent sign-out cannot wipe a freshly
    // reset store or overwrite the real safety backup with an empty database.
    let Some(session) = state.sync_session.lock().unwrap().clone() else {
        return Ok(false);
    };
    // Asked again under the lock: something may have been saved since the question.
    let unsent = failed || state.store.lock().unwrap().has_unsent().map_err(err)?;
    let active = state.profile();
    let what = state
        .store
        .lock()
        .unwrap()
        .signing_out(active, gone, refused, keep)
        .map_err(err)?;
    if what == tutio_core::sync::SigningOut::Keep {
        state
            .store
            .lock()
            .unwrap()
            .forget_deleted_account(&session.user_id)
            .map_err(err)?;
        save_session(&state, None);
        *state.sync_status.lock().unwrap() = crate::state::SyncStatus::default();
        let _ = app.emit("sync-changed", ());
        return Ok(true);
    }
    // Everything below leaves the device: keep a full copy in the app's folder first, a last
    // resort for 30 days (the question says so on a computer, and offers to export a backup).
    // With changes known to be unsent (`Store::has_unsent` says which a good sync leaves): no
    // copy, no sign-out.
    if super::backup::keeps_safety_copy(unsent, cfg!(target_os = "android")) {
        let copied = state
            .store
            .lock()
            .unwrap()
            .export()
            .map_err(anyhow::Error::from)
            .and_then(|backup| {
                super::backup::save_safety_copy(&super::backup::safety_dir(&app)?, &backup)
            });
        match copied {
            Ok(path) => tracing::info!(path = %path.display(), "saved a backup before signing out"),
            Err(e) if unsent => return Err(format!("sync_backup_failed: {e}")),
            Err(e) => tracing::warn!(error = %e, "could not save a backup before signing out"),
        }
    }
    let session = state.sync_session.lock().unwrap().clone();
    if let (Some(c), Some(s)) = (cloud, session) {
        c.sign_out(state.client.http(), &s).await;
    }
    let name = default_name
        .map(|n| n.trim().to_owned())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "Me".into());
    {
        let store = state.store.lock().unwrap();
        let stock = [tutio_core::CINEMETA_URL, tutio_core::OPENSUBTITLES_URL];
        store.forget_account(&name, &stock).map_err(err)?;
        state.sources.clear();
    }
    // Only now: the saved one went with the data, and had this failed, the device is still that
    // account's, for signing out again to finish.
    *state.sync_session.lock().unwrap() = None;
    *state.sync_status.lock().unwrap() = crate::state::SyncStatus::default();
    *state.profile.lock().unwrap() = tutio_core::store::SEEDED_PROFILE;
    let _ = state.reload_addons().await;
    // A removed stock add-on comes back now, not only at the next launch (R-SYNC-5).
    state.offer_default_addons(&app);
    let _ = app.emit("addons-changed", ());
    let _ = app.emit("sync-changed", ());
    Ok(false)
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
