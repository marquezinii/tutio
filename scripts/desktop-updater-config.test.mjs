// The Windows updater installs without a word to the person (apps/desktop/src-tauri/src/
// updater.rs): tauri-plugin-updater starts the NSIS installer with `/S /UPDATE` as Tutio
// closes. What keeps that silent lives in tauri.conf.json, and one changed line would bring a
// window, a UAC prompt or a dialog to every installed copy. Checked against Tauri's NSIS
// template (tauri-cli 2.13): with `/S /UPDATE` it skips the pages, the WebView2 install and the
// desktop shortcut, closes a running Tutio without asking, and installs where Tutio already is.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

const conf = JSON.parse(readFileSync(new URL("../apps/desktop/src-tauri/tauri.conf.json", import.meta.url), "utf8"));
const updater = conf.plugins?.updater ?? {};
const windows = conf.bundle?.windows ?? {};
const nsis = windows.nsis ?? {};

test("updates_install_with_the_quiet_nsis_switch", () => {
  // quiet = `/S`; passive shows a progress window, basicUi the whole installer.
  assert.equal(updater.windows?.installMode, "quiet");
  // The plugin adds its own `/UPDATE` (no shortcuts, no WebView2 step); extra switches could
  // undo that.
  assert.equal(updater.windows?.installerArgs, undefined);
});

test("the_installer_is_per_user_so_no_uac_prompt", () => {
  // perMachine (or both) asks for administrator rights: a UAC prompt at every update.
  assert.equal(nsis.installMode, "currentUser");
  assert.ok(conf.bundle.targets.includes("nsis"));
  assert.ok(!conf.bundle.targets.includes("msi"), "an MSI would update through msiexec, with its own UI");
});

test("nothing_in_the_installer_can_ask_during_a_silent_update", () => {
  // Raising the WebView2 runtime runs Edge's updater with needsadmin=true and, when it fails,
  // a MessageBox that `/S` doesn't suppress.
  assert.equal(windows.minimumWebview2Version, undefined);
  assert.equal(nsis.minimumWebview2Version, undefined);
  // A language picker would show before anything else, even with `/S`.
  assert.equal(nsis.displayLanguageSelector, false);
  // Custom NSIS hooks or a custom template run in silent installs too: review them first.
  assert.equal(nsis.installerHooks, undefined);
  assert.equal(nsis.template, undefined);
  // A fresh install that needs WebView2 fetches it quietly (updates skip it).
  assert.equal(windows.webviewInstallMode?.silent, true);
});

test("only_signed_updates_for_their_own_version_over_https", () => {
  assert.equal(updater.requireSignedVersion, true);
  assert.equal(conf.bundle.createUpdaterArtifacts, true);
  assert.ok(typeof updater.pubkey === "string" && updater.pubkey.length > 0);
  assert.ok(updater.endpoints.length > 0);
  for (const endpoint of updater.endpoints) assert.match(endpoint, /^https:\/\//);
  assert.equal(updater.dangerousInsecureTransportProtocol, undefined);
  assert.equal(updater.dangerousAcceptInvalidCerts, undefined);
  assert.equal(updater.dangerousAcceptInvalidHostnames, undefined);
});
