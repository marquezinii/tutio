// @ts-nocheck a plain script: the interface's type check only reaches it through e2e/pwa.spec.ts
// Builds Tutio in the browser into apps/web/dist (docs/superpowers/specs/
// 2026-12-20-tutio-no-navegador-design.md): the core (crates/tutio-web) for wasm32 through
// wasm-bindgen, the worker that runs it, the interface in web mode and the service worker that
// keeps them all in the browser (sw.js). site/app/build.mjs then serves it on app.tutio.online
// next to the account page.
//
// Needs the wasm32 target (`rustup target add wasm32-unknown-unknown`), a C compiler for it
// (CC_wasm32_unknown_unknown / AR_wasm32_unknown_unknown: clang and llvm-ar, for SQLite) and the
// wasm-bindgen CLI of the version Cargo.lock has (WASM_BINDGEN, or `wasm-bindgen` on the PATH).
// The build carries what CI builds the apps with: TUTIO_SUPABASE_URL and TUTIO_SUPABASE_KEY (the
// sync server; without them the account is unavailable) and TUTIO_TMDB_TOKEN (titles in the
// app's language and the kids filter; the decision of 2026-12-20 keeps it in the bundle).
//   node apps/web/build.mjs
import { execFileSync, execSync } from "node:child_process";
import { createHash } from "node:crypto";
import { cpSync, mkdirSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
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

/** The addresses of the files under `dir`. */
export const addresses = (dir) => files(dir).map((f) => `/${relative(dir, f).replaceAll("\\", "/")}`);

/** Never kept by the service worker: itself, the page (kept as the app's page), what tells a new
 * build apart, and what only the browser's install dialog reads. */
const NOT_KEPT = /^\/(?:sw\.js|index\.html|manifest\.webmanifest|_app\/version\.json)$|^\/icons\//;
/** Kept once used instead of at the start: the portraits, and the scripts few visits need (over
 * 256 KB: hls.js, for browsers without HLS of their own). */
const KEPT_LATER = (path, size) => path.startsWith("/avatars/") || (path.endsWith(".js") && size > 256 * 1024);

/**
 * Writes the service worker (sw.js) into `dir`, a finished build, with the version's files in it:
 * the ones at `paths`, each with its sha256. `salt`: what else makes it another version (the
 * host's headers, which are kept with each file).
 */
export function stampWorker(dir, paths = addresses(dir), salt = "") {
  const sha = (data) => createHash("sha256").update(data);
  const page = readFileSync(join(dir, "index.html"), "utf8");
  const start = page.match(/\/_app\/immutable\/entry\/start\.[\w-]+\.js/)?.[0];
  if (!start) throw new Error("index.html doesn't start SvelteKit: sw.js can't tell its version");
  const build = { version: "", start, files: {}, later: {} };
  for (const path of paths.filter((p) => !NOT_KEPT.test(p)).sort()) {
    const data = readFileSync(join(dir, path));
    build[KEPT_LATER(path, data.length) ? "later" : "files"][path] = sha(data).digest("base64");
  }
  build.version = sha(JSON.stringify([build, page, salt])).digest("hex").slice(0, 16);
  const worker = readFileSync(join(here, "sw.js"), "utf8");
  const line = /^const BUILD = .*$/m;
  if (!line.test(worker)) throw new Error("sw.js changed: no BUILD line");
  writeFileSync(join(dir, "sw.js"), worker.replace(line, () => `const BUILD = ${JSON.stringify(build)};`));
  return build;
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

/**
 * The page the browser opens, from the interface's own (`html`, shared with the apps): it may be
 * zoomed (the apps lock that; a web page must not), it has a name, colours and icons for a
 * browser's tab, search and home screen, and it shows Tutio's mark while the program downloads
 * (`#boot`, taken out by the interface's +layout.svelte when it has something to show). Where the
 * interface never starts (a script that didn't come, a browser too old for it), nothing would take
 * it out: after 30 s, later than the interface's own "taking long" notice, it offers a reload. No
 * script here: the CSP only allows the ones SvelteKit writes.
 */
export function webPage(html) {
  const swap = (text, from, to) => {
    if (!text.includes(from)) throw new Error(`packages/ui/src/app.html changed: no ${from}`);
    return text.replace(from, () => to);
  };
  let page = html;
  page = swap(page, "initial-scale=1, minimum-scale=1, maximum-scale=1, user-scalable=no,", "initial-scale=1,");
  page = swap(page, "<title>Tutio</title>", HEAD);
  page = swap(page, "<body>", `<body>\n${BOOT}`);
  return page;
}

const HEAD = `<title>Tutio</title>
    <meta name="description" content="Tutio in your browser: your add-ons, your library and where you stopped, the same as on your other devices." />
    <meta name="theme-color" content="#0d1019" />
    <link rel="manifest" href="/manifest.webmanifest" />
    <link rel="apple-touch-icon" href="/icons/apple-touch-icon.png" />
    <link rel="preload" as="image" href="/brand/mark-dark-bg.png" />
    <style>
      html { background: #0d1019; }
      #boot { position: fixed; inset: 0; z-index: 1; display: grid; place-content: center; justify-items: center; gap: 28px; background: #0d1019; color: #f5f5f5; font: 16px/1.5 system-ui, sans-serif; }
      #boot i { display: block; width: 120px; height: 3px; border-radius: 2px; overflow: hidden; background: rgba(245, 245, 245, 0.12); }
      #boot i::after { content: ""; display: block; width: 40%; height: 100%; border-radius: 2px; background: #f5f5f5; animation: boot 1.4s ease-in-out infinite; }
      #boot p { max-width: 32ch; margin: 0; padding: 0 24px; text-align: center; }
      #boot a { position: absolute; top: calc(50% + 72px); left: 50%; transform: translateX(-50%); width: max-content; max-width: 100%; padding: 12px 20px; color: inherit; text-decoration: underline; visibility: hidden; animation: boot-late 0s 30s forwards; }
      @keyframes boot { from { transform: translateX(-100%); } to { transform: translateX(250%); } }
      @keyframes boot-late { to { visibility: visible; } }
      @media (prefers-reduced-motion: reduce) { #boot i::after { width: 100%; animation: none; opacity: 0.5; } }
    </style>`;

const BOOT = `    <div id="boot" role="status" aria-label="Tutio">
      <img src="/brand/mark-dark-bg.png" alt="" width="72" height="72" />
      <i></i>
      <a href="">Taking too long? Reload the page.</a>
      <noscript><style>#boot i, #boot a { display: none; }</style><p>Tutio needs JavaScript to run in the browser.</p></noscript>
    </div>`;

/** Windows finds pnpm (a .cmd) only through a shell, which takes one command line. */
const viaShell = (cmd) => process.platform === "win32" && !/[\\/]/.test(cmd);
const quote = (a) => (/^[\w./:=@-]+$/.test(a) ? a : `"${a.replace(/"/g, '\\"')}"`);

function run(cmd, args, env = {}) {
  const options = { cwd: root, stdio: "inherit", env: { ...process.env, ...env } };
  if (viaShell(cmd)) execSync([cmd, ...args].map(quote).join(" "), options);
  else execFileSync(cmd, args, options);
}

/** Builds everything into `dist` and answers where that is. */
function buildWeb() {
  const out = join(here, "dist");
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
  cpSync(join(here, "public"), out, { recursive: true });
  writeFileSync(join(out, "index.html"), webPage(readFileSync(join(out, "index.html"), "utf8")));
  cpSync(join(here, "worker.js"), join(out, "tutio-worker.js"));
  stampWorker(out);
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
  if (!statSync(join(out, "pkg/tutio_web_bg.wasm")).size) process.exit(1);
}
