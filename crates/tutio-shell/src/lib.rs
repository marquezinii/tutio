//! The Tauri layer every Tutio app shares: the commands the UI calls, app state, background
//! sync, silent updates and clean exit. An app (`apps/desktop`, `apps/android`) only brings
//! what differs on its platform, in a [`Platform`]: the video player, its updater, its own
//! commands and its plugins.

mod closing;
pub mod commands;
pub mod player;
#[cfg(any(windows, test))]
mod start_box;
pub mod state;
pub mod update;

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use tauri::ipc::Invoke;
use tauri::{AppHandle, Manager, Wry};

pub use closing::{OpenWindow, open_again, open_as_configured};
pub use player::{BoxFuture, NewPlayer, Player, SharedPlayer};
/// The clock, Discord's "Watching" rules, what a screen's HDR is worth and which links install an
/// add-on, for the desktop app
/// (which reaches the core only through here).
pub use tutio_core::{addon::install_link, clock, hdr, presence, rate};

/// Process start, for the startup-time measurement reported by `app_ready`.
pub(crate) static STARTED: OnceLock<Instant> = OnceLock::new();

/// Tutio is closing or an update is about to replace it: no new background sync starts
/// (one cut off by the exit could leave a consumed sign-in token saved).
pub(crate) static QUITTING: AtomicBool = AtomicBool::new(false);

/// What one platform plugs into the shared app.
pub struct Platform {
    /// Builds the video player the first time something plays.
    pub new_player: NewPlayer,
    /// How this app updates itself. Runs in the background, see [`update`].
    pub updater: Box<dyn update::Updater>,
    /// Names of the commands only this app has (system bars...).
    pub commands: &'static [&'static str],
    /// Their handler, from `tauri::generate_handler!`.
    pub handler: Box<dyn Fn(Invoke<Wry>) -> bool + Send + Sync>,
    /// Runs first thing at startup, before the app state exists.
    pub on_start: fn(&AppHandle),
    /// Opens the window its `tauri.conf.json` describes: when a new one is needed, and at launch
    /// too where that says `"create": false` (elsewhere Tauri opens the first one itself).
    pub open_window: OpenWindow,
    /// Whether the app is on screen: background sync waits while it isn't (on a phone, a
    /// stopped app shouldn't use data or battery every two minutes).
    pub in_foreground: fn(&AppHandle) -> BoxFuture<'static, bool>,
    /// Which network this device is on, in whatever words tell it from the others here (they stay
    /// on the device, hashed): automatic mode learns apart what plays on each. `None`: unknown.
    pub network: state::NetworkOf,
    /// The device's screens, the one Tutio is on first: whether each shows HDR, and how well. Empty
    /// where nobody says. Told `true`, also whether each has a better rate for some film
    /// ([`tutio_core::hdr::Screen::adapts`]), which takes longer.
    pub screens: state::ScreensOf,
}

/// For platforms whose app is always "on screen" while it runs (desktop windows).
pub fn always_in_foreground(_: &AppHandle) -> BoxFuture<'static, bool> {
    Box::pin(async { true })
}

/// The TLS backend every HTTPS client uses unless it names its own: aws-lc-rs, the one reqwest
/// picks. Both it and ring are compiled in (different dependencies ask for each), and rustls
/// can't choose between two on its own.
fn install_tls_provider() {
    // Err only means one is installed already.
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
}

/// Logging to stderr/logcat, tuned with `TUTIO_LOG` (e.g. `TUTIO_LOG=debug`), and the TLS
/// backend; both run first thing at startup.
pub fn init_logging() {
    STARTED.get_or_init(Instant::now);
    install_tls_provider();
    report_panics();
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_env("TUTIO_LOG")
                .unwrap_or_else(|_| "info,librqbit=warn,tutio=debug".into()),
        )
        .try_init();
}

/// logcat priorities (android/log.h).
#[cfg(target_os = "android")]
pub(crate) const LOG_INFO: i32 = 4;
#[cfg(target_os = "android")]
const LOG_ERROR: i32 = 6;

/// One line in logcat, tag `Tutio`: stderr goes nowhere on Android.
#[cfg(target_os = "android")]
pub(crate) fn logcat(priority: i32, line: &str) {
    use std::ffi::{CString, c_char, c_int};
    #[link(name = "log")]
    unsafe extern "C" {
        fn __android_log_write(prio: c_int, tag: *const c_char, text: *const c_char) -> c_int;
    }
    if let Ok(text) = CString::new(line.replace('\0', " ")) {
        // SAFETY: both pointers are NUL-terminated strings that outlive the call.
        unsafe { __android_log_write(priority, c"Tutio".as_ptr(), text.as_ptr()) };
    }
}

/// A panic aborts the process (panic = "abort"): leave a trace of it first, in the log and,
/// on Windows, in a message box, instead of the app just vanishing.
fn report_panics() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        tracing::error!(%info, "Tutio stopped on an internal error");
        #[cfg(target_os = "android")]
        logcat(
            LOG_ERROR,
            &format!("Tutio stopped on an internal error: {info}"),
        );
        #[cfg(windows)]
        message_box(
            &format!("Tutio stopped on an internal error.\n\n{info}"),
            false,
        );
        default(info);
    }));
}

/// With OK, or with Yes and No when it `asks`; whether the answer was Yes.
#[cfg(windows)]
fn message_box(text: &str, asks: bool) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        IDYES, MB_ICONERROR, MB_OK, MB_YESNO, MessageBoxW,
    };
    let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let (text, title) = (wide(text), wide("Tutio"));
    // SAFETY: both are NUL-terminated UTF-16 strings that outlive the call; no owner window.
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            title.as_ptr(),
            if asks { MB_YESNO } else { MB_OK } | MB_ICONERROR,
        ) == IDYES
    }
}

/// The app could not start: say so instead of vanishing without a word, which is what a panic
/// does in a windowed app. `data` is the database, when opening it is what failed; then the
/// version that came while the person read about it, if one did, opens instead.
fn fatal_start(error: &dyn std::fmt::Display, data: Option<(&AppHandle, &std::path::Path)>) -> ! {
    let file = data.map(|(_, file)| file);
    tracing::error!(%error, data = ?file, "Tutio could not start");
    #[cfg(target_os = "android")]
    logcat(LOG_ERROR, &format!("Tutio could not start: {error}"));
    #[cfg(windows)]
    {
        // SAFETY: a plain query with no pointers.
        let langid = unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() };
        let (text, asks) = start_box::start_box(langid, &error.to_string(), file);
        let site = message_box(&text, asks);
        if let Some((app, _)) = data {
            install_instead(app);
        }
        if site {
            let _ = tauri_plugin_opener::open_url(start_box::SITE, None::<&str>);
        }
    }
    std::process::exit(1)
}

/// Installs the update that is ready and opens it, instead of this Tutio that couldn't start.
/// Returns when there is none, or it didn't go in.
#[cfg(windows)]
fn install_instead(app: &AppHandle) {
    let updates = app.state::<update::Updates>();
    // One that kept failing would only bring the same box back.
    if updates.status().blocked.is_some() {
        return;
    }
    if let Err(e) = tauri::async_runtime::block_on(updates.apply(app)) {
        tracing::info!(error = %format!("{e:#}"), "no update to open instead");
    }
}

/// Builds and runs the app. `builder` already carries the app's own plugins.
pub fn run(builder: tauri::Builder<Wry>, context: tauri::Context<Wry>, platform: Platform) {
    STARTED.get_or_init(Instant::now);
    let Platform {
        new_player,
        updater,
        commands: own_commands,
        handler: own_handler,
        on_start,
        open_window,
        in_foreground,
        network,
        screens,
    } = platform;
    let new_player = std::sync::Mutex::new(Some(new_player));

    let shared: Box<dyn Fn(Invoke<Wry>) -> bool + Send + Sync> =
        Box::new(tauri::generate_handler![
            commands::addons::addons_list,
            commands::addons::addon_install,
            commands::addons::addon_remove,
            commands::addons::addon_set_enabled,
            commands::addons::addons_reorder,
            commands::browse::board,
            commands::browse::discover_catalogs,
            commands::browse::cache_clear,
            commands::browse::catalog,
            commands::browse::catalog_page,
            commands::browse::meta,
            commands::browse::streams,
            commands::calendar::calendar,
            commands::sources::auto_sources,
            commands::sources::addons_answer,
            commands::sources::prefetch_sources,
            commands::sources::source_report,
            commands::sources::source_ran,
            commands::sources::source_stats_clear,
            commands::sources::sources_health,
            commands::addons::addons_editable,
            commands::browse::search,
            commands::localize::localize,
            commands::localize::localize_available,
            commands::localize::trailers,
            commands::people::title_cast,
            commands::people::person,
            commands::saga::saga,
            commands::for_you::for_you,
            commands::for_you::tonight,
            commands::for_you::taste_starters,
            commands::for_you::taste_marks,
            commands::for_you::taste_mark,
            commands::for_you::taste_unmark,
            commands::profiles::profiles_list,
            commands::profiles::profile_create,
            commands::profiles::profile_update,
            commands::profiles::profile_delete,
            commands::profiles::profile_switch,
            commands::profiles::kids_status,
            commands::library::continue_watching,
            commands::library::watch_history,
            commands::library::forget_title,
            commands::library::import_watchlist,
            commands::library::progress_remove,
            commands::library::watched_for,
            commands::library::watched_set,
            commands::library::seen_titles,
            commands::settings::setting_get,
            commands::settings::setting_set,
            commands::settings::player_prefs_get,
            commands::settings::player_prefs_set,
            commands::settings::language_get,
            commands::settings::language_set,
            commands::settings::screens,
            commands::playback::subtitles::subs_remember,
            commands::backup::import_origins,
            commands::backup::import_nuvio,
            commands::backup::import_stremio,
            commands::backup::backup_export,
            commands::backup::backup_import,
            commands::app::app_ready,
            commands::app::open_link,
            commands::app::start_error,
            commands::sync::sync_status,
            commands::sync::sync_sign_up,
            commands::sync::sync_confirm_sign_up,
            commands::sync::sync_sign_in,
            commands::sync::sync_request_code,
            commands::sync::sync_sign_in_code,
            commands::sync::sync_request_reset,
            commands::sync::sync_reset_password,
            commands::sync::sync_sign_out,
            commands::sync::sync_now,
            commands::sync::sync_configure,
            commands::update::update_status,
            commands::update::update_check,
            commands::update::update_apply,
            commands::update::update_hold,
            commands::update::update_notice,
            commands::trackers::trackers_status,
            commands::trackers::tracker_connect,
            commands::trackers::tracker_poll,
            commands::trackers::tracker_cancel,
            commands::trackers::tracker_import,
            commands::trackers::tracker_disconnect,
            commands::library::progress_get,
            commands::library::progress_save,
            commands::library::viewing_add,
            commands::library::viewing_status,
            commands::library::viewing_set,
            commands::library::viewing_erase,
            commands::library::library_list,
            commands::library::library_add,
            commands::library::library_remove,
            commands::library::lists_list,
            commands::library::list_create,
            commands::library::list_rename,
            commands::library::list_delete,
            commands::library::list_items,
            commands::library::lists_with,
            commands::library::list_add,
            commands::library::list_remove,
            commands::playback::play::play,
            commands::playback::play::player_command,
            commands::playback::play::player_set,
            commands::playback::play::player_stop,
            commands::playback::play::preload,
            commands::playback::play::torrent_stats,
            commands::playback::play::torrent_rest,
            commands::playback::play::torrent_resume,
            commands::playback::skip::skip_segments,
        ]);

    builder
        .plugin(tauri_plugin_opener::init())
        .manage(commands::app::StartFailure::default())
        .manage(update::Updates::new(updater))
        .manage(closing::Life::default())
        .manage(closing::Opener(open_window))
        .setup(move |app| {
            on_start(app.handle());
            if let Some(window) = app.config().app.windows.first().filter(|w| !w.create)
                && let Err(e) = open_window(app.handle(), window)
            {
                fatal_start(&e, None);
            }
            let new_player = new_player.lock().unwrap().take().expect("setup runs once");
            // Not `?`: an Err from setup becomes a panic inside Tauri, and the app would vanish.
            let state = match state::AppState::init(app.handle(), new_player, network, screens) {
                Ok(state) => state,
                // A phone has no message box: the page shows the reason (start_error) and
                // every other command fails for want of the app state.
                #[cfg(target_os = "android")]
                Err(e) => {
                    tracing::error!(error = %e, "Tutio could not start");
                    logcat(LOG_ERROR, &format!("Tutio could not start: {e}"));
                    app.state::<commands::app::StartFailure>()
                        .set(e.to_string());
                    // The version that fixes it still comes (the page offers to look now).
                    spawn_update_loop(app.handle().clone(), in_foreground);
                    return Ok(());
                }
                #[cfg(not(target_os = "android"))]
                Err(e) => {
                    // The version that fixes it still comes, while the box is read.
                    spawn_update_loop(app.handle().clone(), in_foreground);
                    let dir = app.path().app_data_dir().unwrap_or_default();
                    fatal_start(&e, Some((app.handle(), &dir.join(state::DATABASE))))
                }
            };
            app.manage(state);
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                commands::backup::forget_old_safety_copies(&handle);
                handle.state::<state::AppState>().clear_stale_cache().await;
            });
            spawn_sync_loop(app.handle().clone(), in_foreground);
            spawn_update_loop(app.handle().clone(), in_foreground);
            spawn_trackers_loop(app.handle().clone(), in_foreground);
            Ok(())
        })
        .invoke_handler(move |invoke| {
            if own_commands.contains(&invoke.message.command()) {
                own_handler(invoke)
            } else {
                shared(invoke)
            }
        })
        .build(context)
        .unwrap_or_else(|e| fatal_start(&e, None))
        .run(|app, event| match event {
            tauri::RunEvent::ExitRequested { code, api, .. } => {
                let stays = match code {
                    // The last window closed: the desktop goes on without one until everything
                    // is saved and an update is in (`closing`), and then asks for its own exit.
                    None => closing::begin(app),
                    // That exit, unless Tutio was opened again while it was on its way.
                    Some(0) if closing::outlives_window(app) => !closing::leave(app),
                    Some(_) => false,
                };
                if stays {
                    api.prevent_exit();
                }
            }
            tauri::RunEvent::Exit => {
                // No app state when the start failed: nothing to save. Saved already when the
                // app went on after its last window.
                if app.try_state::<state::AppState>().is_some()
                    && !app.state::<closing::Life>().saved()
                {
                    tauri::async_runtime::block_on(wind_down(app));
                }
            }
            _ => {}
        });
}

/// Windows is shutting down or signing out.
pub(crate) fn session_ending() -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_SHUTTINGDOWN};
        // SAFETY: a plain query with no pointers.
        unsafe { GetSystemMetrics(SM_SHUTTINGDOWN) != 0 }
    }
    #[cfg(not(windows))]
    false
}

/// Saves and lets go of everything before Tutio closes, or before an update replaces it.
/// Never takes long: every step has a deadline. Afterwards no background sync starts; call
/// [`resume_after_wind_down`] if the app carries on after all (an update that didn't start).
pub async fn wind_down(app: &AppHandle) {
    QUITTING.store(true, Ordering::SeqCst);
    let Some(state) = app.try_state::<state::AppState>() else {
        return;
    };
    tokio::join!(upload(app), commands::trackers::sent(app));
    // As `player_stop` does: a play still connecting gives up instead of loading a stream
    // from the engine stopped below.
    let player = {
        let _turn = state.play_lock.lock().unwrap();
        state.play_gen.fetch_add(1, Ordering::SeqCst);
        state.player.lock().unwrap().clone()
    };
    if let Some(player) = player {
        let again = player.clone();
        let _ = tokio::time::timeout(
            std::time::Duration::from_secs(3),
            tauri::async_runtime::spawn_blocking(move || {
                let _ = player.command(&["stop"]);
            }),
        )
        .await;
        // Has a deadline of its own.
        let _ = tauri::async_runtime::spawn_blocking(move || again.let_go()).await;
        state.closed_well();
    }
    stop_torrents(app).await;
}

/// Last chance to upload where the person stopped watching (bounded wait). Skipped when the
/// token needs refreshing: cutting a refresh short at the deadline could leave a consumed token
/// saved and sign the person out. The sync is a task of its own for the same reason: the server
/// may refuse a token that looks good here, and the refresh that follows isn't cut either.
async fn upload(app: &AppHandle) {
    let state = app.state::<state::AppState>();
    let signed_in = state
        .sync_session
        .lock()
        .unwrap()
        .as_ref()
        .is_some_and(|s| !s.needs_refresh());
    if signed_in {
        let app = app.clone();
        let sync =
            tauri::async_runtime::spawn(
                async move { commands::sync::run_sync(&app).await.is_ok() },
            );
        let _ = tokio::time::timeout(std::time::Duration::from_secs(4), sync).await;
    }
    // A sync already running (the background one) gets a moment to finish its round trip.
    let _ = tokio::time::timeout(std::time::Duration::from_secs(5), state.sync_lock.lock()).await;
}

/// Tutio streams, it does not archive: drops torrents and their cache. Bounded: a stuck shutdown
/// must not leave an invisible process behind (and the update never installed).
async fn stop_torrents(app: &AppHandle) {
    let state = app.state::<state::AppState>();
    let _ = tokio::time::timeout(std::time::Duration::from_secs(15), state.stop_engine()).await;
}

/// The app goes on after [`wind_down`] (an update that couldn't start): sync again.
pub fn resume_after_wind_down() {
    QUITTING.store(false, Ordering::SeqCst);
}

/// Whether the app is on screen ([`Platform::in_foreground`]). A plugin call that never
/// answers must not stop a background loop for good: after five seconds it counts as yes.
async fn on_screen(
    app: &AppHandle,
    in_foreground: fn(&AppHandle) -> BoxFuture<'static, bool>,
) -> bool {
    tokio::time::timeout(std::time::Duration::from_secs(5), in_foreground(app))
        .await
        .unwrap_or(true)
}

/// Background sync: shortly after launch, then every two minutes while signed in and on
/// screen.
fn spawn_sync_loop(app: AppHandle, in_foreground: fn(&AppHandle) -> BoxFuture<'static, bool>) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(3)).await;
        loop {
            let signed_in = app
                .state::<state::AppState>()
                .sync_session
                .lock()
                .unwrap()
                .is_some();
            let foreground = on_screen(&app, in_foreground).await;
            if signed_in && foreground && !QUITTING.load(Ordering::SeqCst) {
                let _ = commands::sync::run_sync(&app).await;
            }
            tokio::time::sleep(std::time::Duration::from_secs(120)).await;
        }
    });
}

/// How often the connected services' history is looked at (R-TRK-4). Cheap: each look first
/// asks the service whether anything changed.
const TRACKERS_EVERY: std::time::Duration = std::time::Duration::from_secs(6 * 3600);

/// Trakt and SIMKL in the background: shortly after launch, then every few hours while on
/// screen, every connection on this device sends what waits in its queue and brings in what
/// changed on the service. The default add-ons that couldn't be installed yet are tried again
/// at the same minutes.
fn spawn_trackers_loop(app: AppHandle, in_foreground: fn(&AppHandle) -> BoxFuture<'static, bool>) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(20)).await;
        // By the wall clock, looked at every minute, as the update loop does.
        let mut next = std::time::SystemTime::now();
        loop {
            if QUITTING.load(Ordering::SeqCst) || !on_screen(&app, in_foreground).await {
                tokio::time::sleep(std::time::Duration::from_secs(60)).await;
                continue;
            }
            let state = app.state::<state::AppState>();
            state.offer_default_addons(&app);
            // The marks whose turn has come go every minute; the history comes in every few hours.
            let now = std::time::SystemTime::now();
            let import = !update::still_to_come(next, now, TRACKERS_EVERY);
            if import {
                next = now + TRACKERS_EVERY;
            }
            let accounts = state.store.lock().unwrap().tracker_accounts();
            for (profile, account) in accounts.unwrap_or_default() {
                if QUITTING.load(Ordering::SeqCst) {
                    // If the app carries on (an update that didn't start), the rest still comes.
                    if import {
                        next = std::time::SystemTime::now();
                    }
                    break;
                }
                let Some(service) = tutio_core::trackers::Service::parse(&account.service) else {
                    continue;
                };
                if account.needs_reconnect || !state.trackers.available(service) {
                    continue;
                }
                let _ = state.trackers.flush(&state.store, profile, service).await;
                if !import {
                    continue;
                }
                match state
                    .trackers
                    .import(&state.store, profile, service, false)
                    .await
                {
                    Ok(brought) => commands::trackers::imported(&app, profile, &brought),
                    Err(e) => {
                        tracing::debug!(service = service.as_str(), error = %e, "import failed")
                    }
                }
            }
            tokio::time::sleep(std::time::Duration::from_secs(60)).await;
        }
    });
}

/// Looks for updates in the background: some time after launch, then every few hours, sooner
/// after a failure (each platform's [`update::Schedule`]). Only while the app is on screen: a
/// phone in someone's pocket shouldn't download anything.
fn spawn_update_loop(app: AppHandle, in_foreground: fn(&AppHandle) -> BoxFuture<'static, bool>) {
    tauri::async_runtime::spawn(async move {
        let schedule = app.state::<update::Updates>().schedule();
        app.state::<update::Updates>().start(&app).await;
        tokio::time::sleep(schedule.first).await;
        let mut failures = 0u32;
        // By the wall clock, looked at every minute: a sleeping phone stops the monotonic one,
        // and an app reopened after days should look at once, not hours later.
        let mut next = std::time::SystemTime::now();
        loop {
            if update::still_to_come(next, std::time::SystemTime::now(), update::RECHECK)
                && !app.state::<update::Updates>().lost(&app)
            {
                tokio::time::sleep(std::time::Duration::from_secs(60)).await;
                continue;
            }
            if QUITTING.load(Ordering::SeqCst) || !on_screen(&app, in_foreground).await {
                tokio::time::sleep(std::time::Duration::from_secs(60)).await;
                continue;
            }
            let status = app.state::<update::Updates>().check(&app, false).await;
            let wait = match status.error.as_deref() {
                None => {
                    failures = 0;
                    update::next_check(&schedule, 0)
                }
                // Held back (mobile data, a video playing): nothing failed, look again soon.
                Some(error) if update::held_back(error) => schedule.held,
                Some(_) => {
                    failures = failures.saturating_add(1);
                    update::next_check(&schedule, failures)
                }
            };
            next = std::time::SystemTime::now() + wait;
        }
    });
}

#[cfg(test)]
mod tests {
    // Two rustls backends are compiled in (ring and aws-lc-rs, via different dependencies):
    // without a default, any code building a TLS config without naming one panics, and with
    // panic = "abort" that closes the app.
    #[test]
    fn a_tls_provider_is_installed() {
        super::install_tls_provider();
        assert!(rustls::crypto::CryptoProvider::get_default().is_some());
        super::install_tls_provider(); // a second call is harmless
    }
}
