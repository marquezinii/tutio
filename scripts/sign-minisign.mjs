#!/usr/bin/env node
// Signs a file for the Tauri updater, exactly as `tauri signer sign --app-version <version>`
// does, with Node alone: the release job that holds the private key runs no third-party code
// (no npm package, no downloaded binary), only this file and verify-minisign.mjs.
//
//   TAURI_SIGNING_PRIVATE_KEY=<key> TAURI_SIGNING_PRIVATE_KEY_PASSWORD=<password> \
//     node scripts/sign-minisign.mjs <file> <version>
//
// Writes <file>.sig: base64 of a minisign signature whose trusted comment is
// `timestamp:<unix>\tfile:<name>\tversion:<version>`. The app's updater has
// `requireSignedVersion` on, so it refuses an update whose feed announces any other version.
// The signature is checked against the pinned public key before it is written.
//
// The key is the one `tauri signer generate` writes (minisign's encrypted secret key, base64-
// wrapped as Tauri stores it, or as plain minisign text; or a path to such a file).
import { createPrivateKey, createPublicKey, createHash, scryptSync, sign } from "node:crypto";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { basename } from "node:path";
import { fileURLToPath } from "node:url";
import { signedVersion, tutioPublicKey, unwrap, verifyMinisign } from "./verify-minisign.mjs";

/**
 * libsodium's scrypt parameters (crypto_pwhash_scryptsalsa208sha256's pickparams), which
 * minisign stores as an opslimit and a memlimit.
 */
export function scryptParams(opslimit, memlimit) {
  const ops = opslimit < 32768n ? 32768n : opslimit;
  const r = 8n;
  let logN = 1n;
  let p;
  if (ops < memlimit / 32n) {
    p = 1n;
    const maxN = ops / (r * 4n);
    while (logN < 63n && 1n << logN <= maxN / 2n) logN++;
  } else {
    const maxN = memlimit / (r * 128n);
    while (logN < 63n && 1n << logN <= maxN / 2n) logN++;
    let maxrp = ops / 4n / (1n << logN);
    if (maxrp > 0x3fffffffn) maxrp = 0x3fffffffn;
    p = maxrp / r;
  }
  return { N: Number(1n << logN), r: Number(r), p: Number(p) };
}

/** Ed25519 private key from its 32-byte seed (PKCS#8 DER). */
function ed25519Private(seed) {
  const der = Buffer.concat([Buffer.from("302e020100300506032b657004220420", "hex"), seed]);
  return createPrivateKey({ key: der, format: "der", type: "pkcs8" });
}

/**
 * Opens a minisign secret key with its password: the key id and the Ed25519 private key.
 * Throws if the password is wrong (the decrypted key must hold its own public half).
 */
export function openSecretKey(keyText, password = "") {
  const lines = unwrap(keyText).split(/\r?\n/);
  const raw = Buffer.from(lines[1] ?? "", "base64");
  if (raw.length !== 158 || raw.subarray(0, 2).toString() !== "Ed") throw new Error("not a minisign secret key");
  const kdf = raw.subarray(2, 4).toString("latin1");
  const salt = raw.subarray(6, 38);
  const opslimit = raw.readBigUInt64LE(38);
  const memlimit = raw.readBigUInt64LE(46);
  let keynumSk = raw.subarray(54, 158);
  if (kdf === "Sc") {
    const { N, r, p } = scryptParams(opslimit, memlimit);
    const stream = scryptSync(Buffer.from(password, "utf8"), salt, keynumSk.length, {
      N,
      r,
      p,
      maxmem: 128 * N * r * p + 64 * 1024 * 1024,
    });
    keynumSk = Buffer.from(keynumSk.map((b, i) => b ^ stream[i]));
  } else if (kdf !== "\0\0") {
    throw new Error(`unknown key derivation ${JSON.stringify(kdf)}`);
  }
  const keyId = keynumSk.subarray(0, 8);
  const sk = keynumSk.subarray(8, 72);
  const privateKey = ed25519Private(sk.subarray(0, 32));
  const derived = Buffer.from(createPublicKey(privateKey).export({ format: "jwk" }).x, "base64url");
  if (!derived.equals(sk.subarray(32, 64))) throw new Error("wrong password for the signing key");
  return { keyId, privateKey };
}

/** The .sig text (base64-wrapped, as Tauri writes it) for `data`. */
export function signMinisign(data, { keyId, privateKey }, { fileName, version, timestamp = Math.floor(Date.now() / 1000) }) {
  if (!/^[^\t\n]+$/.test(fileName) || !/^[^\t\n]+$/.test(version)) throw new Error("bad file name or version");
  const signature = sign(null, createHash("blake2b512").update(data).digest(), privateKey);
  const trusted = `timestamp:${timestamp}\tfile:${fileName}\tversion:${version}`;
  const global = sign(null, Buffer.concat([signature, Buffer.from(trusted)]), privateKey);
  const box =
    "untrusted comment: signature from tauri secret key\n" +
    `${Buffer.concat([Buffer.from("ED"), keyId, signature]).toString("base64")}\n` +
    `trusted comment: ${trusted}\n` +
    `${global.toString("base64")}\n`;
  return Buffer.from(box).toString("base64");
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  const [file, version] = process.argv.slice(2);
  if (!file || !version) {
    console.error("usage: node scripts/sign-minisign.mjs <file> <version>  (key in TAURI_SIGNING_PRIVATE_KEY)");
    process.exit(1);
  }
  try {
    let key = process.env.TAURI_SIGNING_PRIVATE_KEY ?? "";
    if (!key.trim()) throw new Error("TAURI_SIGNING_PRIVATE_KEY is empty");
    if (!key.includes("\n") && key.length < 1024 && existsSync(key)) key = readFileSync(key, "utf8");
    const secret = openSecretKey(key, process.env.TAURI_SIGNING_PRIVATE_KEY_PASSWORD ?? "");
    const data = readFileSync(file);
    const sig = signMinisign(data, secret, { fileName: basename(file), version });
    // Only a signature installed copies will take is written.
    const comment = verifyMinisign(data, sig, tutioPublicKey());
    if (signedVersion(comment) !== version) throw new Error(`signed version is not ${version}`);
    writeFileSync(`${file}.sig`, sig);
    console.log(`${file}.sig: ${comment.replace(/\t/g, "  ")}`);
  } catch (e) {
    console.error(`${file}: ${e.message}`);
    process.exit(1);
  }
}
