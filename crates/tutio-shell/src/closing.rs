//! What happens after the last window closes, on the platforms whose updater asks for it
//! ([`crate::update::Updater::after_close`]; the desktop). The window goes at once; the process
//! stays a little, with no window, to save and let go of everything, finish an update that was
//! downloading and start its installer. The event loop keeps running all along, so opening
//! Tutio again meanwhile works as always: the second copy hands over to this one
//! ([`open_again`]), which opens a new window and carries on. One process on the database, ever,
//! and no installer under a new window.
//!
//! Before 2026-12-21 the saving ran inside Tauri's exit event, where nothing else could: a click
//! on the icon in those seconds was swallowed, update or not.

use std::sync::Mutex;
use std::sync::atomic::Ordering;
use std::time::Duration;

use tauri::utils::config::WindowConfig;
use tauri::{AppHandle, Manager, WebviewWindow, WebviewWindowBuilder};

use crate::state::AppState;
use crate::update::Updates;

/// Tries at starting the installer (an antivirus may be reading the package just now) ...
const INSTALL_TRIES: u32 = 3;
/// ... this far apart.
const INSTALL_AGAIN: Duration = Duration::from_secs(3);
/// Starting the installer takes about a second. Past this it is stuck, and an invisible process
/// must not stay behind for it.
const INSTALL_START_LIMIT: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Phase {
    /// A window is open, or about to.
    #[default]
    Open,
    /// No window; saving, or waiting for an update's download. Opening Tutio again ends it.
    Closing,
    /// The installer is starting: too late to call off.
    Installing,
    /// The event loop ends now.
    Gone,
}

/// What opening Tutio again has to do.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Opened {
    /// The window is there: bring it forward.
    Focus,
    /// It had closed: a new one.
    NewWindow,
    /// The installer is starting: the new version opens when it is done.
    AfterInstall,
}

/// Where this process stands between its windows, without Tauri (tested below). Which closing
/// a task belongs to is its ticket: Tutio may be opened and closed again while the task of the
/// first close still winds up.
#[derive(Default)]
pub(crate) struct Life(Mutex<Inner>);

#[derive(Default)]
struct Inner {
    phase: Phase,
    ticket: u64,
    /// Everything was saved and let go of (as [`crate::wind_down`] does) for this closing.
    saved: bool,
    /// Opened again while the installer was starting.
    wanted: bool,
}

impl Life {
    /// The last window closed.
    fn close(&self) -> u64 {
        let mut now = self.0.lock().unwrap();
        now.phase = Phase::Closing;
        now.ticket += 1;
        now.saved = false;
        now.wanted = false;
        now.ticket
    }

    /// Whether the closing of `ticket` still stands (nobody opened Tutio again).
    fn closing(&self, ticket: u64) -> bool {
        let now = self.0.lock().unwrap();
        now.ticket == ticket && now.phase == Phase::Closing
    }

    /// Tutio was opened again.
    fn open(&self) -> Opened {
        let mut now = self.0.lock().unwrap();
        match now.phase {
            Phase::Open => Opened::Focus,
            Phase::Closing => {
                now.phase = Phase::Open;
                now.saved = false;
                Opened::NewWindow
            }
            Phase::Installing | Phase::Gone => {
                now.wanted = true;
                Opened::AfterInstall
            }
        }
    }

    /// The installer may start: from here on, opening Tutio again no longer stops it. False
    /// when somebody did just now.
    fn install(&self, ticket: u64) -> bool {
        let mut now = self.0.lock().unwrap();
        let go = now.ticket == ticket && now.phase == Phase::Closing;
        if go {
            now.phase = Phase::Installing;
        }
        go
    }

    /// This process is still here: there was nothing to install, or the installer didn't
    /// start. True when Tutio was opened again meanwhile and needs its window after all.
    fn not_installed(&self) -> bool {
        let mut now = self.0.lock().unwrap();
        let wanted = std::mem::take(&mut now.wanted);
        now.phase = if wanted { Phase::Open } else { Phase::Closing };
        now.saved &= !wanted;
        wanted
    }

    /// The exit asked for by [`run`] arrived. False when Tutio was opened again while it was
    /// on its way.
    fn leave(&self) -> bool {
        let mut now = self.0.lock().unwrap();
        if now.phase == Phase::Open {
            return false;
        }
        now.phase = Phase::Gone;
        true
    }

    /// The closing of `ticket` has nothing left to save. False when it was called off.
    fn save(&self, ticket: u64) -> bool {
        let mut now = self.0.lock().unwrap();
        now.saved = now.ticket == ticket && now.phase == Phase::Closing;
        now.saved
    }

    /// Nothing is left to save or let go of before the process ends.
    pub(crate) fn saved(&self) -> bool {
        self.0.lock().unwrap().saved
    }
}

/// Whether this app goes on for a moment after its last window (see the module's text).
pub(crate) fn outlives_window(app: &AppHandle) -> bool {
    app.try_state::<AppState>().is_some() && app.state::<Updates>().after_close().is_some()
}

/// The last window closed (on the main thread). True: the app goes on without one, and ends by
/// itself when done.
pub(crate) fn begin(app: &AppHandle) -> bool {
    if !outlives_window(app) {
        return false;
    }
    let ticket = app.state::<Life>().close();
    crate::QUITTING.store(true, Ordering::SeqCst);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        run(&app, ticket).await;
        if app.state::<Life>().closing(ticket) {
            app.exit(0);
        }
    });
    true
}

/// The app's own exit is about to end the event loop (on the main thread, as [`open_again`]
/// is, so one of the two always sees the other). False: opened again meanwhile, it stays.
pub(crate) fn leave(app: &AppHandle) -> bool {
    app.state::<Life>().leave()
}

async fn run(app: &AppHandle, ticket: u64) {
    let closed = || app.state::<Life>().closing(ticket);
    drop_player(app).await;
    tokio::join!(
        crate::upload(app),
        crate::stop_torrents(app),
        crate::commands::trackers::sent(app)
    );
    if !app.state::<Life>().save(ticket) {
        return;
    }
    app.state::<Updates>().finish(app, closed).await;
    for turn in 1..=INSTALL_TRIES {
        // Never while Windows shuts down: the installer would be killed halfway through.
        if crate::session_ending() || !app.state::<Life>().install(ticket) {
            return;
        }
        let handle = app.clone();
        // May end the process.
        let install =
            tokio::task::spawn_blocking(move || handle.state::<Updates>().on_exit(&handle));
        let again = match tokio::time::timeout(INSTALL_START_LIMIT, install).await {
            Ok(again) => again.unwrap_or(false),
            Err(_) => {
                tracing::warn!("the installer did not start in time");
                std::process::exit(0);
            }
        };
        if app.state::<Life>().not_installed() {
            crate::resume_after_wind_down();
            new_window(app);
            return;
        }
        if !again || turn == INSTALL_TRIES {
            return;
        }
        tokio::time::sleep(INSTALL_AGAIN).await;
    }
}

/// The player drew in the window that is gone: it stops now (its sound must not outlive the
/// window) and is let go of. A window opened later gets one of its own.
async fn drop_player(app: &AppHandle) {
    let app = app.clone();
    // libmpv answers synchronously.
    let _ = tokio::task::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let player = {
            // As `player_stop` does: a play still connecting gives up.
            let _turn = state.play_lock.lock().unwrap();
            state.play_gen.fetch_add(1, Ordering::SeqCst);
            state.player.lock().unwrap().take()
        };
        if let Some(player) = player {
            let _ = player.command(&["stop"]);
            state.closed_well();
        }
    })
    .await;
}

/// Tutio was opened while this copy of it runs (the single-instance plugin calls this on the
/// main thread and the second copy ends): the window comes forward, or a new one opens when
/// the last had closed.
pub fn open_again(app: &AppHandle) {
    match app.state::<Life>().open() {
        Opened::Focus => {
            if let Some(window) = app.webview_windows().values().next() {
                // Android's windows have no such thing (and it never gets here).
                #[cfg(not(target_os = "android"))]
                let _ = window.unminimize();
                let _ = window.show();
                let _ = window.set_focus();
            }
        }
        Opened::NewWindow => {
            tracing::info!("opened again while closing");
            crate::resume_after_wind_down();
            new_window(app);
        }
        Opened::AfterInstall => {
            tracing::info!("opened again while the update installs");
            app.state::<Updates>().open_after_install(app);
        }
    }
}

/// See [`crate::Platform::open_window`].
pub type OpenWindow = fn(&AppHandle, &WindowConfig) -> tauri::Result<WebviewWindow>;
pub(crate) struct Opener(pub OpenWindow);

/// For platforms whose window is just what `tauri.conf.json` says.
pub fn open_as_configured(app: &AppHandle, config: &WindowConfig) -> tauri::Result<WebviewWindow> {
    WebviewWindowBuilder::from_config(app, config)?.build()
}

/// The app's window, built as at launch. From a task of its own: building one from the main
/// thread's event handlers never returns on Windows.
fn new_window(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let built = match app.config().app.windows.first() {
            Some(config) => app.state::<Opener>().0(&app, config),
            None => return,
        };
        match built {
            Ok(window) => {
                let _ = window.set_focus();
            }
            // No window, and nobody to close it: this process must not stay behind.
            Err(e) => {
                tracing::error!(error = %e, "could not open a new window");
                begin(&app);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closing_ends_the_app_when_nobody_opens_it_again() {
        let life = Life::default();
        let ticket = life.close();
        assert!(life.closing(ticket));
        assert!(life.install(ticket));
        assert!(!life.not_installed(), "nothing to install");
        assert!(life.closing(ticket));
        assert!(life.leave());
    }

    #[test]
    fn opening_again_while_closing_gives_a_new_window_and_calls_off_the_rest() {
        let life = Life::default();
        assert_eq!(life.open(), Opened::Focus, "nothing closed");
        let ticket = life.close();
        assert_eq!(life.open(), Opened::NewWindow);
        assert_eq!(life.open(), Opened::Focus, "a second click: one window");
        assert!(!life.closing(ticket));
        assert!(!life.install(ticket), "no installer under the new window");
        // The exit was already asked for: it is refused.
        assert!(!life.leave());
    }

    #[test]
    fn a_closing_called_off_does_not_end_the_next_one() {
        let life = Life::default();
        let first = life.close();
        life.open();
        let second = life.close();
        assert!(!life.closing(first), "the first task has no say any more");
        assert!(!life.install(first));
        assert!(life.closing(second));
        assert!(life.install(second));
    }

    #[test]
    fn opening_while_the_installer_starts_waits_for_the_new_version() {
        let life = Life::default();
        let ticket = life.close();
        assert!(life.install(ticket));
        assert_eq!(life.open(), Opened::AfterInstall);
        // The installer didn't start after all: the window opens here.
        assert!(life.not_installed());
        assert_eq!(life.open(), Opened::Focus);
        assert!(!life.leave());
    }

    #[test]
    fn another_try_at_the_installer_can_still_be_called_off() {
        let life = Life::default();
        let ticket = life.close();
        assert!(life.install(ticket));
        assert!(!life.not_installed());
        assert_eq!(life.open(), Opened::NewWindow);
        assert!(!life.install(ticket));
    }

    #[test]
    fn what_was_saved_counts_for_one_closing() {
        let life = Life::default();
        let first = life.close();
        assert!(!life.saved());
        assert!(life.save(first));
        assert!(life.saved());
        // Opened again: whatever is watched now has to be saved again.
        life.open();
        assert!(!life.saved());
        let second = life.close();
        assert!(!life.save(first), "a late task of the first close");
        assert!(!life.saved());
        assert!(life.save(second) && life.install(second) && life.saved());
        // Opened while the installer started, which then didn't.
        life.open();
        assert!(life.not_installed());
        assert!(!life.saved());
    }
}
