//! Tutio desktop shell: wires the core crates to the Svelte UI through Tauri commands.

mod commands;
mod player;
mod state;

use std::sync::OnceLock;
use std::time::Instant;

use tauri::Manager;

/// Process start, for the startup-time measurement reported by `app_ready`.
pub(crate) static STARTED: OnceLock<Instant> = OnceLock::new();

/// Gives rustls-platform-verifier the JVM and context, so HTTPS (addons, sync, trackers)
/// trusts the same certificates as the rest of the phone. Without it every HTTPS call panics.
#[cfg(target_os = "android")]
fn init_tls() {
    let ctx = ndk_context::android_context();
    // SAFETY: ndk-context holds the process's JavaVM and the app context, set by the
    // Android glue before our code runs; both outlive the app.
    let vm = unsafe { jni::JavaVM::from_raw(ctx.vm().cast()) };
    let result: Result<(), jni::errors::Error> = vm.attach_current_thread(|env| {
        // SAFETY: a valid global reference to the context, see above.
        let context = unsafe { jni::objects::JObject::from_raw(env, ctx.context().cast()) };
        rustls_platform_verifier::android::init_with_env(env, context)
    });
    if let Err(e) = result {
        tracing::error!(error = %e, "could not set up certificate checks");
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    STARTED.get_or_init(Instant::now);
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_env("TUTIO_LOG")
                .unwrap_or_else(|_| "info,librqbit=warn,tutio=debug".into()),
        )
        .init();

    let builder = tauri::Builder::default().plugin(tauri_plugin_updater::Builder::new().build());
    #[cfg(mobile)]
    let builder = builder.plugin(player::plugin());
    builder
        .setup(|app| {
            #[cfg(target_os = "android")]
            init_tls();
            let state = state::AppState::init(app.handle())?;
            app.manage(state);
            // Background sync: shortly after launch, then every two minutes while signed in.
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                loop {
                    let signed_in = handle
                        .state::<state::AppState>()
                        .sync_session
                        .lock()
                        .unwrap()
                        .is_some();
                    if signed_in {
                        let _ = commands::run_sync(&handle).await;
                    }
                    tokio::time::sleep(std::time::Duration::from_secs(120)).await;
                }
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::addons_list,
            commands::addon_install,
            commands::addon_remove,
            commands::addon_set_enabled,
            commands::addons_reorder,
            commands::board,
            commands::discover_catalogs,
            commands::cache_clear,
            commands::catalog,
            commands::meta,
            commands::streams,
            commands::auto_sources,
            commands::source_report,
            commands::source_stats_clear,
            commands::addons_editable,
            commands::search,
            commands::profiles_list,
            commands::profile_create,
            commands::profile_update,
            commands::profile_delete,
            commands::profile_switch,
            commands::continue_watching,
            commands::progress_remove,
            commands::watched_for,
            commands::watched_set,
            commands::setting_get,
            commands::setting_set,
            commands::import_sources,
            commands::import_nuvio,
            commands::import_stremio,
            commands::backup_export,
            commands::backup_import,
            commands::app_ready,
            commands::sync_status,
            commands::sync_sign_up,
            commands::sync_sign_in,
            commands::sync_request_reset,
            commands::sync_reset_password,
            commands::sync_sign_out,
            commands::sync_now,
            commands::sync_delete_account,
            commands::sync_configure,
            commands::update_check,
            commands::update_install,
            commands::progress_get,
            commands::progress_save,
            commands::library_list,
            commands::library_add,
            commands::library_remove,
            commands::play,
            commands::player_command,
            commands::player_set,
            commands::player_stop,
            commands::torrent_stats,
            commands::device_insets,
        ])
        .build(tauri::generate_context!())
        .expect("error while building Tutio")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                // Last chance to upload where the person stopped watching (bounded wait).
                // Skipped when the token needs refreshing: cutting a refresh short at the
                // deadline could leave a consumed token saved and sign the person out.
                let signed_in = app
                    .state::<state::AppState>()
                    .sync_session
                    .lock()
                    .unwrap()
                    .as_ref()
                    .is_some_and(|s| !s.needs_refresh());
                if signed_in {
                    let _ = tauri::async_runtime::block_on(tokio::time::timeout(
                        std::time::Duration::from_secs(4),
                        commands::run_sync(app),
                    ));
                }
                // Tutio streams, it does not archive: drop torrents and their cache on exit.
                let state = app.state::<state::AppState>();
                if let Some(engine) = state.engine.get() {
                    tauri::async_runtime::block_on(engine.shutdown());
                }
            }
        });
}
