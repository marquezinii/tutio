#!/usr/bin/env node
// Checks a file against a minisign signature, the format the Tauri updater signs installers
// with, using Tutio's public key (apps/desktop/src-tauri/tauri.conf.json, plugins.updater.pubkey).
// A release whose installer was signed with any other key would be refused by every installed
// copy, so the release workflow checks it before publishing anything.
//
//   node scripts/verify-minisign.mjs <file> [<file>.sig]
// Both the public key and the signature may be given as Tauri stores them (base64 of the
// minisign text) or as plain minisign text.
import { createHash, createPublicKey, verify } from "node:crypto";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

/** The minisign text, whether given as is or base64-wrapped (Tauri's way). */
export function unwrap(text) {
  const t = text.trim();
  if (t.startsWith("untrusted comment:")) return t;
  return Buffer.from(t, "base64").toString("utf8").trim();
}

function parsePublicKey(text) {
  const lines = unwrap(text).split(/\r?\n/);
  const raw = Buffer.from(lines[1] ?? "", "base64");
  if (raw.length !== 42 || raw.subarray(0, 2).toString() !== "Ed") throw new Error("not a minisign public key");
  return { keyId: raw.subarray(2, 10), key: raw.subarray(10, 42) };
}

function parseSignature(text) {
  const lines = unwrap(text).split(/\r?\n/);
  const raw = Buffer.from(lines[1] ?? "", "base64");
  const trusted = lines[2] ?? "";
  if (raw.length !== 74 || !trusted.startsWith("trusted comment: ")) throw new Error("not a minisign signature");
  return {
    algorithm: raw.subarray(0, 2).toString(),
    keyId: raw.subarray(2, 10),
    signature: raw.subarray(10, 74),
    trustedComment: trusted.slice("trusted comment: ".length),
    globalSignature: Buffer.from(lines[3] ?? "", "base64"),
  };
}

function ed25519(key) {
  return createPublicKey({ key: { kty: "OKP", crv: "Ed25519", x: key.toString("base64url") }, format: "jwk" });
}

/** Throws unless `data` carries a valid signature by `publicKey` (trusted comment included). */
export function verifyMinisign(data, signatureText, publicKeyText) {
  const pk = parsePublicKey(publicKeyText);
  const sig = parseSignature(signatureText);
  if (!sig.keyId.equals(pk.keyId)) {
    throw new Error(`signed with another key (${sig.keyId.toString("hex")}, expected ${pk.keyId.toString("hex")})`);
  }
  // "ED": the file's BLAKE2b-512 hash is signed (what Tauri and recent minisign write).
  let message;
  if (sig.algorithm === "ED") message = createHash("blake2b512").update(data).digest();
  else if (sig.algorithm === "Ed") message = data;
  else throw new Error(`unknown signature algorithm ${sig.algorithm}`);
  const key = ed25519(pk.key);
  if (!verify(null, message, key, sig.signature)) throw new Error("signature does not match the file");
  const global = Buffer.concat([sig.signature, Buffer.from(sig.trustedComment)]);
  if (sig.globalSignature.length !== 64 || !verify(null, global, key, sig.globalSignature)) {
    throw new Error("trusted comment signature does not match");
  }
  return sig.trustedComment;
}

/**
 * The `version:` field of a trusted comment as Tauri writes it
 * (`timestamp:<unix>\tfile:<name>\tversion:<version>`), or null. The app's updater has
 * `requireSignedVersion` on: it refuses an update whose feed announces another version.
 */
export function signedVersion(trustedComment) {
  const field = trustedComment.split("\t").find((f) => f.startsWith("version:"));
  return field ? field.slice("version:".length) : null;
}

/** The 32 raw Ed25519 bytes of a minisign public key (base64-wrapped or not). */
export function keyBytes(publicKeyText) {
  return parsePublicKey(publicKeyText).key;
}

/**
 * The key installed copies trust (tutio.key's public half). It never changes: a new key would
 * strand every installed app on its current version.
 */
export const PINNED_PUBKEY =
  "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IEY2Q0Y2MDVCRDBCODBBNEUKUldST0NyalFXMkRQOWdJcEJZVHRnNFhuN0VWZmZVaFBTVnlRejFYdUg3NjVVZzIzWWdWdndkYVMK";

/**
 * Tutio's updater public key, as the desktop app ships it. A commit whose key differs from the
 * pin (`PINNED_PUBKEY`, or `TUTIO_MINISIGN_PUBKEY` when set) is refused: installed copies would
 * reject every update signed with another key. The key itself is compared, not its 8-byte id,
 * which anyone can copy into a key of their own.
 */
export function tutioPublicKey(
  confText = readFileSync(new URL("../apps/desktop/src-tauri/tauri.conf.json", import.meta.url), "utf8"),
) {
  const key = JSON.parse(confText)?.plugins?.updater?.pubkey;
  if (!key) throw new Error("no updater pubkey in tauri.conf.json");
  const pin = process.env.TUTIO_MINISIGN_PUBKEY ?? PINNED_PUBKEY;
  if (!pin.trim()) throw new Error("TUTIO_MINISIGN_PUBKEY is empty: unset it to use the built-in pin");
  if (!keyBytes(pin).equals(keyBytes(key))) {
    throw new Error("updater key changed: tauri.conf.json no longer has the key installed apps trust");
  }
  return key;
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  const [file, sigFile = `${file}.sig`] = process.argv.slice(2);
  if (!file) {
    console.error("usage: node scripts/verify-minisign.mjs <file> [<file>.sig]");
    process.exit(1);
  }
  try {
    const comment = verifyMinisign(readFileSync(file), readFileSync(sigFile, "utf8"), tutioPublicKey());
    console.log(`${file}: good signature (${comment})`);
  } catch (e) {
    console.error(`${file}: ${e.message}`);
    process.exit(1);
  }
}
