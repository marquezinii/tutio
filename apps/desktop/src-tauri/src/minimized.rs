//! A minimized window hides its WebView2, as Microsoft asks of every host: the WebView lives in
//! a child window that never hears about the minimize, so the page went on drawing frames
//! nobody could see (measured on the home page: 44-79% of a core minimized, about 1% hidden).
//! Restoring the window shows it again. mpv draws in the window itself and goes on playing.

use std::sync::atomic::{AtomicBool, Ordering};

use tauri::{Manager, Window, WindowEvent};

/// Whether the WebView was hidden by a minimize (it starts shown).
static HIDDEN: AtomicBool = AtomicBool::new(false);

/// `Builder::on_window_event`: a minimize or a restore arrives as a resize.
pub fn on_window_event(window: &Window, event: &WindowEvent) {
    if matches!(event, WindowEvent::Destroyed) {
        HIDDEN.store(false, Ordering::SeqCst);
        return;
    }
    if !matches!(event, WindowEvent::Resized(_)) {
        return;
    }
    let Ok(minimized) = window.is_minimized() else {
        return;
    };
    if HIDDEN.swap(minimized, Ordering::SeqCst) == minimized {
        return;
    }
    let Some(webview) = window.app_handle().get_webview_window(window.label()) else {
        return;
    };
    let shown = webview.with_webview(move |w| {
        #[cfg(windows)]
        // SAFETY: the controller is the live WebView2 one, called on the thread that owns it
        // (`with_webview` runs on the main thread).
        if let Err(e) = unsafe { w.controller().SetIsVisible(!minimized) } {
            tracing::warn!(error = %e, minimized, "could not change the WebView's visibility");
        }
        #[cfg(not(windows))]
        let _ = (w, minimized);
    });
    if let Err(e) = shown {
        tracing::warn!(error = %e, "could not reach the WebView");
    }
}
