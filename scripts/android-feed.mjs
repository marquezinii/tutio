// Writes latest-android.json, the feed installed Android apps poll for updates:
//   node scripts/android-feed.mjs <apk> <out.json> <download url> [notes]
// The version comes from the root package.json (1.<build>.<year>); versionCode is the build,
// the same number scripts/set-version.mjs stamps into the APK.
import { createHash } from "node:crypto";
import { readFileSync, writeFileSync } from "node:fs";

const [apk, out, url, notes = ""] = process.argv.slice(2);
if (!apk || !out || !url) {
  console.error("usage: node scripts/android-feed.mjs <apk> <out.json> <download url> [notes]");
  process.exit(1);
}
// Installed copies only download over https, as on Windows (desktop-feed.mjs).
if (!/^https:\/\/[^/]/.test(url)) throw new Error(`${url}: the download link must use https`);
const { version } = JSON.parse(readFileSync(new URL("../package.json", import.meta.url), "utf8"));
const versionCode = Number(version.split(".")[1]);
if (!Number.isSafeInteger(versionCode) || versionCode <= 0) throw new Error(`can't read the build from ${version}`);
const sha256 = createHash("sha256").update(readFileSync(apk)).digest("hex");
const feed = { version, versionCode, url, sha256, notes };
writeFileSync(out, JSON.stringify(feed, null, 2) + "\n");
console.log(feed);
