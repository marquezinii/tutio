//! Android player: forwards mpv-style calls to the Kotlin `PlayerPlugin` (Media3), in order.
//! The plugin lives in `gen/android/app/src/main/java/app/tutio/android/PlayerPlugin.kt`.

use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::plugin::{Builder, PluginHandle, TauriPlugin};
use tauri::{AppHandle, Manager, Wry};
use tokio::sync::{mpsc, oneshot};

use tutio_shell::{BoxFuture, SharedPlayer};

use crate::translate::{self, Call};

struct Handle(PluginHandle<Wry>);

/// Registers the Kotlin plugin. Its events don't cross Rust: Kotlin hands them straight to the
/// page's `player` listener (`window.__tutioPlayer`, set by `listen` in `packages/ui`'s `api.ts`).
pub fn plugin() -> TauriPlugin<Wry> {
    Builder::new("tutio-player")
        .setup(|app, api| {
            let handle = api.register_android_plugin("app.tutio.android", "PlayerPlugin")?;
            app.manage(Handle(handle));
            Ok(())
        })
        .build()
}

/// How much of each edge the phone's status and navigation bars take, in CSS pixels.
#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Insets {
    pub top: f64,
    pub bottom: f64,
    pub left: f64,
    pub right: f64,
}

/// Where the system bars are, so the page can lay out edge to edge. Asked by the page at
/// startup, since it may reload.
#[tauri::command]
pub async fn device_insets(app: AppHandle) -> Insets {
    let handle = app.state::<Handle>().0.clone();
    handle
        .run_mobile_plugin_async("insets", json!({}))
        .await
        .unwrap_or_default()
}

/// Whether the activity is started (on screen). Unknown counts as yes, so sync never stops
/// for good because of a plugin hiccup.
pub fn in_foreground(app: &AppHandle) -> BoxFuture<'static, bool> {
    let handle = app.state::<Handle>().0.clone();
    Box::pin(async move {
        handle
            .run_mobile_plugin_async::<Value>("foreground", json!({}))
            .await
            .ok()
            .and_then(|v| v.get("foreground").and_then(Value::as_bool))
            .unwrap_or(true)
    })
}

pub fn create(app: &AppHandle) -> anyhow::Result<SharedPlayer> {
    Ok(Arc::new(Player::new(app)?))
}

enum Job {
    Call(Call),
    State(oneshot::Sender<Value>),
}

/// Calls run one after another on a worker task, never on the caller's thread: Android runs
/// plugin commands on the main thread, which must never wait on itself.
pub struct Player {
    tx: mpsc::UnboundedSender<Job>,
    /// mpv's `http-header-fields`, as last set: sent with the next `load`.
    headers: Mutex<String>,
}

/// Bound on each Kotlin plugin call so one hung main-thread invocation cannot wedge every
/// subsequent player command or `get()` reply.
const PLUGIN_CALL_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

impl Player {
    pub fn new(app: &AppHandle) -> anyhow::Result<Self> {
        let handle = app.state::<Handle>().0.clone();
        let (tx, mut rx) = mpsc::unbounded_channel::<Job>();
        tauri::async_runtime::spawn(async move {
            while let Some(job) = rx.recv().await {
                match job {
                    Job::Call(c) => {
                        match tokio::time::timeout(
                            PLUGIN_CALL_TIMEOUT,
                            handle.run_mobile_plugin_async::<Value>(c.method, c.payload),
                        )
                        .await
                        {
                            Ok(Ok(_)) => {}
                            Ok(Err(e)) => {
                                tracing::warn!(method = c.method, error = %e, "player call failed");
                            }
                            Err(_) => {
                                tracing::warn!(method = c.method, "player call timed out");
                            }
                        }
                    }
                    Job::State(reply) => {
                        let state = match tokio::time::timeout(
                            PLUGIN_CALL_TIMEOUT,
                            handle.run_mobile_plugin_async::<Value>("state", json!({})),
                        )
                        .await
                        {
                            Ok(Ok(v)) => v,
                            Ok(Err(e)) => {
                                tracing::warn!(error = %e, "player state call failed");
                                Value::Null
                            }
                            Err(_) => {
                                tracing::warn!("player state call timed out");
                                Value::Null
                            }
                        };
                        let _ = reply.send(state);
                    }
                }
            }
        });
        Ok(Self {
            tx,
            headers: Mutex::default(),
        })
    }

    fn send(&self, call: Option<Call>) -> anyhow::Result<()> {
        if let Some(call) = call {
            self.tx
                .send(Job::Call(call))
                .map_err(|_| anyhow::anyhow!("player closed"))?;
        }
        Ok(())
    }
}

impl tutio_shell::Player for Player {
    fn set_property(&self, name: &str, value: &str) -> anyhow::Result<()> {
        if name == "http-header-fields" {
            // Sent with the next `load`, as mpv does.
            *self.headers.lock().unwrap() = value.to_owned();
            return Ok(());
        }
        self.send(translate::set(name, value))
    }

    fn command(&self, args: &[&str]) -> anyhow::Result<()> {
        self.send(translate::command(args))
    }

    fn load(&self, url: &str, start_secs: Option<f64>) -> anyhow::Result<()> {
        let headers = translate::headers(&self.headers.lock().unwrap());
        self.send(Some(Call {
            method: "open",
            payload: json!({ "url": url, "headers": headers, "start": start_secs }),
        }))
    }

    fn get<'a>(&'a self, name: &'a str) -> BoxFuture<'a, anyhow::Result<Option<String>>> {
        Box::pin(async move {
            let (tx, rx) = oneshot::channel();
            self.tx
                .send(Job::State(tx))
                .map_err(|_| anyhow::anyhow!("player closed"))?;
            Ok(translate::read(&rx.await?, name))
        })
    }
}
