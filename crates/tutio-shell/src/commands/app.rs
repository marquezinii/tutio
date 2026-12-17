//! The app itself: startup timing and opening links in the system browser.

use std::sync::Mutex;

use tauri::{AppHandle, State};

use super::{CmdResult, err};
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

/// Why the app couldn't start (Android, where there is no message box): the page shows it.
#[derive(Default)]
pub struct StartFailure(Mutex<Option<String>>);

impl StartFailure {
    pub fn set(&self, reason: String) {
        *self.0.lock().unwrap() = Some(reason);
    }
}

/// The reason the app couldn't start, if it couldn't (asked first thing by the page).
#[tauri::command]
pub fn start_error(failure: State<'_, StartFailure>) -> Option<String> {
    failure.0.lock().unwrap().clone()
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
    crate::logcat(crate::LOG_INFO, &format!("startup stage={stage} ms={ms}"));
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
