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
  // A custom template runs in silent installs too: review it first.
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

// installer/hooks.nsh runs inside every silent update: it may wait or stop the update, never
// show anything or start a program. A changed hook needs the same review (and this list).
test("the_installer_hooks_stay_silent", () => {
  assert.equal(nsis.installerHooks, "installer/hooks.nsh");
  const hooks = readFileSync(new URL("../apps/desktop/src-tauri/installer/hooks.nsh", import.meta.url), "utf8");
  const code = hooks
    .split("\n")
    .map((line) => line.replace(/;.*$/, "").trim())
    .filter(Boolean)
    .join("\n");
  // Instructions, at the start of a line (NSIS is one per line); strings may say anything.
  // The registry changes, and folders go, in one place: the uninstall (the next test).
  const [, uninstall] = code.split("!macro NSIS_HOOK_POSTUNINSTALL");
  const quiet = code.replace(uninstall, uninstall.replace(/^(WriteRegExpandStr|DeleteRegValue|DeleteRegKey|RMDir) .*$/gm, ""));
  for (const loud of [/MessageBox/i, /^\s*(nsExec::|Exec)/im, /ShellExecute/i, /^\s*(Delete\w*|RMDir|File|Rename|CopyFiles|Write\w+)\s/im]) {
    assert.doesNotMatch(quiet, loud, `hooks.nsh uses ${loud}`);
  }
  // The one program it may start is Tutio, and only for somebody who wants it open: when the
  // person asked to restart (`/R`) and the update stopped, or opened Tutio while it was
  // installing (the note that copy leaves, below).
  const open = 'RunAsUser "$INSTDIR\\${MAINBINARYNAME}.exe" "--after-update"';
  assert.deepEqual(code.match(/RunAsUser.*/g) ?? [], [open, open]);
  assert.match(
    code,
    /\$\{GetOptions\} \$CMDLINE "\/R" \$R1\n\$\{IfNot\} \$\{Errors\}\n\$\{OrIf\} \$\{FileExists\} "\$LOCALAPPDATA\\\$\{BUNDLEID\}\\updates\\reopen"\nnsis_tauri_utils::RunAsUser/,
  );
  assert.match(
    code,
    /\$\{If\} \$UpdateMode = 1\n\$\{AndIf\} \$\{FileExists\} "\$LOCALAPPDATA\\\$\{BUNDLEID\}\\updates\\reopen"\nPush \$R1\nnsis_tauri_utils::RunAsUser/,
  );
  // A running Tutio is closed (silently, as the installer's own check does) before waiting on
  // files, or its own libmpv would make the update stop.
  const closes = code.indexOf("!insertmacro CheckIfAppIsRunning");
  assert.ok(closes >= 0 && closes < code.indexOf("FindFirst"));
  // Only the hooks reviewed so far: the wait for locked files before an update copies anything,
  // opening Tutio at the end for somebody who tried to meanwhile, and what Tutio leaves behind
  // as it is uninstalled.
  const macros = [...code.matchAll(/^!macro\s+(\w+)/gm)].map((m) => m[1]);
  assert.deepEqual(macros, [
    "TUTIO_COUNT_LOCKED",
    "NSIS_HOOK_PREINSTALL",
    "NSIS_HOOK_POSTINSTALL",
    "NSIS_HOOK_POSTUNINSTALL",
  ]);
  // Everything the installer replaces is waited for: a file it can't write is skipped in silence,
  // and an old uninstaller reads as half an update (installs.rs).
  assert.deepEqual(
    [...code.matchAll(/!insertmacro TUTIO_COUNT_LOCKED "(.+)"/g)].map((m) => m[1]),
    ["$INSTDIR\\${MAINBINARYNAME}.exe", "$INSTDIR\\uninstall.exe", "$INSTDIR\\lib\\$R1"],
  );
  assert.match(code, /\$\{If\} \$UpdateMode = 1/);
});

// Uninstalled, Tutio stops opening stremio:// links, as its switch in Settings does (links.rs):
// only when they are its own, never in an update, and the program that had them gets them back.
// The films, subtitles and updates it kept for itself go too, each by its name: the folder around
// them has more in it.
test("the_uninstaller_gives_the_install_links_back_and_empties_the_caches", () => {
  const hooks = readFileSync(new URL("../apps/desktop/src-tauri/installer/hooks.nsh", import.meta.url), "utf8");
  const app = readFileSync(new URL("../apps/desktop/src-tauri/src/links.rs", import.meta.url), "utf8");
  const constant = (name) => app.match(new RegExp(`const ${name}: &str = r?"([^"]+)";`))?.[1];
  const key = constant("KEY");
  const command = `"${key}\\${constant("COMMAND")}"`;
  assert.equal(key, "Software\\Classes\\stremio");
  const [others, uninstall] = hooks.replace(/\r/g, "").split("!macro NSIS_HOOK_POSTUNINSTALL\n");
  const lines = uninstall
    .split("\n")
    .map((line) => line.replace(/;.*$/, "").trim())
    .filter(Boolean);
  assert.deepEqual(lines, [
    "${If} $UpdateMode <> 1",
    "Push $R0",
    `ReadRegStr $R0 HKCU ${command} ""`,
    // `open_command` in links.rs.
    '${If} $R0 == "$\\"$INSTDIR\\${MAINBINARYNAME}.exe$\\" $\\"%1$\\""',
    `ReadRegStr $R0 HKCU ${command} "${constant("BEFORE")}"`,
    '${If} $R0 == ""',
    `DeleteRegKey HKCU "${key}"`,
    "${Else}",
    `WriteRegExpandStr HKCU ${command} "" $R0`,
    `DeleteRegValue HKCU ${command} "${constant("BEFORE")}"`,
    "${EndIf}",
    "${EndIf}",
    "Pop $R0",
    "SetShellVarContext current",
    ...["torrents", "subtitles", "updates"].map((kept) => `RMDir /r "$LOCALAPPDATA\\\${BUNDLEID}\\${kept}"`),
    "${EndIf}",
    "!macroend",
  ]);
  // Those are the folders the app makes in `app_cache_dir`.
  for (const [file, folder] of [
    ["../crates/tutio-shell/src/state.rs", "torrents"],
    ["../crates/tutio-shell/src/commands/playback/subfiles.rs", "subtitles"],
    ["../apps/desktop/src-tauri/src/updater.rs", "updates"],
  ]) {
    const source = readFileSync(new URL(file, import.meta.url), "utf8");
    assert.match(source, new RegExp(`app_cache_dir\\(\\)(\\.ok\\(\\))?\\?\\.join\\("${folder}"\\)`), file);
  }
  assert.match(app, /format!\("\\"\{\}\\" \\"%1\\"", exe\.display\(\)\)/);
  assert.doesNotMatch(others, /^\s*\w*Reg(Key|Value|\w*Str)\b/m);
});

// The installer and the app speak through a file and a switch, named on both sides.
test("the_hooks_and_the_app_agree_on_the_note_and_the_switch", () => {
  const hooks = readFileSync(new URL("../apps/desktop/src-tauri/installer/hooks.nsh", import.meta.url), "utf8");
  const app = readFileSync(new URL("../apps/desktop/src-tauri/src/installs.rs", import.meta.url), "utf8");
  const constant = (name) => app.match(new RegExp(`pub const ${name}: &str = "([^"]+)";`))?.[1];
  // `app_cache_dir` on Windows is %LOCALAPPDATA%\<identifier>; `updates` is updater.rs's folder.
  const note = `\${FileExists} "$LOCALAPPDATA\\\${BUNDLEID}\\updates\\${constant("REOPEN_FILE")}"`;
  assert.equal(hooks.split(note).length - 1, 2);
  assert.equal(constant("AFTER_UPDATE"), "--after-update");
  // The Tutio the installer opens by itself ("Restart and update", an install as Tutio opens)
  // hears it too: the updater's last arguments go on to the app.
  const updater = readFileSync(new URL("../apps/desktop/src-tauri/src/updater.rs", import.meta.url), "utf8");
  assert.match(updater, /\.installer_arg\(installs::AFTER_UPDATE\)/);
});
