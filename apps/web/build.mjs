// Builds Tutio in the browser into apps/web/dist (docs/superpowers/specs/
// 2026-12-20-tutio-no-navegador-design.md): the core (crates/tutio-web) for wasm32 through
// wasm-bindgen, the worker that runs it, and the interface in web mode. site/app/build.mjs then
// serves it on app.tutio.online next to the account page.
//
// Needs the wasm32 target (`rustup target add wasm32-unknown-unknown`), a C compiler for it
// (CC_wasm32_unknown_unknown / AR_wasm32_unknown_unknown: clang and llvm-ar, for SQLite) and the
// wasm-bindgen CLI of the version Cargo.lock has (WASM_BINDGEN, or `wasm-bindgen` on the PATH).
// The build carries what CI builds the apps with: TUTIO_SUPABASE_URL and TUTIO_SUPABASE_KEY (the
// sync server; without them the account is unavailable) and TUTIO_TMDB_TOKEN (titles in the
// app's language and the kids filter; the decision of 2026-12-20 keeps it in the bundle).
//   node apps/web/build.mjs
import { execFileSync, execSync } from "node:child_process";
import { cpSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, statSync } from "node:fs";
import { dirname, join, relative } from "node:path";
import { fileURLToPath } from "node:url";
import { brotliCompressSync, constants } from "node:zlib";

const here = dirname(fileURLToPath(import.meta.url));
const root = join(here, "../..");

/** N-11: what the browser downloads to start (wasm, scripts, styles), compressed with brotli. */
export const MAX_DOWNLOAD = 2 * 1024 * 1024;

/** The wasm-bindgen version Cargo.lock pins: the CLI must be the same one. */
export function lockedBindgen(lock) {
  const m = lock.match(/name = "wasm-bindgen"\r?\nversion = "([^"]+)"/);
  if (!m) throw new Error("Cargo.lock has no wasm-bindgen");
  return m[1];
}

/** Every file under `dir`. */
function files(dir) {
  return readdirSync(dir, { withFileTypes: true }).flatMap((e) => {
    const p = join(dir, e.name);
    return e.isDirectory() ? files(p) : [p];
  });
}

/** The brotli size of the scripts, styles and wasm under `dir`. */
export function downloadSize(dir) {
  return files(dir)
    .filter((f) => /\.(js|mjs|css|wasm)$/.test(f))
    .reduce((sum, f) => {
      const params = { [constants.BROTLI_PARAM_QUALITY]: 11 };
      return sum + brotliCompressSync(readFileSync(f), { params }).length;
    }, 0);
}

/** Windows finds pnpm (a .cmd) only through a shell, which takes one command line. */
const viaShell = (cmd) => process.platform === "win32" && !/[\\/]/.test(cmd);
const quote = (a) => (/^[\w./:=@-]+$/.test(a) ? a : `"${a.replace(/"/g, '\\"')}"`);

function run(cmd, args, env = {}) {
  const options = { cwd: root, stdio: "inherit", env: { ...process.env, ...env } };
  if (viaShell(cmd)) execSync([cmd, ...args].map(quote).join(" "), options);
  else execFileSync(cmd, args, options);
}

/** Builds everything into `out`. */
export function buildWeb({ out = join(here, "dist") } = {}) {
  const version = lockedBindgen(readFileSync(join(root, "Cargo.lock"), "utf8"));
  const bindgen = process.env.WASM_BINDGEN || "wasm-bindgen";
  const found = (viaShell(bindgen) ? execSync(`${bindgen} --version`, { encoding: "utf8" }) : execFileSync(bindgen, ["--version"], { encoding: "utf8" })).trim();
  if (!found.endsWith(version)) throw new Error(`${bindgen} is ${found}; Cargo.lock has wasm-bindgen ${version}`);

  rmSync(out, { recursive: true, force: true });
  mkdirSync(out, { recursive: true });
  // The browser build is a cdylib; native builds of the workspace keep the plain library.
  run("cargo", ["rustc", "-p", "tutio-web", "--release", "--target", "wasm32-unknown-unknown", "--crate-type", "cdylib"]);
  const target = process.env.CARGO_TARGET_DIR || join(root, "target");
  const wasm = join(target, "wasm32-unknown-unknown/release/tutio_web.wasm");
  run(bindgen, ["--target", "web", "--no-typescript", "--out-dir", join(out, "pkg"), wasm]);
  // The interface in web mode (VITE_TUTIO_WEB, read by src/lib/api.ts) into packages/ui/build-web.
  run("pnpm", ["--filter", "@tutio/ui", "build"], { VITE_TUTIO_WEB: "1" });
  cpSync(join(root, "packages/ui/build-web"), out, { recursive: true });
  cpSync(join(here, "worker.js"), join(out, "tutio-worker.js"));
  return out;
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  const out = buildWeb();
  const size = downloadSize(out);
  const mb = (n) => (n / 1024 / 1024).toFixed(2);
  console.log(`built ${relative(root, out)}: ${mb(size)} MB to download (brotli), limit ${mb(MAX_DOWNLOAD)} MB`);
  if (size > MAX_DOWNLOAD) {
    console.error("over N-11's limit");
    process.exit(1);
  }
  if (!existsSync(join(out, "index.html")) || !statSync(join(out, "pkg/tutio_web_bg.wasm")).size) process.exit(1);
}
