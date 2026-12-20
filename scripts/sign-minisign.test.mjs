// sign-minisign.mjs signs the Windows installer for the updater in place of `tauri signer sign`,
// so the job holding the key runs no third-party code. These tests hold it to what Tauri itself
// does, with a throwaway key made by `tauri signer generate -p tutio-test` (Tauri CLI 2.13.0)
// and a signature `tauri signer sign --app-version 1.1026892.2026` made with it.
// THROWAWAY TEST KEY: it signs nothing real; Tutio's key is pinned in verify-minisign.mjs.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, test } from "node:test";
import { openSecretKey, scryptParams, signMinisign } from "./sign-minisign.mjs";
import { signedVersion, unwrap, verifyMinisign } from "./verify-minisign.mjs";

const TEST_KEY =
  "dW50cnVzdGVkIGNvbW1lbnQ6IHJzaWduIGVuY3J5cHRlZCBzZWNyZXQga2V5ClJXUlRZMEl5UklmV0dCdXp1YTRqamxIclRWcHNjcHhtdU9GcFRiVWJNU0d6WUE0VDkrWUFBQkFBQUFBQUFBQUFBQUlBQUFBQVFXYk1YV3pOR0lFQ2VpZm93ZnAxL2FoaTFrRHllWFdSR0pCNXZ5azZhM2lNL1hmQUF3emNjNERuSE5qcDFuUGFQTGdrZjBNVUI0Rk8xSkZob1JRbnNmZ2RsN1lTRSs2UzE0cmdwZEJJTC96M1hqMWZKdWtJUlR1Z1JyMlJ0RzBWSXZGUWdmN3JQVWc9Cg==";
const TEST_PASSWORD = "tutio-test";
const TEST_PUB =
  "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDJBNTZCRTg1M0UzNjhBRjQKUldUMGlqWStoYjVXS3Z5U25MdWNQdmQzYVVHVzhQS0diVGNHbFE1bFVYMlhra2dEZGI2UEVtcEUK";
const PAYLOAD = Buffer.from("hello tutio installer");
// What `tauri signer sign` wrote for PAYLOAD (saved as payload.bin).
const TAURI_SIG =
  "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVUMGlqWStoYjVXS2o4SWh6SXJSSTQ5eWFWS1RMQURteTZWYlJZM1hEUmJSTnpZSEdXU21DaGFuVksvWGVKWUlUdEErUXNqWUdJSzdUV0ZLL242T1JDelF4cDl2Uzg5Y0FvPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk3NzAyMzQzCWZpbGU6cGF5bG9hZC5iaW4JdmVyc2lvbjoxLjEwMjY4OTIuMjAyNgpyaEVjcm01aTJJSWdHaU9zKytUWVFwcUQyRkdBMFc4QUpXRDBkcTlKaHFXSVJQMXdaZzZVQkxVbnpsb3ZDQW1MOTBoT0dYeXlSeGh2aWpMTlh1allCdz09Cg==";
const VERSION = "1.1026892.2026";

test("the_fixture_is_a_real_tauri_signature", () => {
  assert.equal(verifyMinisign(PAYLOAD, TAURI_SIG, TEST_PUB), `timestamp:1797702343\tfile:payload.bin\tversion:${VERSION}`);
});

test("scrypt_parameters_follow_libsodium", () => {
  // The minisign crate's (Tauri's keys) and minisign's own defaults.
  assert.deepEqual(scryptParams(1048576n, 33554432n), { N: 2 ** 15, r: 8, p: 1 });
  assert.deepEqual(scryptParams(33554432n, 1073741824n), { N: 2 ** 20, r: 8, p: 1 });
  // Fewer operations than memory allows: p stays 1 and N follows the operations.
  assert.deepEqual(scryptParams(524288n, 1073741824n), { N: 2 ** 14, r: 8, p: 1 });
});

test("a_tauri_key_opens_with_its_password_only", () => {
  const key = openSecretKey(TEST_KEY, TEST_PASSWORD);
  // Its key id is the one in the public key (minisign shows it reversed: 2A56BE853E368AF4).
  assert.equal(key.keyId.toString("hex"), "f48a363e85be562a");
  assert.throws(() => openSecretKey(TEST_KEY, "wrong"), /wrong password/);
  assert.throws(() => openSecretKey(TEST_PUB, TEST_PASSWORD), /not a minisign secret key/);
});

test("signatures_read_like_tauri_ones_and_verify", () => {
  const key = openSecretKey(TEST_KEY, TEST_PASSWORD);
  const ours = signMinisign(PAYLOAD, key, { fileName: "payload.bin", version: VERSION, timestamp: 1797702343 });
  const comment = verifyMinisign(PAYLOAD, ours, TEST_PUB);
  assert.equal(signedVersion(comment), VERSION);
  // Same layout as Tauri's, line by line. (The Rust minisign crate adds random noise to each
  // signature, so the signature bytes themselves differ between any two signings.)
  const [a, b] = [unwrap(ours).split("\n"), unwrap(TAURI_SIG).split("\n")];
  assert.equal(a[0], b[0]);
  assert.equal(a[1].slice(0, 12), b[1].slice(0, 12), "algorithm and key id");
  assert.equal(a[1].length, b[1].length);
  assert.equal(a[2], b[2]);
  assert.equal(a[3].length, b[3].length);
  assert.ok(Buffer.from(ours, "base64").toString().endsWith("\n"));
  assert.throws(() => verifyMinisign(Buffer.from("other"), ours, TEST_PUB), /does not match the file/);
  assert.throws(() => signMinisign(PAYLOAD, key, { fileName: "a\tb", version: VERSION }), /bad file name/);
});

// ---- the command the release's signing job runs -----------------------------------------------

let roots = [];
afterEach(() => {
  for (const r of roots) rmSync(r, { recursive: true, force: true });
  roots = [];
});

function tree(pubkey) {
  const root = mkdtempSync(join(tmpdir(), "tutio-sign-"));
  roots.push(root);
  mkdirSync(join(root, "scripts"));
  for (const s of ["sign-minisign.mjs", "verify-minisign.mjs"]) copyFileSync(new URL(s, import.meta.url), join(root, "scripts", s));
  mkdirSync(join(root, "apps/desktop/src-tauri"), { recursive: true });
  writeFileSync(join(root, "apps/desktop/src-tauri/tauri.conf.json"), JSON.stringify({ plugins: { updater: { pubkey } } }));
  writeFileSync(join(root, "setup.exe"), PAYLOAD);
  return root;
}
const sign = (root, args, env) =>
  spawnSync(process.execPath, [join(root, "scripts/sign-minisign.mjs"), ...args], {
    cwd: root,
    encoding: "utf8",
    env: { ...process.env, TUTIO_MINISIGN_PUBKEY: TEST_PUB, TAURI_SIGNING_PRIVATE_KEY_PASSWORD: TEST_PASSWORD, ...env },
  });

test("the_command_writes_a_signature_for_the_version", () => {
  const root = tree(TEST_PUB);
  const r = sign(root, ["setup.exe", VERSION], { TAURI_SIGNING_PRIVATE_KEY: TEST_KEY });
  assert.equal(r.status, 0, r.stderr);
  const comment = verifyMinisign(PAYLOAD, readFileSync(join(root, "setup.exe.sig"), "utf8"), TEST_PUB);
  assert.match(comment, new RegExp(`^timestamp:\\d+\\tfile:setup\\.exe\\tversion:${VERSION.replace(/\./g, "\\.")}$`));
  // A path to the key file works too, as with `tauri build`.
  writeFileSync(join(root, "k.key"), TEST_KEY);
  rmSync(join(root, "setup.exe.sig"));
  assert.equal(sign(root, ["setup.exe", VERSION], { TAURI_SIGNING_PRIVATE_KEY: join(root, "k.key") }).status, 0);
  assert.ok(existsSync(join(root, "setup.exe.sig")));
});

test("the_command_writes_nothing_for_an_untrusted_key_or_a_wrong_password", () => {
  // The app trusts another key (Tutio's pin): this key's signature must not be written.
  const root = tree(TEST_PUB);
  const untrusted = tree(TEST_PUB);
  const r2 = spawnSync(process.execPath, [join(untrusted, "scripts/sign-minisign.mjs"), "setup.exe", VERSION], {
    cwd: untrusted,
    encoding: "utf8",
    env: { ...process.env, TUTIO_MINISIGN_PUBKEY: undefined, TAURI_SIGNING_PRIVATE_KEY: TEST_KEY, TAURI_SIGNING_PRIVATE_KEY_PASSWORD: TEST_PASSWORD },
  });
  assert.notEqual(r2.status, 0);
  assert.match(r2.stderr, /updater key changed/);
  assert.ok(!existsSync(join(untrusted, "setup.exe.sig")));
  const wrong = sign(root, ["setup.exe", VERSION], { TAURI_SIGNING_PRIVATE_KEY: TEST_KEY, TAURI_SIGNING_PRIVATE_KEY_PASSWORD: "x" });
  assert.match(wrong.stderr, /wrong password/);
  const none = sign(root, ["setup.exe", VERSION], { TAURI_SIGNING_PRIVATE_KEY: "" });
  assert.match(none.stderr, /TAURI_SIGNING_PRIVATE_KEY is empty/);
  assert.ok(!existsSync(join(root, "setup.exe.sig")));
  assert.equal(sign(root, ["setup.exe"], {}).status, 1);
});
