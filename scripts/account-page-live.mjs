// Drives the account page's own module (site/app/src/account.mjs) against a real sync server,
// for crates/tutio-core/tests/live_sync.rs: the page writes, the Rust side checks that devices
// receive the writes and can't undo them. Not a test of its own; the live test runs it.
//
//   TUTIO_LIVE_URL=... TUTIO_LIVE_KEY=... ACCOUNT_EMAIL=... ACCOUNT_PASSWORD=... \
//     node scripts/account-page-live.mjs <household | pin <uid> <pin|-> | kids <uid> on|off | lock on|off | delete>
//
// Each run signs in afresh by password (as a new tab would) and prints one JSON line: the
// result, or {"error": "<code>"} with exit code 2 when the page refuses.
import { webcrypto } from "node:crypto";
import { Account, AccountError } from "../site/app/src/account.mjs";

const { TUTIO_LIVE_URL: url, TUTIO_LIVE_KEY: key, ACCOUNT_EMAIL: email, ACCOUNT_PASSWORD: password } = process.env;
if (!url || !key || !email || !password) {
  console.error("set TUTIO_LIVE_URL, TUTIO_LIVE_KEY, ACCOUNT_EMAIL and ACCOUNT_PASSWORD");
  process.exit(1);
}

const memory = new Map();
const account = new Account({
  url,
  key,
  fetch: globalThis.fetch,
  storage: {
    getItem: (k) => memory.get(k) ?? null,
    setItem: (k, v) => memory.set(k, v),
    removeItem: (k) => memory.delete(k),
  },
  crypto: webcrypto,
});

const [command, ...args] = process.argv.slice(2);
try {
  await account.signIn(email, password);
  let result;
  switch (command) {
    case "household":
      result = await account.household();
      break;
    case "pin":
      result = await account.setPin(args[0], args[1] === "-" ? null : args[1]);
      break;
    case "kids":
      result = await account.setKids(args[0], args[1] === "on");
      break;
    case "lock":
      result = await account.setFamilyLock(args[0] === "on");
      break;
    case "delete":
      await account.deleteAccount(email);
      result = { deleted: true };
      break;
    default:
      throw new Error(`unknown command ${command}`);
  }
  console.log(JSON.stringify(result ?? null));
} catch (e) {
  if (e instanceof AccountError) {
    console.log(JSON.stringify({ error: e.code }));
    process.exit(2);
  }
  throw e;
}
