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

test("the interface's shipped packages are listed", () => {
  const ui = JSON.parse(read("packages/ui/package.json"));
  // devalue is not a direct dependency: SvelteKit bundles it into the page.
  for (const name of [...Object.keys(ui.dependencies), "svelte", "@sveltejs/kit", "devalue"]) {
    assert.match(notices, new RegExp(`\\| ${name.replace(/[/@.-]/g, "\\$&")} \\| [^|]+ \\| [^|]*\\w`), name);
  }
});

test("the video libraries and their FFmpeg are named", () => {
  assert.match(notices, /libmpv[^\n]*LGPL/);
  assert.match(notices, /FFmpeg/);
  assert.match(notices, /media3-exoplayer[^\n]*Apache-2\.0/);
  assert.match(notices, /media3-ffmpeg-decoder[^\n]*GPL-3\.0/);
});

test("every Android library the app declares is listed with the declared version", () => {
  const gradle = read("apps/android/src-tauri/gen/android/app/build.gradle.kts");
  const libs = [...gradle.matchAll(/implementation\("([^:"]+):([^:"]+):([^"]+)"\)/g)];
  assert.ok(libs.length > 5);
  for (const [, group, name, version] of libs) {
    const row = notices.split("\n").find((line) => line.startsWith(`| ${group}:${name} | `));
    assert.ok(row, `${group}:${name} is listed`);
    assert.equal(row.split("|")[2].trim(), version, `${group}:${name} version`);
  }
});

test("the Android table covers the resolved runtime classpath, including Maven transitives", () => {
  const snapshot = JSON.parse(read("scripts/third-party-android.json"));
  const table = notices.split("## Android libraries\n")[1].split("\n## ")[0];
  const rows = table.split("\n").filter((line) => line.startsWith("| ")).slice(2);
  assert.deepEqual(
    rows.map((line) => line.split("|").slice(1, 4).map((cell) => cell.trim())),
    snapshot.libraries.map(({ library, version, licence }) => [library, version, licence]),
  );
  assert.ok(snapshot.libraries.length > 50, `only ${snapshot.libraries.length} Android libraries in the snapshot`);
  assert.ok(snapshot.libraries.some(({ library }) => library === "androidx.media3:media3-common"));
  assert.ok(snapshot.libraries.some(({ library }) => library === "com.google.guava:guava"));
  for (const { library, licence } of snapshot.libraries) {
    assert.match(library, /^[a-z][\w.-]+:[\w.-]+$/, library);
    assert.ok(licence && !licence.includes("unknown"), `${library} has no known licence`);
  }
});

// cargo gives a licence file as a path on the machine that ran it: only its name goes in.
test("no licence names a path on the machine that wrote the file", () => {
  const local = notices.split("\n").filter((l) => /(?<![A-Za-z])[A-Za-z]:[\\/]|\/home\/|\/Users\/|\.cargo[\\/]registry/.test(l));
  assert.deepEqual(local, []);
});
