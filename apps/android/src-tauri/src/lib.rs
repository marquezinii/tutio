//! Tutio for Android phones: Media3 for video (Kotlin `PlayerPlugin`), edge-to-edge layout.
//! Everything else the app does lives in `crates/tutio-shell` and `packages/ui`.
//!
//! `translate` and `update` are plain Rust, and their tests run on any machine (`cargo test -p tutio-android`);
//! the rest only builds for Android.

pub mod translate;
pub mod update;

#[cfg(target_os = "android")]
mod files;
#[cfg(target_os = "android")]
mod player;
#[cfg(target_os = "android")]
mod updater;

/// Gives rustls-platform-verifier the JVM and context, so HTTPS (addons, sync, trackers)
/// trusts the same certificates as the rest of the phone. Without it every HTTPS call panics.
#[cfg(target_os = "android")]
fn init_tls(_: &tauri::AppHandle) {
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

#[cfg(target_os = "android")]
#[tauri::mobile_entry_point]
pub fn run() {
    tutio_shell::init_logging();
    let builder = tauri::Builder::default()
        .plugin(player::plugin())
        .plugin(updater::plugin())
        .plugin(files::plugin());
    tutio_shell::run(
        builder,
        tauri::generate_context!(),
        tutio_shell::Platform {
            new_player: Box::new(player::create),
            updater: Box::new(updater::AndroidUpdater),
            commands: &["device_insets"],
            handler: Box::new(tauri::generate_handler![player::device_insets]),
            on_start: init_tls,
            open_window: tutio_shell::open_as_configured,
            in_foreground: player::in_foreground,
            network: updater::network,
            screens: |_, _| Vec::new(),
        },
    );
}
