// Characterization tests for the scripts CI runs to publish a release: set-version.mjs (stamps
// the version everywhere), android-feed.mjs and desktop-feed.mjs (write the updater feeds).
// Each script runs from a copy in a temporary tree, so the repository's files are never touched.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { createHash, generateKeyPairSync, sign } from "node:crypto";
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync, existsSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, test } from "node:test";

const here = new URL(".", import.meta.url);
const VERSION = "1.1026892.2026";
let roots = [];

afterEach(() => {
  for (const r of roots) rmSync(r, { recursive: true, force: true });
  roots = [];
});

/** A copy of the scripts in a throwaway tree that has every file they read and write. */
function tree() {
  const root = mkdtempSync(join(tmpdir(), "tutio-scripts-"));
  roots.push(root);
  const put = (rel, text) => {
    mkdirSync(join(root, rel, ".."), { recursive: true });
    writeFileSync(join(root, rel), text);
  };
  mkdirSync(join(root, "scripts"));
  for (const s of ["set-version.mjs", "android-feed.mjs", "desktop-feed.mjs", "verify-minisign.mjs"]) {
    copyFileSync(new URL(s, here), join(root, "scripts", s));
  }
  put(
    "Cargo.toml",
    `[workspace]\nmembers = []\n\n[workspace.package]\nversion = "${VERSION}"\nedition = "2024"\n\n[profile.release]\nlto = "fat"\n`,
  );
  for (const rel of ["package.json", "packages/ui/package.json", "apps/desktop/package.json", "apps/android/package.json"]) {
    put(rel, JSON.stringify({ name: rel, version: VERSION, private: true }, null, 2) + "\n");
  }
  put(
    "apps/android/src-tauri/tauri.conf.json",
    JSON.stringify({ version: "../package.json", bundle: { android: { versionCode: 1026892 } } }, null, 2) + "\n",
  );
  return { root, put, read: (rel) => readFileSync(join(root, rel), "utf8") };
}

function run(root, script, args, env = {}) {
  return spawnSync(process.execPath, [join(root, "scripts", script), ...args], {
    cwd: root,
    encoding: "utf8",
    env: { ...process.env, ...env },
  });
}

// ---- set-version.mjs ---------------------------------------------------------------------------

test("set_version_stamps_every_file_that_carries_the_version", () => {
  const t = tree();
  const r = run(t.root, "set-version.mjs", ["1.1100000.2027"]);
  assert.equal(r.status, 0, r.stderr);
  assert.equal(r.stdout.trim(), "1.1100000.2027");
  assert.match(t.read("Cargo.toml"), /\[workspace\.package\]\nversion = "1\.1100000\.2027"\n/);
  assert.match(t.read("Cargo.toml"), /lto = "fat"/, "the rest of Cargo.toml is kept");
  for (const rel of ["package.json", "packages/ui/package.json", "apps/desktop/package.json", "apps/android/package.json"]) {
    const pkg = JSON.parse(t.read(rel));
    assert.equal(pkg.version, "1.1100000.2027", rel);
    assert.equal(pkg.name, rel, `${rel} keeps its other fields`);
  }
  // Android's versionCode is the build number.
  assert.equal(JSON.parse(t.read("apps/android/src-tauri/tauri.conf.json")).bundle.android.versionCode, 1100000);
});

test("set_version_without_a_version_stamps_minutes_since_2025", () => {
  const t = tree();
  const before = Math.floor((Date.now() - Date.UTC(2025, 0, 1)) / 60_000);
  const r = run(t.root, "set-version.mjs", []);
  const after = Math.floor((Date.now() - Date.UTC(2025, 0, 1)) / 60_000);
  assert.equal(r.status, 0, r.stderr);
  const [major, build, year] = r.stdout.trim().split(".").map(Number);
  assert.equal(major, 1);
  assert.ok(build >= before && build <= after, `${build} in [${before}, ${after}]`);
  assert.equal(year, new Date().getUTCFullYear());
  assert.equal(JSON.parse(t.read("package.json")).version, r.stdout.trim());
});

test("set_version_refuses_anything_but_1_build_year_and_writes_nothing", () => {
  for (const bad of ["2.1100000.2027", "1.1234.2026", "1.1100000.1999", "1.1100000.2027-beta", "v1.1100000.2027", "1.12345678901.2026"]) {
    const t = tree();
    const r = run(t.root, "set-version.mjs", [bad]);
    assert.equal(r.status, 1, bad);
    assert.match(r.stderr, /not a Tutio version/, bad);
    assert.equal(JSON.parse(t.read("package.json")).version, VERSION, bad);
    assert.match(t.read("Cargo.toml"), new RegExp(`version = "${VERSION.replaceAll(".", "\\.")}"`), bad);
  }
});

test("set_version_stops_when_cargo_toml_has_no_workspace_version", () => {
  const t = tree();
  t.put("Cargo.toml", '[package]\nname = "x"\nversion = "0.1.0"\n');
  const r = run(t.root, "set-version.mjs", ["1.1100000.2027"]);
  assert.equal(r.status, 1);
  assert.match(r.stderr, /could not find \[workspace\.package\] version/);
  assert.equal(JSON.parse(t.read("package.json")).version, VERSION, "nothing else is stamped");
});

// ---- android-feed.mjs --------------------------------------------------------------------------

test("android_feed_announces_the_version_build_and_hash", () => {
  const t = tree();
  t.put("out/app.apk", "apk bytes");
  const r = run(t.root, "android-feed.mjs", ["out/app.apk", "out/feed.json", "https://dl/x.apk", "Fixes"]);
  assert.equal(r.status, 0, r.stderr);
  const raw = t.read("out/feed.json");
  assert.ok(raw.endsWith("}\n"));
  assert.deepEqual(JSON.parse(raw), {
    version: VERSION,
    versionCode: 1026892,
    url: "https://dl/x.apk",
    sha256: createHash("sha256").update("apk bytes").digest("hex"),
    notes: "Fixes",
  });
  // Notes are optional.
  run(t.root, "android-feed.mjs", ["out/app.apk", "out/bare.json", "https://dl/x.apk"]);
  assert.equal(JSON.parse(t.read("out/bare.json")).notes, "");
});

test("android_feed_refuses_what_no_phone_would_install", () => {
  const t = tree();
  t.put("out/app.apk", "apk bytes");
  assert.notEqual(run(t.root, "android-feed.mjs", ["out/app.apk", "out/feed.json", "http://dl/x.apk"]).status, 0);
  t.put("package.json", JSON.stringify({ version: "1..2026" }));
  assert.notEqual(run(t.root, "android-feed.mjs", ["out/app.apk", "out/feed.json", "https://dl/x.apk"]).status, 0);
  assert.ok(!existsSync(join(t.root, "out/feed.json")));
});

test("android_feed_needs_its_arguments_and_a_readable_build_number", () => {
  const t = tree();
  const r = run(t.root, "android-feed.mjs", ["only.apk"]);
  assert.equal(r.status, 1);
  assert.match(r.stderr, /usage: node scripts\/android-feed\.mjs/);
  t.put("package.json", JSON.stringify({ version: "1.x.2026" }));
  t.put("out/app.apk", "apk");
  const bad = run(t.root, "android-feed.mjs", ["out/app.apk", "out/feed.json", "https://dl/x.apk"]);
  assert.notEqual(bad.status, 0);
  assert.match(bad.stderr, /can't read the build from 1\.x\.2026/);
  assert.ok(!existsSync(join(t.root, "out/feed.json")), "no feed is written");
});

// ---- desktop-feed.mjs --------------------------------------------------------------------------

// A minisign key and signature in the layout Tauri writes (as in verify-minisign.test.mjs).
function minisignKey() {
  const { publicKey, privateKey } = generateKeyPairSync("ed25519");
  const pk = Buffer.from(publicKey.export({ format: "jwk" }).x, "base64url");
  const keyId = Buffer.alloc(8, 7);
  const pub = `untrusted comment: minisign public key\n${Buffer.concat([Buffer.from("Ed"), keyId, pk]).toString("base64")}\n`;
  return { privateKey, keyId, pub: Buffer.from(pub).toString("base64") };
}
function minisign(data, { privateKey, keyId }, comment = `timestamp:1797700000\tfile:Tutio_setup.exe\tversion:${VERSION}`) {
  const sig = sign(null, createHash("blake2b512").update(data).digest(), privateKey);
  const global = sign(null, Buffer.concat([sig, Buffer.from(comment)]), privateKey);
  const text = `untrusted comment: signature\n${Buffer.concat([Buffer.from("ED"), keyId, sig]).toString("base64")}\ntrusted comment: ${comment}\n${global.toString("base64")}\n`;
  return Buffer.from(text).toString("base64");
}

test("desktop_feed_lists_the_signed_installer_for_both_updater_keys", () => {
  const t = tree();
  const key = minisignKey();
  t.put("apps/desktop/src-tauri/tauri.conf.json", JSON.stringify({ plugins: { updater: { pubkey: key.pub } } }));
  t.put("out/setup.exe", "installer");
  const signature = minisign(Buffer.from("installer"), key);
  t.put("out/setup.exe.sig", `${signature}\n`);
  const r = run(t.root, "desktop-feed.mjs", ["out/setup.exe", "out/latest.json", "https://dl/setup.exe", "Notes"], {
    TUTIO_MINISIGN_PUBKEY: key.pub,
  });
  assert.equal(r.status, 0, r.stderr);
  const feed = JSON.parse(t.read("out/latest.json"));
  assert.equal(feed.version, VERSION);
  assert.equal(feed.notes, "Notes");
  assert.ok(!Number.isNaN(Date.parse(feed.pub_date)));
  const entry = { signature, url: "https://dl/setup.exe" };
  assert.deepEqual(feed.platforms, { "windows-x86_64": entry, "windows-x86_64-nsis": entry });
});

test("desktop_feed_refuses_an_unsigned_or_wrongly_signed_installer", () => {
  const t = tree();
  const key = minisignKey();
  t.put("apps/desktop/src-tauri/tauri.conf.json", JSON.stringify({ plugins: { updater: { pubkey: key.pub } } }));
  t.put("out/setup.exe", "installer");
  const env = { TUTIO_MINISIGN_PUBKEY: key.pub };
  const unsigned = run(t.root, "desktop-feed.mjs", ["out/setup.exe", "out/latest.json", "https://dl/x"], env);
  assert.notEqual(unsigned.status, 0);
  assert.match(unsigned.stderr, /setup\.exe\.sig missing: was the build signed\?/);
  // Signed, but the file changed afterwards.
  t.put("out/setup.exe.sig", minisign(Buffer.from("other bytes"), key));
  const tampered = run(t.root, "desktop-feed.mjs", ["out/setup.exe", "out/latest.json", "https://dl/x"], env);
  assert.notEqual(tampered.status, 0);
  assert.match(tampered.stderr, /signature does not match the file/);
  // Signed with a key installed copies don't trust.
  const stranger = minisignKey();
  t.put("out/setup.exe.sig", minisign(Buffer.from("installer"), stranger));
  const foreign = run(t.root, "desktop-feed.mjs", ["out/setup.exe", "out/latest.json", "https://dl/x"], env);
  assert.notEqual(foreign.status, 0);
  assert.ok(!existsSync(join(t.root, "out/latest.json")), "no feed is written");
  // Properly signed, but linked in the clear: installed copies would refuse it.
  t.put("out/setup.exe.sig", minisign(Buffer.from("installer"), key));
  const plain = run(t.root, "desktop-feed.mjs", ["out/setup.exe", "out/latest.json", "http://dl/x"], env);
  assert.notEqual(plain.status, 0);
  assert.match(plain.stderr, /must use https/);
  assert.ok(!existsSync(join(t.root, "out/latest.json")), "no feed is written");
  const usage = run(t.root, "desktop-feed.mjs", ["out/setup.exe"]);
  assert.equal(usage.status, 1);
  assert.match(usage.stderr, /usage: node scripts\/desktop-feed\.mjs/);
});

// The updater has requireSignedVersion on: it refuses an update whose signature names no version
// or another one than the feed announces, so such a feed must never be written.
test("desktop_feed_refuses_a_signature_for_another_version_or_none", () => {
  const t = tree();
  const key = minisignKey();
  t.put("apps/desktop/src-tauri/tauri.conf.json", JSON.stringify({ plugins: { updater: { pubkey: key.pub } } }));
  t.put("out/setup.exe", "installer");
  const env = { TUTIO_MINISIGN_PUBKEY: key.pub };
  const args = ["out/setup.exe", "out/latest.json", "https://dl/x"];
  t.put("out/setup.exe.sig", minisign(Buffer.from("installer"), key, "timestamp:1797700000\tfile:Tutio_setup.exe"));
  const unversioned = run(t.root, "desktop-feed.mjs", args, env);
  assert.notEqual(unversioned.status, 0);
  assert.match(unversioned.stderr, /signed for version \(none\), not 1\.1026892\.2026/);
  t.put("out/setup.exe.sig", minisign(Buffer.from("installer"), key, "timestamp:1797700000\tfile:Tutio_setup.exe\tversion:1.1000000.2026"));
  const older = run(t.root, "desktop-feed.mjs", args, env);
  assert.notEqual(older.status, 0);
  assert.match(older.stderr, /signed for version 1\.1000000\.2026, not 1\.1026892\.2026/);
  assert.ok(!existsSync(join(t.root, "out/latest.json")), "no feed is written");
});
