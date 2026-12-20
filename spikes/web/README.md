# SPIKE, NOT PRODUCT CODE: Tutio in a web browser (2026-12-20)

A throwaway probe answering one question: does `tutio-core` run in a browser? Nothing here is
built by CI, nothing here ships, and no product file depends on it. Delete it when the web
version starts for real.

## What is here

- `core-wasm32.patch`: the smallest change that lets `tutio-core` compile for
  `wasm32-unknown-unknown`. On wasm it drops the client-level timeouts, reads the body with
  `bytes()` (which loses the 16 MiB cap) and uses non-`Send` futures in `autopick/gather.rs`.
  It does not fix the runtime traps listed below.
- `core-wasm/`: a `cdylib` (outside the Cargo workspace) that exports a few core calls through
  wasm-bindgen.
- `page/`: `index.html` runs those calls on the main thread and probes the codecs;
  `worker.js` runs the core in a dedicated worker, which is where OPFS works.

## Run it

```sh
git apply spikes/web/core-wasm32.patch          # revert afterwards: git checkout -- crates/tutio-core
rustup target add wasm32-unknown-unknown         # for the toolchain pinned in rust-toolchain.toml
export CC_wasm32_unknown_unknown=C:/Tools/sdk/llvm/bin/clang.exe AR_wasm32_unknown_unknown=C:/Tools/sdk/llvm/bin/llvm-ar.exe
cd spikes/web/core-wasm && CARGO_TARGET_DIR=../../../target cargo build --release --target wasm32-unknown-unknown
wasm-bindgen --target web --out-dir ../page/pkg ../../../target/wasm32-unknown-unknown/release/tutio_core_wasm_spike.wasm   # wasm-bindgen-cli =0.2.130
python -m http.server 8765 --bind 127.0.0.1 --directory ../page
```

Open http://127.0.0.1:8765/. `window.results` holds the outcome of each call.

## Results (Chromium 156, Windows 11)

| Call | Outcome |
|---|---|
| `AddonClient::install(Cinemeta)` through reqwest on `fetch` | ok, 614 ms |
| `catalog(movie/top)`: follows a 307 to `cinemeta-catalogs.strem.io` | ok, 50 items |
| `autopick::rank` on four labelled streams | ok, 4 ms: 1080p > 720p > 2160p x265 10bit > CAM |
| `Store::open_in_memory` (all migrations) + a setting | ok, 53 ms |
| A library write, which calls `clock::now()` → `SystemTime::now()` | **traps (`unreachable`)** |
| `std::time::Instant::now()` | **traps (`unreachable`)** |
| OPFS sahpool VFS on the main thread | `NotSupported` |
| OPFS sahpool + `Store::open("tutio.db")` in a dedicated worker | ok; the data survives a reload ("opened 2 times") |
| A second worker while another holds the database | `NoModificationAllowedError`: access handles are exclusive |

Size: 2.6 MB of wasm, 0.95 MB gzip, 0.71 MB brotli (release build, no `wasm-opt`, no LTO).
