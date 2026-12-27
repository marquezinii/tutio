// Drives the account page's own module (site/app/src/account.mjs) against a real sync server,
// for crates/tutio-core/tests/live_sync.rs: the page writes, the Rust side checks that devices
// receive the writes and can't undo them. Not a test of its own; the live test runs it.
//
//   TUTIO_LIVE_URL=... TUTIO_LIVE_KEY=... ACCOUNT_EMAIL=... ACCOUNT_PASSWORD=... \
//     node scripts/account-page-live.mjs <command>
//
//   household | pin <uid> <pin|-> | kids <uid> on|off | lock on|off | prefs <uid> <json> |
//   create <name> <lang> | delete-profile <uid> | history <uid> | forget <uid> [title] |
//   devices | end-device <session> | email <new address> | email-code <address> <code> | delete
//
// Each run signs in afresh by password (as a new tab would) and prints one JSON line: the
// result, or {"error": "<code>"} with exit code 2 when the page refuses.
import { webcrypto } from "node:crypto";
import { Account, AccountError } from "../site/app/src/account.mjs";
import { watchHistory } from "../site/app/src/view.mjs";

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
    case "prefs":
      result = await account.setPrefs({ uid: args[0], kids: false }, JSON.parse(args[1]));
      break;
    case "create":
      result = { uid: await account.createProfile({ name: args[0], avatar: "a01", kids: false, lang: args[1] }) };
      break;
    case "delete-profile":
      result = await account.deleteProfile(args[0]);
      break;
    case "history":
      result = watchHistory(await account.watchedBy(args[0]));
      break;
    case "forget":
      result = await account.forgetWatched(args[0], args[1] ?? null);
      break;
    case "devices":
      result = await account.devices();
      break;
    case "end-device":
      result = await account.signOutDevice(args[0]);
      break;
    case "email":
      result = await account.requestEmailChange(args[0]);
      break;
    case "email-code":
      result = { moved: await account.confirmEmail(args[0], args[1]) };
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
