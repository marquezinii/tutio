// The boundaries docs/architecture.md describes, checked: which crate may depend on which, the
// core modules that must not reach back into sync, the shell state that must not reach into
// commands, the parts both apps' Tauri configs must share, and CI running the UI's
// command-name checks when the Rust command lists change.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync, readdirSync, statSync } from "node:fs";
import { ciFilter, globMatches } from "./ci-filters.mjs";

const read = (path) => readFileSync(new URL(`../${path}`, import.meta.url), "utf8");
/** A Rust file without its unit tests (they may use anything). */
const code = (path) => read(path).split("#[cfg(test)]\nmod tests")[0].split("#[cfg(test)]\r\nmod tests")[0];

/** Names of the `tutio-*` and `tauri*` crates a Cargo.toml depends on, in any dependency table. */
function deps(path) {
  const out = new Set();
  let inDeps = false;
  for (const line of read(path).split(/\r?\n/)) {
    const section = line.match(/^\s*\[(.+)\]\s*$/);
    if (section) {
      inDeps = /(^|\.)(dependencies|dev-dependencies|build-dependencies)$/.test(section[1]);
      continue;
    }
    const name = inDeps && line.match(/^\s*([A-Za-z0-9_-]+)\s*=/);
    if (name && /^(tutio-|tauri)/.test(name[1])) out.add(name[1]);
  }
  return [...out].sort();
}

const internal = (path) => deps(path).filter((d) => d.startsWith("tutio-"));

// What these tests read: CI's tooling job must run when any of it changes.
const CARGO = [
  "crates/tutio-core/Cargo.toml",
  "crates/tutio-stream/Cargo.toml",
  "crates/tutio-player/Cargo.toml",
  "crates/tutio-shell/Cargo.toml",
  "crates/tutio-web/Cargo.toml",
  "apps/desktop/src-tauri/Cargo.toml",
  "apps/android/src-tauri/Cargo.toml",
];
const CORE_LEAVES = ["crates/tutio-core/src/keys.rs", "crates/tutio-core/src/clock.rs"];
const RANKING = ["mod", "traits", "container", "learn", "habits"].map((m) => `crates/tutio-core/src/autopick/${m}.rs`);
const SHELL_STATE = [
  "crates/tutio-shell/src/state.rs",
  "crates/tutio-shell/src/player.rs",
];
const APP_CONFIGS = ["apps/desktop/src-tauri/tauri.conf.json", "apps/android/src-tauri/tauri.conf.json"];
/** The interface's tests that compare the Rust command lists: the apps' and the browser's. */
const UI_COMMANDS_TESTS = ["packages/ui/src/lib/commands.test.ts", "packages/ui/src/lib/web.test.ts"];
const UI_SOUND_TEST = "packages/ui/src/lib/player/soundDsp.test.ts";

const tauri = (path) => deps(path).filter((d) => d.startsWith("tauri"));

test("crates_depend_only_along_allowed_edges", () => {
  // The core, the torrent engine and the libmpv binding know nothing of Tauri or of each other.
  for (const leaf of ["crates/tutio-core", "crates/tutio-stream", "crates/tutio-player"]) {
    assert.deepEqual(internal(`${leaf}/Cargo.toml`), [], `${leaf} depends on another tutio crate`);
    assert.deepEqual(tauri(`${leaf}/Cargo.toml`), [], `${leaf} depends on Tauri`);
  }
  // The shell is shared by every app: no app's player in it.
  assert.deepEqual(internal("crates/tutio-shell/Cargo.toml"), ["tutio-core", "tutio-stream"]);
  // Each app plugs into the shell; only the desktop brings libmpv.
  assert.deepEqual(internal("apps/desktop/src-tauri/Cargo.toml"), ["tutio-player", "tutio-shell"]);
  assert.deepEqual(internal("apps/android/src-tauri/Cargo.toml"), ["tutio-shell"]);
  // The browser's equivalent of the shell: the core only, and no Tauri (it runs in a page's
  // worker, docs/superpowers/specs/2026-12-20-tutio-no-navegador-design.md).
  assert.deepEqual(internal("crates/tutio-web/Cargo.toml"), ["tutio-core"]);
  assert.deepEqual(tauri("crates/tutio-web/Cargo.toml"), [], "tutio-web depends on Tauri");
});

/** Every .rs file under `dir`, as repository paths. */
function rustFiles(dir) {
  const root = new URL(`../${dir}/`, import.meta.url);
  return readdirSync(root, { recursive: true })
    .filter((f) => f.endsWith(".rs") && statSync(new URL(f, root)).isFile())
    .map((f) => `${dir}/${f.replaceAll("\\", "/")}`);
}

test("core_modules_without_cycles", () => {
  // The store is what sync and import build on: it never reaches back into them.
  for (const file of rustFiles("crates/tutio-core/src/store")) {
    assert.doesNotMatch(code(file), /crate::(sync|import)\b/, `${file} reaches into sync or import`);
  }
  // Setting keys and the clock are leaves: everyone may use them, they use nobody.
  for (const file of CORE_LEAVES) {
    assert.doesNotMatch(code(file), /\b(crate|super)::/, `${file} depends on another module`);
  }
  // Automatic mode's ranking stays pure (no network, no database): only the protocol's types.
  for (const file of RANKING) {
    for (const m of code(file).matchAll(/crate::([a-z_]+)/g)) {
      assert.ok(["types", "autopick"].includes(m[1]), `${file} uses crate::${m[1]}`);
    }
  }
});

test("app_state_does_not_use_commands", () => {
  // Commands use the state; the state (and what it holds) never uses a command module.
  for (const file of SHELL_STATE) {
    assert.doesNotMatch(code(file), /\bcommands::/, `${file} reaches into commands`);
  }
});

test("both_apps_share_build_and_csp", () => {
  const [desktop, android] = APP_CONFIGS.map((path) => JSON.parse(read(path)));
  // The same interface, built the same way, under the same content security policy.
  assert.deepEqual(android.build, desktop.build);
  assert.deepEqual(android.app.security, desktop.app.security);
  // SvelteKit reads its own `_app/version.json` whenever the window comes back into view: without
  // 'self' (the app's own files, nothing outside) every return would log a blocked request.
  assert.match(desktop.app.security.csp["connect-src"], /^'self' /);
});

test("ui_filter_covers_command_lists", () => {
  // These tests read files outside the interface: CI's ui job must run when they change.
  const globs = ciFilter("ui");
  const read_by_test = UI_COMMANDS_TESTS.flatMap((t) => [...read(t).matchAll(/"(?:\.\.\/)+([^"?]+)\?raw"/g)].map((m) => m[1]));
  assert.ok(read_by_test.length >= 4, "commands.test.ts and web.test.ts read the Rust command lists");
  // The browser's sound modes, against the core's numbers and what they measure on Windows.
  for (const m of read(UI_SOUND_TEST).matchAll(/core\("([^"]+)"\)/g)) read_by_test.push(`crates/tutio-core/${m[1]}`);
  assert.ok(read_by_test.length >= 6, "soundDsp.test.ts reads the core's sound files");
  const missing = read_by_test.filter((p) => !globs.some((g) => globMatches(g, p)));
  assert.deepEqual(missing, [], `ui filter misses ${missing.join(", ")}`);
});

test("tooling_filter_covers_what_these_checks_read", () => {
  // These tests run in CI's tooling job: it must run when a file they guard changes, not only
  // when this script does.
  const globs = ciFilter("tooling");
  const read_here = [
    ...CARGO,
    ...CORE_LEAVES,
    ...RANKING,
    ...SHELL_STATE,
    ...APP_CONFIGS,
    ...rustFiles("crates/tutio-core/src/store"),
    ...UI_COMMANDS_TESTS,
    UI_SOUND_TEST,
    ".github/workflows/ci.yml",
  ];
  const missing = read_here.filter((p) => !globs.some((g) => globMatches(g, p)));
  assert.deepEqual(missing, [], `tooling filter misses ${missing.join(", ")}`);
});
