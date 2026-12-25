// The Windows app's window, as apps/desktop/src-tauri/tauri.conf.json asks for it: what a WebView
// brings by default that an app must not have, or that would leave it without its own frame.
// Run: node --test scripts/desktop-window.test.mjs
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

const conf = JSON.parse(readFileSync(new URL("../apps/desktop/src-tauri/tauri.conf.json", import.meta.url), "utf8"));
const [main, ...others] = conf.app.windows;

test("the_browsers_own_keys_are_off", () => {
  // F5 or Ctrl+R in the middle of a film reloads the page: the film goes on out of sight.
  assert.equal(others.length, 0);
  assert.equal(main.browserAcceleratorKeys, false);
});
