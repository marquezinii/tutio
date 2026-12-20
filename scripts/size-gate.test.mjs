// Run: node --test scripts/size-gate.test.mjs
import { test } from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { checkSize } from "./size-gate.mjs";

test("size_gate_fails_over_the_limit", (t) => {
  const dir = mkdtempSync(join(tmpdir(), "size-gate-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const file = join(dir, "app.apk");
  writeFileSync(file, Buffer.alloc(2048));
  assert.equal(checkSize(file, 4096).ok, true);
  assert.equal(checkSize(file, 2048).ok, true, "exactly the limit passes");
  const over = checkSize(file, 1024);
  assert.equal(over.ok, false);
  assert.match(over.message, /2(\.0)? KB/);
  assert.match(over.message, /1(\.0)? KB/);
  assert.match(over.message, /app\.apk/);
});
