// SPIKE: instantiate the core and fetch Cinemeta under the page's CSP.
import init, * as core from "./pkg/tutio_core_wasm_spike.js";
const r = (window.results = { csp: document.querySelector("meta[http-equiv]").content });
try { await init(); r.init = "ok"; r.install = JSON.parse(await core.install("https://v3-cinemeta.strem.io/manifest.json")).id; }
catch (e) { r.err = String(e).slice(0, 200); }
document.getElementById("out").textContent = JSON.stringify(r, null, 2);
