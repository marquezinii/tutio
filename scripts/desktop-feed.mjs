// Writes latest.json, the feed installed Windows apps poll for updates (tauri-plugin-updater):
//   node scripts/desktop-feed.mjs <installer.exe> <out.json> <download url> [notes]
// The installer's minisign signature is read from <installer.exe>.sig, which `tauri build` writes
// next to it when TAURI_SIGNING_PRIVATE_KEY is set. The version comes from the root package.json.
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { tutioPublicKey, verifyMinisign } from "./verify-minisign.mjs";

const [exe, out, url, notes = ""] = process.argv.slice(2);
if (!exe || !out || !url) {
  console.error("usage: node scripts/desktop-feed.mjs <installer.exe> <out.json> <download url> [notes]");
  process.exit(1);
}
if (!existsSync(`${exe}.sig`)) throw new Error(`${exe}.sig missing: was the build signed?`);
const { version } = JSON.parse(readFileSync(new URL("../package.json", import.meta.url), "utf8"));
const signature = readFileSync(`${exe}.sig`, "utf8").trim();
// Signed with the key installed copies trust, or nothing ships (they would refuse the update).
verifyMinisign(readFileSync(exe), signature, tutioPublicKey());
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
