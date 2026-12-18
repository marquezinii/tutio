//! What the page can ask about updates. Updates themselves run in the background
//! (`crate::update`); the page only speaks up when Android needs the person (see
//! [`update_notice`]).

use tauri::{AppHandle, Manager};

use super::{CmdResult, err};
use crate::update::{Notice, NoticeTexts, UpdateStatus, Updates};

/// Where updates stand. Also re-reads what may block a ready one (Android's install switch,
/// which the person may have just turned on).
#[tauri::command]
pub async fn update_status(app: AppHandle) -> UpdateStatus {
    let updates = app.state::<Updates>();
    updates.refresh_blocked(&app).await;
    updates.status()
}

/// "Check for updates": looks now and, when there is one, downloads it (even on mobile data:
/// the person asked).
#[tauri::command]
pub async fn update_check(app: AppHandle) -> UpdateStatus {
    app.state::<Updates>().check(&app, true).await
}

/// The page is sending the person elsewhere on purpose (a link, a file picker, an email with
/// a code): Android holds quiet installs back for `ms` milliseconds (0 lets go).
#[tauri::command]
pub async fn update_hold(app: AppHandle, ms: u64) {
    app.state::<Updates>().hold(&app, ms).await;
}

/// Android: the update notification's texts in the app's language (sent at launch, on coming
/// back and when the language changes), and whether the person just opened Tutio from it.
#[tauri::command]
pub async fn update_notice(app: AppHandle, texts: NoticeTexts) -> Notice {
    app.state::<Updates>().notice(&app, texts).await
}

/// Installs the ready update now, at the person's request: the desktop restarts into it, and
/// Android installs it (or opens the switch it needs first).
#[tauri::command]
pub async fn update_apply(app: AppHandle) -> CmdResult<()> {
    app.state::<Updates>().apply(&app).await.map_err(err)
}
