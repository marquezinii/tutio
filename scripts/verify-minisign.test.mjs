import assert from "node:assert/strict";
import { createHash, generateKeyPairSync, sign } from "node:crypto";
import { test } from "node:test";
import { tutioPublicKey, verifyMinisign } from "./verify-minisign.mjs";

// A minisign key and signature built here, in the same layout Tauri writes (base64-wrapped).
function keys(id) {
  const { publicKey, privateKey } = generateKeyPairSync("ed25519");
  const pk = Buffer.from(publicKey.export({ format: "jwk" }).x, "base64url");
  const keyId = Buffer.alloc(8, id);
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
