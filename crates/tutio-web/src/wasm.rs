//! The browser glue: what `apps/web/worker.js` calls. `start` opens the database in the
//! browser's private storage (OPFS, through the "sync access handle pool" VFS, which only a
//! dedicated worker has) and builds the state; `call` answers one command with JSON text.
//! The worker holds a Web Lock before calling `start`, so one tab at a time owns the database.

use std::cell::RefCell;
use std::rc::Rc;

use futures::future::LocalBoxFuture;
use sqlite_wasm_rs::vfs::VfsFilesManager;
use sqlite_wasm_vfs::sahpool::{OpfsSAHPoolCfg, OpfsSAHPoolUtil, install};
use tutio_core::Store;
use wasm_bindgen::prelude::*;

use crate::{Config, Host, Web, err};

/// The database's name in the pool.
const DB: &str = "tutio.db";

thread_local! {
    static WEB: RefCell<Option<Rc<Web>>> = const { RefCell::new(None) };
}

/// The worker around the core.
struct Worker {
    /// Called with an event's name (`sync-changed`, `addons-changed`, `streams`, `subtitles`) and
    /// its data as JSON text.
    on_event: js_sys::Function,
    pool: OpfsSAHPoolUtil,
}

impl Host for Worker {
    fn emit_with(&self, event: &str, payload: serde_json::Value) {
        let _ = self.on_event.call2(
            &JsValue::NULL,
            &JsValue::from_str(event),
            &JsValue::from_str(&payload.to_string()),
        );
    }

    fn spawn(&self, task: LocalBoxFuture<'static, ()>) {
        wasm_bindgen_futures::spawn_local(task);
    }

    fn fresh_store(&self) -> Result<Store, String> {
        self.pool.clear().map_err(|e| format!("{e:?}"))?;
        Store::open(DB).map_err(err)
    }
}

/// A value baked in at build time, empty counting as none.
fn built(value: Option<&'static str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_owned)
}

/// What this build carries (the same variables CI builds the apps with).
fn config() -> Config {
    let server =
        built(option_env!("TUTIO_SUPABASE_URL")).zip(built(option_env!("TUTIO_SUPABASE_KEY")));
    Config {
        tmdb_token: built(option_env!("TUTIO_TMDB_TOKEN")),
        server,
        trakt: built(option_env!("TUTIO_TRAKT_CLIENT_ID")),
        simkl: built(option_env!("TUTIO_SIMKL_CLIENT_ID")),
    }
}

/// Opens the database and builds the state. `on_event` hears the events for the page. Fails
/// (`NoModificationAllowedError` in the message) while another worker still holds the files:
/// the worker waits a moment and tries again.
#[wasm_bindgen]
pub async fn start(on_event: js_sys::Function) -> Result<(), JsValue> {
    if WEB.with(|w| w.borrow().is_some()) {
        return Ok(());
    }
    let pool = install::<sqlite_wasm_rs::WasmOsCallback>(&OpfsSAHPoolCfg::default(), true)
        .await
        .map_err(|e| JsValue::from_str(&format!("{e:?}")))?;
    let store = Store::open(DB).map_err(|e| JsValue::from_str(&err(e)))?;
    let web = Web::new(store, config(), Box::new(Worker { on_event, pool }))
        .map_err(|e| JsValue::from_str(&e))?;
    web.start();
    WEB.with(|w| *w.borrow_mut() = Some(web));
    Ok(())
}

/// One command: its name and its arguments as JSON text. Answers JSON text, or throws the
/// error text the interface reads.
#[wasm_bindgen]
pub async fn call(cmd: String, args: String) -> Result<String, JsValue> {
    let web = WEB
        .with(|w| w.borrow().clone())
        .ok_or_else(|| JsValue::from_str("not_started"))?;
    let args = serde_json::from_str(&args).unwrap_or(serde_json::Value::Null);
    match web.call(&cmd, args).await {
        Ok(value) => Ok(value.to_string()),
        Err(e) => Err(JsValue::from_str(&e)),
    }
}
