//! The app itself: startup timing and opening links in the system browser.

use tauri::AppHandle;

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
