//! Android half of the silent updater: the background loop (`tutio_shell::update`) calls
//! `prepare`, which downloads and checks the newest APK and hands it to the Kotlin
//! `UpdatePlugin`. Kotlin installs it on its own the next time Tutio goes to the background
//! with nothing playing (Android 12+, once Tutio may install apps): no window, no tap.

use std::path::PathBuf;

use serde_json::{Value, json};
use tauri::plugin::{Builder, PluginHandle, TauriPlugin};
use tauri::{AppHandle, Manager, Wry};
use tutio_shell::BoxFuture;
use tutio_shell::update::{Notice, NoticeTexts, Progress, Updater};

use crate::update::{self, Feed};

struct Handle(PluginHandle<Wry>);

/// Registers the Kotlin `UpdatePlugin` (installs the APK through the system's PackageInstaller).
pub fn plugin() -> TauriPlugin<Wry> {
    Builder::new("tutio-update")
        .setup(|app, api| {
            let handle = api.register_android_plugin("app.tutio.android", "UpdatePlugin")?;
            app.manage(Handle(handle));
            Ok(())
        })
        .build()
}

/// A plugin call that never answers must not hold the update loop (and its lock) for good.
async fn kotlin(app: &AppHandle, command: &str, args: Value) -> anyhow::Result<Value> {
    let handle = app.state::<Handle>().0.clone();
    let call = handle.run_mobile_plugin_async::<Value>(command, args);
    Ok(tokio::time::timeout(std::time::Duration::from_secs(10), call).await??)
}

/// The release feed. Debug builds may point at a test feed with the `update.feed` setting.
fn feed_url(app: &AppHandle) -> String {
    if cfg!(debug_assertions)
        && let Some(state) = app.try_state::<tutio_shell::state::AppState>()
    {
        let custom = state
            .store
            .lock()
            .unwrap()
            .setting("update.feed")
            .ok()
            .flatten();
        if let Some(url) = custom.filter(|u| !u.is_empty()) {
            return url;
        }
    }
    update::FEED_URL.to_owned()
}

/// In the app's own data, not its cache: Android may empty the cache at any time, and a
/// staged update would then point at nothing.
fn updates_dir(app: &AppHandle) -> anyhow::Result<PathBuf> {
    Ok(app.path().app_local_data_dir()?.join("updates"))
}

/// The SHA-256 of an APK Kotlin refused (not the build the feed announced, or signed by
/// another key): not downloaded again until the release changes. Next to `updates`, which is
/// emptied of everything but the current APK.
fn rejected_file(app: &AppHandle) -> anyhow::Result<PathBuf> {
    Ok(app.path().app_local_data_dir()?.join("update-rejected"))
}

async fn was_rejected(app: &AppHandle, sha256: &str) -> bool {
    let Ok(file) = rejected_file(app) else {
        return false;
    };
    tokio::fs::read_to_string(file)
        .await
        .is_ok_and(|s| s.trim().eq_ignore_ascii_case(sha256.trim()))
}

/// Kotlin's view: what is staged, this app's versionCode, whether a video is open.
async fn kotlin_state(app: &AppHandle) -> Option<Value> {
    kotlin(app, "state", json!({})).await.ok()
}

/// This app's versionCode, from Android; the version name's build number if Android can't say.
fn installed_code(app: &AppHandle, state: Option<&Value>) -> u64 {
    state
        .and_then(|s| s.get("installedCode"))
        .and_then(Value::as_u64)
        .or_else(|| update::version_code(&app.package_info().version.to_string()))
        .unwrap_or(0)
}

/// Kotlin's reason for refusing an APK, as the page shows it. Anything else (a timeout, the
/// plugin missing) is not a verdict on the file.
fn rejection(e: &anyhow::Error) -> Option<&'static str> {
    let text = format!("{e:#}");
    ["update_signature", "update_mismatch"]
        .into_iter()
        .find(|code| text.contains(code))
}

/// A server that stops answering mid-download must not hold the loop for good.
fn http() -> reqwest::Client {
    reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(15))
        .read_timeout(std::time::Duration::from_secs(30))
        .build()
        .unwrap_or_default()
}

pub struct AndroidUpdater;

impl AndroidUpdater {
    async fn prepare_inner(
        &self,
        app: &AppHandle,
        manual: bool,
        progress: Progress<'_>,
    ) -> anyhow::Result<Option<String>> {
        let dir = updates_dir(app)?;
        let state = kotlin_state(app).await;
        let watching = state
            .as_ref()
            .and_then(|s| s.get("watching"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let current_code = installed_code(app, state.as_ref());
        let feed: Feed = update::fetch(&http(), &feed_url(app))
            .await
            .map_err(|e| anyhow::anyhow!("update_check: {e:#}"))?;
        // APKs left in the cache by the builds before this one.
        if let Ok(old) = app.path().app_cache_dir() {
            tokio::fs::remove_dir_all(old.join("updates")).await.ok();
        }
        let Some(feed) = Some(feed).filter(|f| update::newer(f, current_code)) else {
            // Up to date (or just updated): what an earlier version left is spent.
            update::remove_others(&dir, None).await;
            kotlin(app, "clear", json!({})).await.ok();
            return Ok(None);
        };
        let apk = dir.join(update::apk_name(feed.version_code));
        if was_rejected(app, &feed.sha256).await {
            update::remove_others(&dir, None).await;
            anyhow::bail!("update_mismatch");
        }
        if !update::already_downloaded(&apk, &feed.sha256).await {
            // Not in the middle of a film: the download competes with the stream. The
            // person's own "Check for updates" goes ahead.
            if !manual && watching {
                anyhow::bail!("update_watching");
            }
            // Tens of MB nobody asked for: only on Wi-Fi (or another unmetered network),
            // unless the person pressed "Check for updates".
            if !manual && metered(app).await {
                anyhow::bail!("update_metered");
            }
            update::download_verified(&http(), &feed.url, &feed.sha256, &apk, |d, t| {
                progress(d, t)
            })
            .await?;
        }
        update::remove_others(&dir, Some(&apk)).await;
        let staged = kotlin(
            app,
            "stage",
            json!({
                "path": apk.to_string_lossy(),
                "versionCode": feed.version_code,
                "version": feed.version,
            }),
        )
        .await;
        if let Err(e) = staged {
            let Some(why) = rejection(&e) else {
                return Err(e);
            };
            tracing::warn!(error = %format!("{e:#}"), "update APK refused");
            tokio::fs::remove_file(&apk).await.ok();
            if let Ok(file) = rejected_file(app) {
                tokio::fs::write(file, &feed.sha256).await.ok();
            }
            anyhow::bail!(why);
        }
        Ok(Some(feed.version))
    }
}

/// Whether the phone is on a metered network (mobile data). Unknown counts as metered.
async fn metered(app: &AppHandle) -> bool {
    kotlin(app, "network", json!({}))
        .await
        .ok()
        .and_then(|v| v.get("metered").and_then(Value::as_bool))
        .unwrap_or(true)
}

impl Updater for AndroidUpdater {
    /// At launch: APKs of builds already installed (an update went in) are spent.
    fn start<'a>(&'a self, app: &'a AppHandle) -> BoxFuture<'a, Option<String>> {
        Box::pin(async move {
            let state = kotlin_state(app).await;
            let installed = installed_code(app, state.as_ref());
            if let Ok(dir) = updates_dir(app)
                && installed > 0
            {
                update::remove_installed(&dir, installed).await;
            }
            None
        })
    }

    fn restored<'a>(&'a self, app: &'a AppHandle) -> BoxFuture<'a, Option<String>> {
        Box::pin(async move {
            let state = kotlin_state(app).await?;
            state
                .get("ready")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
    }

    fn prepare<'a>(
        &'a self,
        app: &'a AppHandle,
        manual: bool,
        progress: Progress<'a>,
    ) -> BoxFuture<'a, anyhow::Result<Option<String>>> {
        Box::pin(self.prepare_inner(app, manual, progress))
    }

    fn blocked<'a>(&'a self, app: &'a AppHandle) -> BoxFuture<'a, Option<String>> {
        Box::pin(async move {
            let state = kotlin(app, "state", json!({})).await.ok()?;
            state
                .get("blocked")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
    }

    fn hold<'a>(&'a self, app: &'a AppHandle, ms: u64) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            kotlin(app, "hold", json!({ "ms": ms })).await.ok();
        })
    }

    fn notice<'a>(&'a self, app: &'a AppHandle, texts: NoticeTexts) -> BoxFuture<'a, Notice> {
        Box::pin(async move {
            match kotlin(app, "notice", json!(texts)).await {
                Ok(answer) => serde_json::from_value(answer).unwrap_or_default(),
                Err(e) => {
                    tracing::warn!(error = %format!("{e:#}"), "update notice unavailable");
                    Notice::default()
                }
            }
        })
    }

    /// The person tapped the button in Settings: without the install switch, open it;
    /// otherwise install now (the system may show its own confirmation on older Android).
    fn apply<'a>(&'a self, app: &'a AppHandle) -> BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(async move {
            // Nothing staged any more (installed meanwhile, or cleared): don't wind the app
            // down for nothing. If Kotlin can't say, go ahead: the install itself will tell.
            let state = kotlin_state(app).await;
            if state
                .as_ref()
                .is_some_and(|s| s.get("ready").and_then(Value::as_str).is_none())
            {
                anyhow::bail!("no_pending_update");
            }
            match state
                .as_ref()
                .and_then(|s| s.get("blocked"))
                .and_then(Value::as_str)
            {
                Some("permission" | "autoblocker") => {
                    kotlin(app, "openPermission", json!({})).await?;
                    return Ok(());
                }
                // Signed by another key: installing would only fail again.
                Some("incompatible") => anyhow::bail!("update_signature"),
                _ => {}
            }
            tutio_shell::wind_down(app).await;
            kotlin(app, "installNow", json!({})).await?;
            Ok(())
        })
    }
}
