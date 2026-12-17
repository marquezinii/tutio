import assert from "node:assert/strict";
import { createHash, generateKeyPairSync, sign } from "node:crypto";
import { test } from "node:test";
import { readFileSync } from "node:fs";
import { keyBytes, tutioPublicKey, verifyMinisign } from "./verify-minisign.mjs";

// A minisign key and signature built here, in the same layout Tauri writes (base64-wrapped).
function keys(id) {
  const { publicKey, privateKey } = generateKeyPairSync("ed25519");
  const pk = Buffer.from(publicKey.export({ format: "jwk" }).x, "base64url");
  const keyId = Buffer.isBuffer(id) ? id : Buffer.alloc(8, id);
  const pub = `untrusted comment: minisign public key\n${Buffer.concat([Buffer.from("Ed"), keyId, pk]).toString("base64")}\n`;
  return { privateKey, keyId, pub: Buffer.from(pub).toString("base64") };
}
function signFile(data, { privateKey, keyId }, comment = "file:x") {
  const sig = sign(null, createHash("blake2b512").update(data).digest(), privateKey);
  const global = sign(null, Buffer.concat([sig, Buffer.from(comment)]), privateKey);
  const text = `untrusted comment: signature\n${Buffer.concat([Buffer.from("ED"), keyId, sig]).toString("base64")}\ntrusted comment: ${comment}\n${global.toString("base64")}\n`;
  return Buffer.from(text).toString("base64");
}

test("a file signed with the key passes", () => {
  const k = keys(1);
  assert.equal(verifyMinisign(Buffer.from("installer"), signFile(Buffer.from("installer"), k), k.pub), "file:x");
});

test("a changed file, another key or a forged comment fail", () => {
  const k = keys(1);
  const other = keys(2);
  const sig = signFile(Buffer.from("installer"), k);
  assert.throws(() => verifyMinisign(Buffer.from("installer!"), sig, k.pub), /does not match the file/);
  assert.throws(() => verifyMinisign(Buffer.from("installer"), signFile(Buffer.from("installer"), other), k.pub), /another key/);
  const lines = Buffer.from(sig, "base64").toString().split("\n");
  lines[2] = "trusted comment: file:evil";
  assert.throws(() => verifyMinisign(Buffer.from("installer"), lines.join("\n"), k.pub), /trusted comment/);
});

test("the app's own public key parses", () => {
  const k = keys(3);
  // Wrong key id, but the key itself must read as a minisign public key.
  assert.throws(() => verifyMinisign(Buffer.from("x"), signFile(Buffer.from("x"), k), tutioPublicKey()), /another key/);
});

const CONF = readFileSync(new URL("../apps/desktop/src-tauri/tauri.conf.json", import.meta.url), "utf8");
const confWith = (pubkey) => {
  const conf = JSON.parse(CONF);
  conf.plugins.updater.pubkey = pubkey;
  return JSON.stringify(conf);
};
const withPin = (pin, fn) => {
  const before = process.env.TUTIO_MINISIGN_PUBKEY;
  process.env.TUTIO_MINISIGN_PUBKEY = pin;
  try {
    return fn();
  } finally {
    if (before === undefined) delete process.env.TUTIO_MINISIGN_PUBKEY;
    else process.env.TUTIO_MINISIGN_PUBKEY = before;
  }
};

test("tutio_key_matches_its_pin", () => {
  const key = tutioPublicKey();
  assert.equal(withPin(key, () => tutioPublicKey()), key);
  assert.equal(keyBytes(key).length, 32);
});

// The 8-byte key id is picked when a key is made, so anyone can make a key with Tutio's id.
// The pin compares the key itself.
test("a_key_with_the_same_id_is_refused", () => {
  const real = tutioPublicKey();
  const text = Buffer.from(real, "base64").toString("utf8").split(/\r?\n/)[1];
  const tutioId = Buffer.from(text, "base64").subarray(2, 10);
  const forged = keys(tutioId);
  assert.throws(() => withPin(real, () => tutioPublicKey(confWith(forged.pub))), /updater key changed/);
});

// The pin travels with the script, so CI's tooling job checks it on every change, not only a
// release; an empty override is a mistake, not "no pin".
test("the_built_in_pin_applies_without_the_env", () => {
  const forged = keys(Buffer.alloc(8, 7));
  const before = process.env.TUTIO_MINISIGN_PUBKEY;
  delete process.env.TUTIO_MINISIGN_PUBKEY;
  try {
    assert.ok(tutioPublicKey());
    assert.throws(() => tutioPublicKey(confWith(forged.pub)), /updater key changed/);
  } finally {
    if (before !== undefined) process.env.TUTIO_MINISIGN_PUBKEY = before;
  }
});

test("an_empty_pin_is_an_error", () => {
  assert.throws(() => withPin("", () => tutioPublicKey()), /empty/);
});
