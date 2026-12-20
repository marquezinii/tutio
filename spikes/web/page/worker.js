// SPIKE: the core in a dedicated worker, where OPFS sync access handles exist.
import init, * as core from "./pkg/tutio_core_wasm_spike.js";
await init();
const r = {};
try { r.opfs = await core.store_opfs(); } catch (e) { r.opfs_err = String(e); }
try { r.install = JSON.parse(await core.install("https://v3-cinemeta.strem.io/manifest.json")).id; } catch (e) { r.install_err = String(e); }
postMessage(r);
