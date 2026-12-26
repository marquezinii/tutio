// apps/web/build.mjs: the wasm-bindgen CLI it insists on, N-11's limit on what a browser
// downloads to start Tutio, the page it opens with and what its service worker keeps (how it
// keeps it: packages/ui/e2e/pwa.spec.ts, in a browser).
import assert from "node:assert/strict";
import { mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { ciFilter, globMatches } from "./ci-filters.mjs";
import { MAX_DOWNLOAD, downloadSize, lockedBindgen, stampWorker, webPage } from "../apps/web/build.mjs";

test("the bindgen cli must match the crate cargo.lock pins", () => {
  const lock = readFileSync(new URL("../Cargo.lock", import.meta.url), "utf8");
  assert.match(lockedBindgen(lock), /^\d+\.\d+\.\d+$/);
  assert.equal(lockedBindgen('[[package]]\nname = "wasm-bindgen"\nversion = "0.2.1"\n'), "0.2.1");
  assert.throws(() => lockedBindgen('name = "wasm-bindgen-futures"\nversion = "0.4.1"\n'));
});

test("the download counts scripts, styles and wasm, compressed", () => {
  assert.equal(MAX_DOWNLOAD, 2 * 1024 * 1024, "N-11: 2 MB");
  const dir = mkdtempSync(join(tmpdir(), "tutio-web-size-"));
  try {
    mkdirSync(join(dir, "pkg"));
    writeFileSync(join(dir, "pkg", "core.wasm"), Buffer.alloc(100_000));
    writeFileSync(join(dir, "app.js"), "x".repeat(50_000));
    writeFileSync(join(dir, "poster.png"), Buffer.alloc(5_000_000, 7));
    const size = downloadSize(dir);
    assert.ok(size > 0 && size < 2_000, `compressed: ${size}`);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("the browser's page can be zoomed, opens with the mark and keeps SvelteKit's part", () => {
  const app = readFileSync(new URL("../packages/ui/src/app.html", import.meta.url), "utf8");
  const page = webPage(app);
  const viewport = page.match(/<meta name="viewport" content="([^"]+)"/)[1];
  assert.doesNotMatch(viewport, /maximum-scale|user-scalable/);
  assert.match(viewport, /viewport-fit=cover/);
  assert.match(page, /<body>\s*<div id="boot"/);
  assert.ok(page.includes("%sveltekit.head%") && page.includes("%sveltekit.body%"));
  assert.doesNotMatch(page, /<script/, "an inline script here would have to join the CSP");
  // Its scripts may never come, and then nothing else says so: a reload of the same address, out of
  // sight (and of the tab order) until long after the interface would have taken the mark away.
  assert.match(page, /<a href="">Taking too long\? Reload the page\.<\/a>/);
  assert.match(page, /#boot a \{[^}]*visibility: hidden; animation: boot-late 0s 30s forwards;/);
  assert.match(page, /@keyframes boot-late \{ to \{ visibility: visible; \} \}/);
  // The apps keep theirs: nothing of this reaches app.html.
  assert.match(app, /user-scalable=no/);
  assert.throws(() => webPage("<html></html>"), /app\.html changed/);
});

test("the service worker keeps the program whole, and a changed file makes another version", () => {
  const dir = mkdtempSync(join(tmpdir(), "tutio-web-sw-"));
  const write = (path, data) => {
    mkdirSync(join(dir, path, ".."), { recursive: true });
    writeFileSync(join(dir, path), data);
  };
  try {
    write("index.html", '<script>import("/_app/immutable/entry/start.Ab1_-.js")</script>');
    write("_app/version.json", "{}");
    write("_app/immutable/entry/start.Ab1_-.js", "start");
    write("_app/immutable/chunks/hls.js", "x".repeat(300 * 1024));
    write("avatars/a01.webp", "portrait");
    write("icons/icon-512.png", "icon");
    write("manifest.webmanifest", "{}");
    write("pkg/tutio_web_bg.wasm", Buffer.alloc(300 * 1024));
    const first = stampWorker(dir);
    assert.equal(first.start, "/_app/immutable/entry/start.Ab1_-.js");
    assert.deepEqual(Object.keys(first.files), ["/_app/immutable/entry/start.Ab1_-.js", "/pkg/tutio_web_bg.wasm"]);
    assert.deepEqual(Object.keys(first.later), ["/_app/immutable/chunks/hls.js", "/avatars/a01.webp"]);
    assert.ok(readFileSync(join(dir, "sw.js"), "utf8").includes(`"version":"${first.version}"`));

    // The same files are the same version: a deploy that changes nothing asks nobody to update.
    assert.equal(stampWorker(dir).version, first.version);
    assert.notEqual(stampWorker(dir, undefined, "other headers").version, first.version);
    write("pkg/tutio_web_bg.wasm", Buffer.alloc(300 * 1024, 1));
    const second = stampWorker(dir);
    assert.notEqual(second.version, first.version);
    assert.notEqual(second.files["/pkg/tutio_web_bg.wasm"], first.files["/pkg/tutio_web_bg.wasm"]);
    write("index.html", "<html></html>");
    assert.throws(() => stampWorker(dir), /can't tell its version/);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("the installed app's manifest names pictures that exist, and opens in the window there is", () => {
  const at = (p) => new URL(`../apps/web/public/${p}`, import.meta.url);
  const manifest = JSON.parse(readFileSync(at("manifest.webmanifest"), "utf8"));
  assert.equal(manifest.start_url, "/");
  assert.equal(manifest.id, "/", "another id would be another app to whoever has it installed");
  // One tab at a time has the database (apps/web/worker.js): a second window would only say so.
  assert.match(manifest.launch_handler.client_mode[0], /existing/);
  assert.ok(manifest.icons.some((i) => i.purpose === "maskable"));
  for (const picture of [...manifest.icons, ...manifest.screenshots]) {
    const png = readFileSync(at(picture.src.slice(1)));
    assert.equal(`${png.readUInt32BE(16)}x${png.readUInt32BE(20)}`, picture.sizes, picture.src);
  }
  // Chrome shows them in its install dialog: one set for computers, one for phones.
  assert.deepEqual(new Set(manifest.screenshots.map((s) => s.form_factor)), new Set(["wide", "narrow"]));
});

test("ci runs this when the build script or its page changes", () => {
  const globs = ciFilter("tooling");
  for (const f of ["apps/web/build.mjs", "apps/web/sw.js", "apps/web/public/manifest.webmanifest", "packages/ui/src/app.html"])
    assert.ok(globs.some((g) => globMatches(g, f)), f);
  // The browser flows run the real service worker, from the build's own function and server.
  const ui = ciFilter("ui");
  for (const f of ["apps/web/build.mjs", "apps/web/sw.js", "apps/web/serve.mjs"]) assert.ok(ui.some((g) => globMatches(g, f)), f);
});
