//! Settings › Connected services: Trakt and SIMKL for the active profile (R-TRK-*). The rules
//! (which titles go, conflicts, the queue, who may connect) are `tutio_core::trackers`'; these
//! only read arguments, call it and say how it went. No command ever returns a token.

use tauri::{AppHandle, Emitter, Manager};
use tutio_core::clock;
use tutio_core::store::{SeenMark, WaitingCode};
use tutio_core::trackers::{Connecting, ImportCounts, Playback, Service};

use super::{CmdResult, err};
use crate::state::{AppState, Shared};

/// One service as Settings shows it.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackerInfo {
    pub service: Service,
    pub connected: bool,
    /// "Connected as …".
    pub user: Option<String>,
    /// The service refused the connection: "Connect again".
    pub needs_reconnect: bool,
    /// When its history last came in (Unix seconds).
    pub imported_at: Option<i64>,
    /// Older items that import left on the service to keep the account under its sync caps.
    pub left_out: i64,
    /// A code already shown that still works: it goes on waiting to be typed.
    pub connecting: Option<ConnectCode>,
}

/// The code to show while connecting.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectCode {
    pub user_code: String,
    pub verification_url: String,
    /// Seconds between polls.
    pub interval: u64,
    /// Seconds before the code stops working.
    pub expires_in: u64,
}

impl From<WaitingCode> for ConnectCode {
    fn from(c: WaitingCode) -> Self {
        Self {
            user_code: c.user_code,
            verification_url: c.verification_url,
            interval: c.interval,
            expires_in: c.expires_at.saturating_sub(clock::now()).max(0) as u64,
        }
    }
}

fn service(name: &str) -> CmdResult<Service> {
    Service::parse(name).ok_or_else(|| "tracker_unknown".into())
}

/// The services this build can reach, for the active profile. Empty (the section hides) for a
/// kids profile and for a build with neither client id.
#[tauri::command]
pub fn trackers_status(state: Shared<'_>) -> CmdResult<Vec<TrackerInfo>> {
    let profile = state.profile();
    let store = state.store.lock().unwrap();
    if !store.may_connect_services(profile).map_err(err)? {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for s in Service::ALL {
        if !state.trackers.available(s) {
            continue;
        }
        let account = store.tracker_account(profile, s.as_str()).map_err(err)?;
        out.push(TrackerInfo {
            service: s,
            connected: account.is_some(),
            user: account.as_ref().and_then(|a| a.username.clone()),
            needs_reconnect: account.as_ref().is_some_and(|a| a.needs_reconnect),
            imported_at: account.as_ref().and_then(|a| a.imported_at),
            left_out: account.as_ref().map_or(0, |a| a.left_out),
            connecting: store
                .tracker_code(profile, s.as_str())
                .map_err(err)?
                .map(Into::into),
        });
    }
    Ok(out)
}

/// Start connecting `service`: a code for the person to type on the service's site.
#[tauri::command]
pub async fn tracker_connect(state: Shared<'_>, service: String) -> CmdResult<ConnectCode> {
    let service = self::service(&service)?;
    let profile = state.profile();
    if !state
        .store
        .lock()
        .unwrap()
        .may_connect_services(profile)
        .map_err(err)?
    {
        return Err("kids_profile".into());
    }
    let code = state.trackers.device_code(service).await.map_err(err)?;
    // For the profile that asked: a switch meanwhile can't connect the wrong one.
    state
        .store
        .lock()
        .unwrap()
        .set_tracker_code(profile, service.as_str(), Some(&code))
        .map_err(err)?;
    Ok(ConnectCode {
        user_code: code.user_code,
        verification_url: code.verification_url,
        interval: code.interval,
        expires_in: code.expires_in,
    })
}

/// Whether the code was typed yet. Once connected, the page asks for the service's history
/// (F-13, `tracker_import`), so it can say how that went.
#[tauri::command]
pub async fn tracker_poll(state: Shared<'_>, service: String) -> CmdResult<Connecting> {
    let service = self::service(&service)?;
    let profile = state.profile();
    let waiting = state
        .store
        .lock()
        .unwrap()
        .tracker_code(profile, service.as_str())
        .map_err(err)?;
    let Some(code) = waiting else {
        return Ok(Connecting::Expired);
    };
    let outcome = state
        .trackers
        .poll(&state.store, profile, service, &code.device_code)
        .await
        .map_err(err)?;
    if matches!(
        outcome,
        Connecting::Connected | Connecting::Expired | Connecting::Denied
    ) {
        stop_waiting(&state, profile, service)?;
    }
    Ok(outcome)
}

fn stop_waiting(state: &AppState, profile: i64, service: Service) -> CmdResult<()> {
    let store = state.store.lock().unwrap();
    store
        .set_tracker_code(profile, service.as_str(), None)
        .map_err(err)
}

/// Stop waiting for a code (the person closed the dialog).
#[tauri::command]
pub fn tracker_cancel(state: Shared<'_>, service: String) -> CmdResult<()> {
    let service = self::service(&service)?;
    let profile = state.profile();
    stop_waiting(&state, profile, service)
}

/// Just connected, or "Import now": what waits to be sent goes, then the service's whole
/// history comes in.
#[tauri::command]
pub async fn tracker_import(
    app: AppHandle,
    state: Shared<'_>,
    service: String,
) -> CmdResult<ImportCounts> {
    let service = self::service(&service)?;
    let profile = state.profile();
    let _ = state.trackers.flush(&state.store, profile, service).await;
    let brought = state
        .trackers
        .import(&state.store, profile, service, true)
        .await
        .map_err(err)?;
    imported(&app, profile, &brought);
    Ok(brought)
}

/// An import ended: the screens load again, as after a sync, when it brought something into the
/// profile they show.
pub(crate) fn imported(app: &AppHandle, profile: i64, brought: &ImportCounts) {
    if brought.watched + brought.progress > 0 && app.state::<AppState>().profile() == profile {
        let _ = app.emit("sync-changed", ());
    }
}

/// Forget the connection on this device (`Trackers::disconnect`). Nothing is deleted on the
/// service.
#[tauri::command]
pub async fn tracker_disconnect(state: Shared<'_>, service: String) -> CmdResult<()> {
    let service = self::service(&service)?;
    let profile = state.profile();
    stop_waiting(&state, profile, service)?;
    state
        .trackers
        .disconnect(&state.store, profile, service)
        .await
        .map_err(err)
}

/// The player saved a position while `playback` (`playing`, `paused`, `stopped`): tell the
/// services, once per change, in the background (the save never waits on them). `unmoved`: it
/// saved nothing, being where it was last saved (`Scrobbler::step_unmoved`).
pub fn after_progress_save(
    app: &AppHandle,
    profile: i64,
    video_id: &str,
    meta_type: &str,
    fraction: f64,
    playback: Option<&str>,
    unmoved: bool,
) {
    let Some(playback) = playback.and_then(Playback::parse) else {
        return;
    };
    let state = app.state::<AppState>();
    let what = {
        let mut scrobbler = state.scrobbler.lock().unwrap();
        if unmoved {
            scrobbler.step_unmoved(profile, video_id, fraction, playback)
        } else {
            scrobbler.step(profile, video_id, fraction, playback)
        }
    };
    let Some(what) = what else {
        return;
    };
    let (app, video_id, meta_type) = (app.clone(), video_id.to_owned(), meta_type.to_owned());
    // Taken before the task starts, so a closing app sees it (see `sent`).
    let on_its_way = state.tracker_sends.clone().try_read_owned();
    tauri::async_runtime::spawn(async move {
        let _on_its_way = on_its_way;
        let state = app.state::<AppState>();
        state
            .trackers
            .scrobble(&state.store, profile, &video_id, &meta_type, fraction, what)
            .await;
    });
}

/// The app is closing: what the player just said has a moment to reach the services (a token
/// being renewed too: Trakt's old one is already spent by then). A watched stop that doesn't
/// make it waits in the queue for the next start.
pub(crate) async fn sent(app: &AppHandle) {
    let sends = app.state::<AppState>().tracker_sends.clone();
    let _ = tokio::time::timeout(std::time::Duration::from_secs(8), sends.write()).await;
}

/// Videos marked seen by hand go to the services as watched, in the background.
pub fn after_marked_seen(app: &AppHandle, profile: i64, marks: Vec<SeenMark>) {
    let state = app.state::<AppState>();
    // Taken before the task starts, so a closing app waits for it (and any token renewal). An
    // app already waiting for what was sent before doesn't lose these: they are queued first.
    let on_its_way = state.tracker_sends.clone().try_read_owned();
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let _on_its_way = on_its_way;
        let state = app.state::<AppState>();
        state
            .trackers
            .mark_seen(&state.store, profile, &marks)
            .await;
    });
}
