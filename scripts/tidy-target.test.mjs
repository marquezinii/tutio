// node --test scripts/tidy-target.test.mjs
// tidy-target.ps1 runs hidden at session start, so a failure nobody sees must not switch it off
// for good. It runs here on a copy inside a temp tree shaped like the repo, with fake `rustc` and
// `cargo` first on PATH: the real `cargo clean` never runs.
import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { chmodSync, copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { delimiter, join } from "node:path";
import { fileURLToPath } from "node:url";

const script = fileURLToPath(new URL("./tidy-target.ps1", import.meta.url));
const windows = process.platform === "win32";
const hasPwsh = spawnSync("pwsh", ["-NoProfile", "-Command", "exit 0"], { stdio: "ignore" }).status === 0;
const VERSION = "rustc 1.99.0 (fake 2026-12-19)\nhost: x86_64-fake";
/** A rustc that answers with VERSION. */
const WORKING_RUSTC = { out: VERSION.split("\n") };
const needsPwsh = { skip: !hasPwsh && "pwsh not on PATH" };

/** A command in `bin` that prints `out` (lines) and exits with `code`; `log` records each call. */
function fake(bin, name, { out = [], code = 0, log } = {}) {
  if (windows) {
    const lines = ["@echo off", ...out.map((l) => `echo ${l}`)];
    if (log) lines.push(`echo %*>> "${log}"`);
    lines.push(`exit /b ${code}`);
    writeFileSync(join(bin, `${name}.cmd`), lines.join("\r\n") + "\r\n");
  } else {
    const lines = ["#!/bin/sh", ...out.map((l) => `echo '${l}'`)];
    if (log) lines.push(`echo "$*" >> '${log}'`);
    lines.push(`exit ${code}`);
    const file = join(bin, name);
    writeFileSync(file, lines.join("\n") + "\n");
    chmodSync(file, 0o755);
  }
}

/**
 * A repo-shaped temp tree (scripts/tidy-target.ps1, empty target/), fakes on PATH, one run with
 * the script's own `args`.
 */
function runTidy({ rustc, stamp, args = [] }) {
  const root = mkdtempSync(join(tmpdir(), "tidy-target-"));
  try {
    mkdirSync(join(root, "scripts"));
    copyFileSync(script, join(root, "scripts", "tidy-target.ps1"));
    mkdirSync(join(root, "target"));
    const stampFile = join(root, "target", ".tidy-toolchain");
    if (stamp !== undefined) writeFileSync(stampFile, stamp);
    const bin = join(root, "bin");
    mkdirSync(bin);
    const cargoLog = join(root, "cargo-calls.log");
    fake(bin, "rustc", rustc);
    fake(bin, "cargo", { log: cargoLog });
    // Windows env keys are case-insensitive but a spread copy isn't: override the existing key.
    const pathKey = Object.keys(process.env).find((k) => k.toUpperCase() === "PATH") ?? "PATH";
    const env = { ...process.env, [pathKey]: bin + delimiter + (process.env[pathKey] ?? "") };
    const r = spawnSync("pwsh", ["-NoProfile", "-NonInteractive", "-File", join(root, "scripts", "tidy-target.ps1"), ...args], {
      env,
      encoding: "utf8",
    });
    return {
      status: r.status,
      output: `${r.stdout}\n${r.stderr}`,
      stamp: existsSync(stampFile) ? readFileSync(stampFile, "utf8") : null,
      cargoCalls: existsSync(cargoLog) ? readFileSync(cargoLog, "utf8") : null,
    };
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
}

test("a_failing_rustc_stops_the_run_without_writing_an_empty_stamp", needsPwsh, () => {
  const r = runTidy({ rustc: { out: [], code: 1 } });
  assert.notEqual(r.status, 0, `expected a failure, got exit 0:\n${r.output}`);
  assert.match(r.output, /rustc/);
  assert.equal(r.stamp, null, "no stamp may be written when the toolchain is unknown");
  assert.equal(r.cargoCalls, null, "cargo must not run");
});

test("a_silent_rustc_is_a_failure_too", needsPwsh, () => {
  const r = runTidy({ rustc: { out: [], code: 0 } });
  assert.notEqual(r.status, 0, `expected a failure, got exit 0:\n${r.output}`);
  assert.equal(r.stamp, null);
  assert.equal(r.cargoCalls, null);
});

test("an_empty_stamp_counts_as_missing_and_is_rewritten", needsPwsh, () => {
  const r = runTidy({ rustc: WORKING_RUSTC, stamp: "" });
  assert.equal(r.status, 0, r.output);
  assert.match(r.output, /nothing to do/);
  assert.match(r.stamp ?? "", /rustc 1\.99\.0 \(fake 2026-12-19\)/);
  // An empty stamp is no evidence the toolchain changed: nothing is cleaned.
  assert.equal(r.cargoCalls, null);
});

test("a_changed_toolchain_still_cleans", needsPwsh, () => {
  const r = runTidy({ rustc: WORKING_RUSTC, stamp: "rustc 1.98.0 (older)" });
  assert.equal(r.status, 0, r.output);
  assert.match(r.output, /toolchain changed/);
  assert.match(r.cargoCalls ?? "", /^clean\s*$/m);
  assert.match(r.stamp ?? "", /rustc 1\.99\.0/);
});

test("force_cleans_whatever_the_toolchain_and_the_size", needsPwsh, () => {
  const r = runTidy({ rustc: WORKING_RUSTC, stamp: VERSION, args: ["-Force"] });
  assert.equal(r.status, 0, r.output);
  assert.match(r.output, /tidy-target: cleaning, asked to \(0 GB\)/);
  assert.match(r.cargoCalls ?? "", /^clean\s*$/m);
  assert.equal(r.stamp, VERSION);
});

// A real 40 GB can't be made here: a cap below the empty folder's 0 GB stands in for it.
test("a_target_over_the_cap_is_cleaned_and_the_message_says_both_sizes", needsPwsh, () => {
  const r = runTidy({ rustc: WORKING_RUSTC, stamp: VERSION, args: ["-MaxGB", "-1"] });
  assert.equal(r.status, 0, r.output);
  assert.match(r.output, /tidy-target: cleaning, target\/ is 0 GB \(cap -1 GB\) \(0 GB\)/);
  assert.match(r.cargoCalls ?? "", /^clean\s*$/m);
});
