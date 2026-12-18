//! Android half of the silent updater: the background loop (`tutio_shell::update`) calls
//! `prepare`, which downloads and checks the newest APK and hands it to the Kotlin
//! `UpdatePlugin`. Kotlin installs it on its own the next time Tutio goes to the background
//! with nothing playing (Android 12+, once Tutio may install apps): no window, no tap.

use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Duration;

use serde_json::{Value, json};
use tauri::plugin::{Builder, PluginHandle, TauriPlugin};
use tauri::{AppHandle, Manager, Wry};
use tutio_shell::BoxFuture;
use tutio_shell::update::{Notice, NoticeTexts, Progress, Staged, Updater};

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
    kotlin_within(app, command, args, Duration::from_secs(10)).await
}

async fn kotlin_within(
    app: &AppHandle,
    command: &str,
    args: Value,
    limit: Duration,
) -> anyhow::Result<Value> {
    let handle = app.state::<Handle>().0.clone();
    let call = handle.run_mobile_plugin_async::<Value>(command, args);
    match tokio::time::timeout(limit, call).await {
        Ok(answer) => Ok(answer?),
        Err(_) => anyhow::bail!("update_timeout: {command} gave no answer"),
    }
}

/// How long Kotlin may take to check a staged APK: it reads the whole file (signers,
/// versionCode) on a worker that may be writing an install session at the same time.
const STAGE_LIMIT: Duration = Duration::from_secs(60);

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

/// `<sha256> <failures>`: a download that didn't match the feed's hash, and how many times in a
/// row. A release whose feed and APK disagree would otherwise cost the whole APK at every look.
fn corrupt_file(app: &AppHandle) -> anyhow::Result<PathBuf> {
    Ok(app.path().app_local_data_dir()?.join("update-corrupt"))
}

/// After this many mismatches only the person's own "Check for updates" tries that file again.
const CORRUPT_TRIES: u32 = 2;

async fn corrupt_count(app: &AppHandle, sha256: &str) -> u32 {
    let Ok(file) = corrupt_file(app) else {
        return 0;
    };
    let Ok(text) = tokio::fs::read_to_string(file).await else {
        return 0;
    };
    match text.split_once(' ') {
        Some((sha, count)) if sha.eq_ignore_ascii_case(sha256.trim()) => {
            count.trim().parse().unwrap_or(0)
        }
        _ => 0,
    }
}

async fn note_corrupt(app: &AppHandle, sha256: &str) {
    let count = corrupt_count(app, sha256).await.saturating_add(1);
    if let Ok(file) = corrupt_file(app) {
        tokio::fs::write(file, format!("{} {count}", sha256.trim()))
            .await
            .ok();
    }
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
    ["update_signature", "update_mismatch", "update_device"]
        .into_iter()
        .find(|code| text.contains(code))
}

/// One client for the feed and the APK. A server that stops answering mid-download must not
/// hold the loop for good.
fn http() -> anyhow::Result<&'static reqwest::Client> {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    if let Some(client) = CLIENT.get() {
        return Ok(client);
    }
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(30))
        .user_agent(concat!(
            "Tutio/",
            env!("CARGO_PKG_VERSION"),
            " (Android updater)"
        ))
        .build()
        .map_err(|e| anyhow::anyhow!("update_check: {e:#}"))?;
    Ok(CLIENT.get_or_init(|| client))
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
        let free = state
            .as_ref()
            .and_then(|s| s.get("freeBytes"))
            .and_then(Value::as_u64);
        let client = http()?;
        let feed: Feed = update::fetch(client, &feed_url(app))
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
        // A build Kotlin refused: not again. Whatever is staged from before still installs.
        if was_rejected(app, &feed.sha256).await {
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
            // Twice the wrong file: the release itself is broken. Wait for another one, unless
            // the person asks.
            if !manual && corrupt_count(app, &feed.sha256).await >= CORRUPT_TRIES {
                anyhow::bail!("update_corrupt");
            }
            update::remove_other_parts(&dir, feed.version_code).await;
            let got =
                update::download_verified(client, &feed.url, &feed.sha256, &apk, free, |d, t| {
                    progress(d, t)
                })
                .await;
            if let Err(e) = got {
                if e.to_string() == "update_corrupt" {
                    note_corrupt(app, &feed.sha256).await;
                }
                return Err(e);
            }
        }
        if let Ok(file) = corrupt_file(app) {
            tokio::fs::remove_file(file).await.ok();
        }
        let staged = kotlin_within(
            app,
            "stage",
            json!({
                "path": apk.to_string_lossy(),
                "versionCode": feed.version_code,
                "version": feed.version,
            }),
            STAGE_LIMIT,
        )
        .await;
        if let Err(e) = staged {
            // Not staged: what was staged before (and its APK) stays, and still installs.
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
        // Kotlin points at the new APK now: the older ones are spent.
        update::remove_others(&dir, Some(&apk)).await;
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

    /// Kotlin's word: it is what installs. No answer (a timeout): the status stays.
    fn staged<'a>(&'a self, app: &'a AppHandle) -> BoxFuture<'a, Option<Staged>> {
        Box::pin(async move {
            let state = kotlin_state(app).await?;
            let text = |key: &str| state.get(key).and_then(Value::as_str).map(str::to_owned);
            Some(Staged {
                ready: text("ready"),
                blocked: text("blocked"),
            })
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
                // No tap will help: installing would only fail again.
                Some("incompatible") => anyhow::bail!("update_signature"),
                Some("device") => anyhow::bail!("update_device"),
                Some("restricted") => anyhow::bail!("update_restricted"),
                _ => {}
            }
            tutio_shell::wind_down(app).await;
            kotlin(app, "installNow", json!({})).await?;
            Ok(())
        })
    }
}
