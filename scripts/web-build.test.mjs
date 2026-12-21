// apps/web/build.mjs: the wasm-bindgen CLI it insists on, and N-11's limit on what a browser
// downloads to start Tutio, and the page it opens with.
import assert from "node:assert/strict";
import { mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { ciFilter, globMatches } from "./ci-filters.mjs";
import { MAX_DOWNLOAD, downloadSize, lockedBindgen, webPage } from "../apps/web/build.mjs";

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
  // The apps keep theirs: nothing of this reaches app.html.
  assert.match(app, /user-scalable=no/);
  assert.throws(() => webPage("<html></html>"), /app\.html changed/);
});

test("the home screen's manifest names icons that exist", () => {
  const at = (p) => new URL(`../apps/web/public/${p}`, import.meta.url);
  const manifest = JSON.parse(readFileSync(at("manifest.webmanifest"), "utf8"));
  assert.equal(manifest.start_url, "/");
  assert.ok(manifest.icons.some((i) => i.purpose === "maskable"));
  for (const icon of manifest.icons) {
    const png = readFileSync(at(icon.src.slice(1)));
    assert.equal(`${png.readUInt32BE(16)}x${png.readUInt32BE(20)}`, icon.sizes, icon.src);
  }
});

test("ci runs this when the build script or its page changes", () => {
  const globs = ciFilter("tooling");
  for (const f of ["apps/web/build.mjs", "apps/web/public/manifest.webmanifest", "packages/ui/src/app.html"])
    assert.ok(globs.some((g) => globMatches(g, f)), f);
});
