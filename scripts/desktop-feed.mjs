// Writes latest.json, the feed installed Windows apps poll for updates (tauri-plugin-updater):
//   node scripts/desktop-feed.mjs <installer.exe> <out.json> <download url> [notes]
// The installer's minisign signature is read from <installer.exe>.sig, which
// scripts/sign-minisign.mjs writes in the release's signing job (the build itself never sees the
// key). The version comes from the root package.json, and the signature must be for it.
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { signedVersion, tutioPublicKey, verifyMinisign } from "./verify-minisign.mjs";

const [exe, out, url, notes = ""] = process.argv.slice(2);
if (!exe || !out || !url) {
  console.error("usage: node scripts/desktop-feed.mjs <installer.exe> <out.json> <download url> [notes]");
  process.exit(1);
}
// Installed copies refuse a download link in the clear (the feed itself isn't signed).
if (!/^https:\/\/[^/]/.test(url)) throw new Error(`${url}: the download link must use https`);
if (!existsSync(`${exe}.sig`)) throw new Error(`${exe}.sig missing: was the build signed?`);
const { version } = JSON.parse(readFileSync(new URL("../package.json", import.meta.url), "utf8"));
const signature = readFileSync(`${exe}.sig`, "utf8").trim();
// Signed with the key installed copies trust, or nothing ships (they would refuse the update).
const comment = verifyMinisign(readFileSync(exe), signature, tutioPublicKey());
// The updater has requireSignedVersion on: a signature for another version, or for none, would
// be refused by every installed copy.
const signed = signedVersion(comment);
if (signed !== version) throw new Error(`${exe}.sig is signed for version ${signed ?? "(none)"}, not ${version}`);
const entry = { signature, url };
const feed = {
  version,
  notes,
  pub_date: new Date().toISOString(),
  // The updater looks for "<os>-<arch>-<installer>" first, then "<os>-<arch>".
  platforms: { "windows-x86_64": entry, "windows-x86_64-nsis": entry },
};
writeFileSync(out, JSON.stringify(feed, null, 2) + "\n");
console.log(`${out}: ${version}`);
