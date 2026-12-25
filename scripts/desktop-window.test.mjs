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

test("the_first_window_fits_the_screen_with_its_buttons", () => {
  // The page's own bar is the only frame: past the screen's edge there is no way to close Tutio.
  assert.equal(main.decorations, false);
  assert.equal(main.center, true);
  // 1920x1080 at 150% leaves 1280x672 for a 1360x820 window. The runtime makes it fit, less this
  // margin (physical pixels): Windows adds an invisible frame of some 12 px on each side of a
  // window placed without it, so a margin of 0 would push the close button off by one.
  assert.ok(main.preventOverflow?.width >= 32 && main.preventOverflow?.height >= 32);
  // Below the smallest it takes, nothing can make it fit: no larger than a 1366x768 screen has.
  assert.ok(main.minWidth <= 1366 - main.preventOverflow.width);
  assert.ok(main.minHeight <= 768 - 48 - main.preventOverflow.height);
});
