// THIRD_PARTY_NOTICES.md names everything the apps ship that Tutio didn't write, each with
// its licence. Regenerate with `node scripts/third-party-notices.mjs`.
// Run: node --test scripts/third-party-notices.test.mjs
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const root = new URL("../", import.meta.url);
const read = (p) => readFileSync(new URL(p, root), "utf8").replace(/\r\n/g, "\n");
const notices = read("THIRD_PARTY_NOTICES.md");

test("every crate in Cargo.lock is listed with a licence", () => {
  const lock = read("Cargo.lock");
  const crates = [...lock.matchAll(/\[\[package\]\]\nname = "([^"]+)"\nversion = "([^"]+)"\nsource = /g)];
  assert.ok(crates.length > 100, `only ${crates.length} crates read`);
  const missing = crates
    .map(([, name, version]) => `| ${name} | ${version} |`)
    .filter((row) => !notices.split("\n").some((l) => l.startsWith(row) && l.split("|")[3].trim()));
  assert.deepEqual(missing, []);
});

test("the interface's packages are listed", () => {
  const ui = JSON.parse(read("packages/ui/package.json"));
  for (const name of [...Object.keys(ui.dependencies), "svelte", "@sveltejs/kit"]) {
    assert.match(notices, new RegExp(`\\| ${name.replace(/[/@.-]/g, "\\$&")} \\| [^|]+ \\| [^|]*\\w`), name);
  }
});

test("the video libraries and their FFmpeg are named", () => {
  assert.match(notices, /libmpv[^\n]*LGPL/);
  assert.match(notices, /FFmpeg/);
  assert.match(notices, /media3-exoplayer[^\n]*Apache-2\.0/);
  assert.match(notices, /media3-ffmpeg-decoder[^\n]*GPL-3\.0/);
});

test("every Android library the app declares is listed", () => {
  const gradle = read("apps/android/src-tauri/gen/android/app/build.gradle.kts");
  const libs = [...gradle.matchAll(/implementation\("([^:"]+):([^:"]+):([^"]+)"\)/g)];
  assert.ok(libs.length > 5);
  for (const [, group, name] of libs) assert.match(notices, new RegExp(`${group}:${name}`), `${group}:${name}`);
});

// cargo gives a licence file as a path on the machine that ran it: only its name goes in.
test("no licence names a path on the machine that wrote the file", () => {
  const local = notices.split("\n").filter((l) => /(?<![A-Za-z])[A-Za-z]:[\\/]|\/home\/|\/Users\/|\.cargo[\\/]registry/.test(l));
  assert.deepEqual(local, []);
});
