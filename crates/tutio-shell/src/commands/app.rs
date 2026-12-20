//! The app itself: startup timing and opening links in the system browser.

use std::sync::Mutex;

use tauri::{AppHandle, State};

use super::{CmdResult, err};

/// The project's public contact address: the only one a `mailto:` link may write to.
const CONTACT: &str = "contact@tutio.online";

/// Links the page may open outside the app: any https page, or an email to [`CONTACT`] with
/// at most a subject and a body (no other recipients, no `cc`/`bcc`).
pub(crate) fn link_allowed(url: &str) -> bool {
    let Ok(u) = url::Url::parse(url) else {
        return false;
    };
    match u.scheme() {
        "https" => u.host_str().is_some(),
        "mailto" => {
            u.path() == CONTACT && u.query_pairs().all(|(k, _)| k == "subject" || k == "body")
        }
        _ => false,
    }
}

/// Opens a web page in the system browser, or the email app for a message to the project.
/// Links with `target="_blank"` do nothing in the Android WebView, so the page sends them
/// here. Nothing local or odd: see [`link_allowed`].
#[tauri::command]
pub fn open_link(app: AppHandle, url: String) -> CmdResult<()> {
    use tauri_plugin_opener::OpenerExt;
    if !link_allowed(&url) {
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

/// Called by the UI once the home screen has painted: logs time since process start.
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

#[cfg(test)]
mod tests {
    use super::link_allowed;

    #[test]
    fn https_links_still_open() {
        assert!(link_allowed("https://github.com/marquezinii/tutio"));
        assert!(!link_allowed("https://"));
    }

    #[test]
    fn mailto_only_to_our_address() {
        assert!(link_allowed("mailto:contact@tutio.online?subject=a&body=b"));
        assert!(link_allowed("mailto:contact@tutio.online"));
        for bad in [
            "mailto:outro@x.com",
            // The old Portuguese-only address is no longer the app's.
            "mailto:contato@tutio.online",
            "mailto:contact@tutio.online?bcc=x@y.z",
            "mailto:contact@tutio.online?to=x@y.z",
            "mailto:contact@tutio.online?subject=a&cc=x@y.z",
            "mailto:contact@tutio.online,x@y.z",
            "mailto:CONTACT@tutio.online.evil.com",
            "file:///c:/",
            "http://tutio.online",
            "javascript:alert(1)",
        ] {
            assert!(!link_allowed(bad), "{bad} should be refused");
        }
    }
}
