#!/usr/bin/env node
// Stamps a release version in the Tutio format `1.<build>.<year>` (e.g. 1.1013760.2026)
// into every place that carries it (Cargo workspace, app package.json and the Android
// versionCode, which is the <build> number: Tauri's own major*1e6+minor*1e3+patch formula
// would pass Android's 2,100,000,000 ceiling around 2028).
//
// <build> looks random but is the number of minutes since 2025-01-01 UTC, so it always
// grows: the in-app updater only installs a version that compares as newer, which a truly
// random number would break about half the time.
//
//   node scripts/set-version.mjs            # stamp a fresh version, print it
//   node scripts/set-version.mjs 1.1013760.2026   # stamp an exact version
import { readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const EPOCH = Date.UTC(2025, 0, 1);

function fresh(now = new Date()) {
  const build = Math.floor((now.getTime() - EPOCH) / 60_000);
  return `1.${build}.${now.getUTCFullYear()}`;
}

const version = process.argv[2] ?? fresh();
if (!/^1\.\d{5,9}\.20\d\d$/.test(version)) {
  console.error(`not a Tutio version (1.<build>.<year>): ${version}`);
  process.exit(1);
}

const cargo = join(root, "Cargo.toml");
const toml = readFileSync(cargo, "utf8");
const stamped = toml.replace(/(\[workspace\.package\][^[]*?\nversion\s*=\s*")[^"]+(")/, `$1${version}$2`);
if (stamped === toml && !toml.includes(`version = "${version}"`)) {
  console.error("could not find [workspace.package] version in Cargo.toml");
  process.exit(1);
}
writeFileSync(cargo, stamped);

const pkgPath = join(root, "apps/tutio/package.json");
const pkg = JSON.parse(readFileSync(pkgPath, "utf8"));
pkg.version = version;
writeFileSync(pkgPath, JSON.stringify(pkg, null, 2) + "\n");

const androidPath = join(root, "apps/tutio/src-tauri/tauri.android.conf.json");
const android = JSON.parse(readFileSync(androidPath, "utf8"));
android.bundle.android.versionCode = Number(version.split(".")[1]);
writeFileSync(androidPath, JSON.stringify(android, null, 2) + "\n");

console.log(version);
