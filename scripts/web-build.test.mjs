// apps/web/build.mjs: the wasm-bindgen CLI it insists on, and N-11's limit on what a browser
// downloads to start Tutio.
import assert from "node:assert/strict";
import { mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { ciFilter, globMatches } from "./ci-filters.mjs";
import { MAX_DOWNLOAD, downloadSize, lockedBindgen } from "../apps/web/build.mjs";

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

test("ci runs this when the build script changes", () => {
  const globs = ciFilter("tooling");
  assert.ok(globs.some((g) => globMatches(g, "apps/web/build.mjs")));
});
