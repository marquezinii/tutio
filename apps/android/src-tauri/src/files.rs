//! Files the person keeps (backups) go to the phone's shared Downloads, through the Kotlin
//! `FilesPlugin`. Tauri's `download_dir()` on Android is the app's own folder: no files app
//! shows it, and it is deleted with the app, taking the backup with it.

use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::{Value, json};

static NEXT_EXPORT: AtomicU64 = AtomicU64::new(0);
use tauri::plugin::{Builder, PluginHandle, TauriPlugin};
use tauri::{AppHandle, Manager, Wry};
use tutio_shell::BoxFuture;
use tutio_shell::commands::backup::DownloadSaver;

struct Handle(PluginHandle<Wry>);

/// Registers the Kotlin `FilesPlugin` and tells the shell's backup export to save through it.
pub fn plugin() -> TauriPlugin<Wry> {
    Builder::new("tutio-files")
        .setup(|app, api| {
            let handle = api.register_android_plugin("app.tutio.android", "FilesPlugin")?;
            app.manage(Handle(handle));
            app.manage(DownloadSaver(saver));
            Ok(())
        })
        .build()
}

fn saver(
    app: AppHandle,
    name: String,
    bytes: Vec<u8>,
) -> BoxFuture<'static, anyhow::Result<String>> {
    Box::pin(async move { save_download(&app, &name, bytes).await })
}

/// Save `bytes` as `name` in the shared Downloads and return where the person finds it
/// ("Downloads/<name>"; Android renames a file that would clash). Android 10+ only, where
/// MediaStore needs no storage permission; older versions answer an error and the caller
/// keeps the file in the app's folder.
pub async fn save_download(app: &AppHandle, name: &str, bytes: Vec<u8>) -> anyhow::Result<String> {
    // Handed over as a file, like the update APK: no megabytes of base64 through the bridge.
    let dir = app.path().app_cache_dir()?.join("exports");
    tokio::fs::create_dir_all(&dir).await?;
    let seq = NEXT_EXPORT.fetch_add(1, Ordering::Relaxed);
    let staged = dir.join(format!("{seq}-{name}"));
    tokio::fs::write(&staged, &bytes).await?;
    let handle = app.state::<Handle>().0.clone();
    let saved = handle
        .run_mobile_plugin_async::<Value>(
            "saveDownload",
            json!({
                "path": staged.to_string_lossy(),
                "name": name,
                "mime": "application/json",
            }),
        )
        .await
        .map_err(anyhow::Error::from);
    tokio::fs::remove_file(&staged).await.ok();
    let saved = saved?;
    let shown = saved
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or(name)
        .to_owned();
    Ok(format!("Downloads/{shown}"))
}
