//! SPIKE: calls into tutio-core from a browser. Each export returns a JSON string or throws.
use std::time::Duration;
use tutio_core::autopick::{self, Found, History, Prefs};
use tutio_core::types::Stream;
use tutio_core::{AddonClient, Store};
use wasm_bindgen::prelude::*;

fn js<E: std::fmt::Display>(e: E) -> JsValue {
    JsValue::from_str(&e.to_string())
}

/// Install (fetch + validate) an add-on manifest through tutio-core's reqwest client.
#[wasm_bindgen]
pub async fn install(url: String) -> Result<String, JsValue> {
    let client = AddonClient::new(Duration::from_secs(10));
    let addon = client.install(&url).await.map_err(js)?;
    serde_json::to_string(&addon.manifest).map_err(js)
}

/// One catalog page, through the same client.
#[wasm_bindgen]
pub async fn catalog(url: String, kind: String, id: String) -> Result<String, JsValue> {
    let client = AddonClient::new(Duration::from_secs(10));
    let addon = client.install(&url).await.map_err(js)?;
    let page = client.catalog(&addon, &kind, &id, &[]).await.map_err(js)?;
    Ok(format!("{} items, first: {}", page.len(), page.first().map(|m| m.name.as_str()).unwrap_or("-")))
}

/// The automatic source choice over a stream list (pure: autopick uses only `types`).
#[wasm_bindgen]
pub fn rank(streams_json: String) -> Result<String, JsValue> {
    let streams: Vec<Stream> = serde_json::from_str(&streams_json).map_err(js)?;
    let found = vec![Found {
        addon_url: "https://addon.example/manifest.json".into(),
        addon_name: "Example".into(),
        position: 0,
        streams,
        elapsed_ms: 100,
    }];
    let ranked = autopick::rank(&found, &History::default(), &Prefs::default());
    serde_json::to_string(&ranked).map_err(js)
}

/// The store on SQLite's in-memory VFS: migrations, a setting, a library row (uses the clock).
#[wasm_bindgen]
pub fn store_memory(touch_clock: bool) -> Result<String, JsValue> {
    let store = Store::open_in_memory().map_err(js)?;
    store.set_setting("spike", "ok").map_err(js)?;
    let v = store.setting("spike").map_err(js)?;
    if touch_clock {
        store
            .add_to_library(1, "tt0111161", "movie", "Spike", None)
            .map_err(js)?;
    }
    Ok(format!("migrated, setting = {v:?}, clock touched = {touch_clock}"))
}

/// Install the OPFS sync-access-handle pool VFS (dedicated Worker only), then open a file DB
/// through Store::open and count how many times this page opened it.
#[wasm_bindgen]
pub async fn store_opfs() -> Result<String, JsValue> {
    use sqlite_wasm_vfs::sahpool::{OpfsSAHPoolCfg, install};
    install::<sqlite_wasm_rs::WasmOsCallback>(&OpfsSAHPoolCfg::default(), true)
        .await
        .map_err(|e| JsValue::from_str(&format!("{e:?}")))?;
    let store = Store::open("tutio.db").map_err(js)?;
    let n: i64 = store
        .setting("spike.opens")
        .map_err(js)?
        .and_then(|s| s.parse().ok())
        .unwrap_or(0)
        + 1;
    store.set_setting("spike.opens", &n.to_string()).map_err(js)?;
    Ok(format!("OPFS database opened {n} time(s)"))
}

/// Something that reads std::time::Instant (the gatherer's deadline).
#[wasm_bindgen]
pub fn instant() -> String {
    let t = std::time::Instant::now();
    format!("{:?}", t.elapsed())
}
