// The account page's logic (site/app/src/account.mjs) against a fake sync server: signing in,
// refreshing, the PIN hash (docs/domain-model.md's vector, through WebCrypto, so the page and
// pin.rs can't drift), the exact shape of each write, and deleting the account. The live run
// against the local stack is crates/tutio-core/tests/live_sync.rs
// `the_account_page_writes_reach_devices_and_survive_old_pushes`.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { webcrypto } from "node:crypto";
import { ciFilter, globMatches } from "./ci-filters.mjs";
import {
  AVATARS,
  Account,
  AccountError,
  FAMILY_LOCK_KEY,
  LANG_FIELD,
  LAST_SESSION_KEY,
  MAIN_PROFILE_KEY,
  MAX_PROFILES,
  MAX_PROFILE_NAME,
  PROFILE_COLOR,
  PROFILE_FIELDS,
  PROFILE_PREFS_PREFIX,
  PIN_ITERATIONS,
  REAUTH_AFTER_SECS,
  SESSION_KEY,
  VIEWING_ERASED,
  VIEWING_PREFIX,
  hashPin,
  isPin,
  mainProfileUid,
  passwordProblem,
  profileAvatar,
  profileName,
  tokenClaims,
  withoutViewing,
} from "../site/app/src/account.mjs";
import { FINISHED_AT, deviceOf, episodeOf, historyCsv, watchHistory } from "../site/app/src/view.mjs";

const read = (path) => readFileSync(new URL(`../${path}`, import.meta.url), "utf8");
const VECTOR = "pbkdf2-sha256$100000$AAECAwQFBgcICQoLDA0ODw==$hp5sg1DFvrCsw5n7qsO2DSIEM4lrJqZHc00NjxWG4fo=";
const URL_ = "https://sync.example";

/** sessionStorage, in memory. */
function memoryStorage() {
  const m = new Map();
  return {
    m,
    getItem: (k) => (m.has(k) ? m.get(k) : null),
    setItem: (k, v) => m.set(k, String(v)),
    removeItem: (k) => m.delete(k),
  };
}

/** A fake server: `routes` maps "METHOD path-prefix" to a handler; every request is recorded. */
function fakeServer(routes) {
  const calls = [];
  const fetch = async (url, init) => {
    const u = new URL(url);
    const call = {
      method: init.method,
      path: u.pathname,
      query: u.search,
      headers: init.headers,
      body: init.body === undefined ? undefined : JSON.parse(init.body),
    };
    calls.push(call);
    const key = Object.keys(routes).find((k) => {
      const [m, p] = k.split(" ");
      return m === call.method && (u.pathname + u.search).startsWith(p);
    });
    if (!key) return new Response(`no route for ${call.method} ${u.pathname}${u.search}`, { status: 404 });
    const out = await routes[key](call);
    if (out instanceof Response) return out;
    return new Response(out === undefined ? "" : JSON.stringify(out), { status: 200 });
  };
  return { calls, fetch };
}

const tokenAnswer = (id = "user-1", email = "ana@example.com", n = 1) => ({
  access_token: `access-${n}`,
  refresh_token: `refresh-${n}`,
  expires_in: 3600,
  user: { id, email },
});

/** An access token as GoTrue makes them, carrying `claims`. */
const jwt = (claims) => `h.${Buffer.from(JSON.stringify(claims)).toString("base64url")}.s`;

function account(routes, { now = 1_000_000, storage = memoryStorage(), local = memoryStorage() } = {}) {
  const server = fakeServer(routes);
  const clock = { now };
  const acc = new Account({
    url: `${URL_}/`,
    key: "anon-key",
    fetch: server.fetch,
    storage,
    local,
    now: () => clock.now,
    crypto: webcrypto,
  });
  return { acc, server, clock, storage, local };
}

async function rejects(promise, code) {
  await assert.rejects(promise, (e) => e instanceof AccountError && e.code === code, `expected ${code}`);
}

test("the PIN hash reproduces docs/domain-model.md's vector with WebCrypto", async () => {
  const salt = Uint8Array.from({ length: 16 }, (_, i) => i);
  assert.equal(await hashPin("1234", { subtle: webcrypto.subtle, salt }), VECTOR);
  // The documented vector is the one the Rust side checks too.
  assert.ok(read("docs/domain-model.md").includes(VECTOR));
  assert.ok(read("crates/tutio-core/src/store/pin.rs").includes(VECTOR));
});

test("the page and the core agree on the PIN's rules and the account keys", () => {
  const pinRs = read("crates/tutio-core/src/store/pin.rs");
  const iterations = pinRs.match(/pub const PIN_ITERATIONS: u32 = ([\d_]+);/)[1].replaceAll("_", "");
  assert.equal(PIN_ITERATIONS, Number(iterations));
  assert.match(pinRs, /\(4\.\.=6\)\.contains\(&pin\.len\(\)\)/, "a PIN is 4 to 6 digits in pin.rs");
  for (const ok of ["1234", "000000", "98765"]) assert.ok(isPin(ok), ok);
  for (const bad of ["123", "1234567", "12a4", " 1234", "１２３４", ""]) assert.ok(!isPin(bad), bad);
  const keys = read("crates/tutio-core/src/keys.rs");
  assert.ok(keys.includes(`pub const MAIN_PROFILE: &str = "${MAIN_PROFILE_KEY}";`));
  assert.ok(keys.includes(`pub const FAMILY_LOCK: &str = "${FAMILY_LOCK_KEY}";`));
  assert.ok(read("crates/tutio-core/src/store/household.rs").includes('PROFILE_ORDER: &str = "position, uid"'));
});

/** The strings between quotes in what `re` captures of a file. */
const words = (path, re) => [...read(path).match(re)[1].matchAll(/"([^"]*)"/g)].map((m) => m[1]);

test("the page, the core and the mock keep the same list of what follows a person", () => {
  assert.deepEqual(words("crates/tutio-core/src/store/prefs.rs", /PROFILE_FIELDS: \[&str; \d+\] = \[([^\]]+)\]/), PROFILE_FIELDS);
  assert.deepEqual(words("packages/ui/src/lib/mock.ts", /const PROFILE_FIELDS = \[([^\]]+)\]/), PROFILE_FIELDS);
  assert.ok(read("crates/tutio-core/src/store/prefs.rs").includes(`const LANG: &str = "${LANG_FIELD}";`));
  assert.ok(read("crates/tutio-core/src/keys.rs").includes(`PROFILE_PREFS_PREFIX: &str = "${PROFILE_PREFS_PREFIX}";`));
});

test("the page offers the languages the apps do, and keeps the core's numbers", () => {
  const pairs = (path, re) => [...read(path).match(re)[1].matchAll(/\["([^"]+)", "([^"]+)"\]/g)].map((m) => [m[1], m[2]]);
  const ui = "site/app/src/ui.mjs";
  assert.deepEqual(pairs(ui, /const LANG_CHOICES = \[([\s\S]*?)\n\];/), pairs("packages/ui/src/lib/langChoices.ts", /LANG_CHOICES[^=]*= \[([\s\S]*?)\n\];/));
  const locales = [...read("packages/ui/src/lib/i18n/index.svelte.ts").matchAll(/\{ code: "([^"]+)", label: "([^"]+)" \}/g)].map((m) => [m[1], m[2]]);
  assert.equal(locales.length, 5);
  assert.deepEqual(pairs(ui, /const LOCALES = \[([\s\S]*?)\n\];/), locales);
  const colors = (path) => [...read(path).match(/const SUB_COLORS[^=]*= \[([\s\S]*?)\n\s*\];/)[1].matchAll(/"(#\w+)"/g)].map((m) => m[1]);
  assert.deepEqual(colors(ui), colors("packages/ui/src/routes/settings/+page.svelte"));
  assert.equal(MAX_PROFILES, Number(read("crates/tutio-core/src/store/mod.rs").match(/MAX_PROFILES: usize = (\d+)/)[1]));
  const household = read("crates/tutio-core/src/store/household.rs");
  assert.equal(MAX_PROFILE_NAME, Number(household.match(/MAX_PROFILE_NAME: usize = (\d+)/)[1]));
  assert.ok(household.includes(`PROFILE_COLOR: &str = "${PROFILE_COLOR}"`));
  assert.equal(FINISHED_AT, Number(read("crates/tutio-core/src/store/model.rs").match(/FINISHED_AT: f64 = ([\d.]+)/)[1]));
});

test("a new PIN goes out hashed, salted at random, with only the pin column", async () => {
  const { acc, server, storage } = account({
    "POST /auth/v1/token?grant_type=password": () => tokenAnswer(),
    "PATCH /rest/v1/profiles": (c) => [{ uid: "kid", pin: c.body.pin }],
  });
  await acc.signIn(" ana@example.com ", "secret-pass");
  assert.deepEqual(server.calls[0].body, { email: "ana@example.com", password: "secret-pass" });
  assert.equal(server.calls[0].headers.apikey, "anon-key");
  assert.ok(JSON.parse(storage.getItem(SESSION_KEY)).accessToken, "the session is in sessionStorage");

  await acc.setPin("kid", "4321");
  await acc.setPin("kid", "4321");
  const [a, b] = server.calls.filter((c) => c.method === "PATCH");
  assert.equal(a.path, "/rest/v1/profiles");
  assert.equal(a.query, "?uid=eq.kid&deleted=eq.false");
  assert.equal(a.headers.Authorization, "Bearer access-1");
  assert.equal(a.headers.Prefer, "return=representation");
  assert.deepEqual(Object.keys(a.body), ["pin"], "never updated_at: the server moves synced_at");
  assert.match(a.body.pin, /^pbkdf2-sha256\$100000\$[A-Za-z0-9+/]{22}==\$[A-Za-z0-9+/]{43}=$/);
  assert.notEqual(a.body.pin, b.body.pin, "a new salt every time");
  assert.ok(!JSON.stringify(server.calls).includes("4321"), "the PIN itself never leaves");
  // The server's own check of the format (supabase/migrations/20261220000000_profile_pin.sql).
  const check = /'\^pbkdf2-sha256\\\$\[0-9\]\{1,7\}\\\$\[A-Za-z0-9\+\/\]\+=\{0,2\}\\\$\[A-Za-z0-9\+\/\]\+=\{0,2\}\$'/;
  assert.match(read("supabase/migrations/20261220000000_profile_pin.sql"), check);
  assert.match(a.body.pin, /^pbkdf2-sha256\$[0-9]{1,7}\$[A-Za-z0-9+/]+={0,2}\$[A-Za-z0-9+/]+={0,2}$/);

  await acc.setPin("kid", null);
  assert.deepEqual(server.calls.at(-1).body, { pin: null });
  await rejects(acc.setPin("kid", "12"), "pin_invalid");
});

test("a profile deleted meanwhile is not a silent success", async () => {
  const { acc } = account({
    "POST /auth/v1/token?grant_type=password": () => tokenAnswer(),
    "PATCH /rest/v1/profiles": () => [],
  });
  await acc.signIn("ana@example.com", "pw");
  await rejects(acc.setPin("gone", "1234"), "profile_gone");
});

const household = (owner, { lock } = {}) => ({
  "GET /rest/v1/profiles": () => [
    { uid: "b", name: "Bia", color: "#fff", avatar: null, position: 1, pin: null, kids: false },
    { uid: "a", name: "Ana", color: "#fff", avatar: null, position: 0, pin: VECTOR, kids: true },
    { uid: "c", name: "Caio", color: "#fff", avatar: null, position: 1, pin: "", kids: true },
  ],
  "GET /rest/v1/settings": () => [
    ...(owner ? [{ key: MAIN_PROFILE_KEY, value: owner, updated_at: 5 }] : []),
    ...(lock ? [{ key: FAMILY_LOCK_KEY, value: lock, updated_at: 7 }] : []),
  ],
});

test("the household reads as the app sees it: order, main profile, PINs, kids", async () => {
  const { acc, server } = account({
    "POST /auth/v1/token?grant_type=password": () => tokenAnswer(),
    ...household(null, { lock: "1" }),
  });
  await acc.signIn("ana@example.com", "pw");
  const h = await acc.household();
  assert.deepEqual(
    h.profiles.map((p) => [p.uid, p.main, p.hasPin, p.kids]),
    [
      ["a", true, true, false], // first in order is main without account.owner; never kids
      ["b", false, false, false],
      ["c", false, false, true], // an empty pin is no PIN
    ],
  );
  assert.equal(h.locked, true);
  assert.equal(h.lockUpdatedAt, 7);
  const get = server.calls.find((c) => c.path === "/rest/v1/profiles");
  assert.match(get.query, /deleted=eq\.false/);
  assert.match(get.query, /order=position\.asc,uid\.asc/);
  assert.equal(mainProfileUid(h.profiles, "c"), "c");
  assert.equal(mainProfileUid(h.profiles, "missing"), "a");
  assert.equal(mainProfileUid([], null), null);
});

test("each profile shows the portrait the apps show", async () => {
  const ui = await import("../packages/ui/src/lib/avatars.ts");
  assert.equal(AVATARS, ui.AVATARS.length);
  for (let i = 0; i < 200; i++) {
    const uid = `uid-${i}`;
    assert.equal(profileAvatar(null, uid), ui.profileAvatar(null, uid));
    assert.equal(profileAvatar("fox", uid), ui.profileAvatar("fox", uid), "an avatar of older versions");
  }
  for (const { id } of ui.AVATARS) assert.equal(profileAvatar(id, "x"), id);
  assert.equal(profileAvatar(ui.INITIAL_AVATAR, "x"), null, "the plain letter");
  assert.match(profileAvatar("a99/../x", "x"), /^a\d\d$/, "never a path from the server");
});

test("both languages have the same texts and placeholders", async () => {
  const { STRINGS } = await import("../site/app/src/strings.mjs");
  const holes = (s) => (s.match(/\{\w+\}/g) ?? []).sort();
  assert.deepEqual(Object.keys(STRINGS.en).sort(), Object.keys(STRINGS["pt-BR"]).sort());
  for (const [k, v] of Object.entries(STRINGS.en)) assert.deepEqual(holes(v), holes(STRINGS["pt-BR"][k]), k);
});

test("the page speaks the language asked for, else the browser's, else English", async () => {
  const { pickLang } = await import("../site/app/src/strings.mjs");
  assert.equal(pickLang("?lang=en", ["pt-BR"]), "en");
  assert.equal(pickLang("?lang=pt-BR", ["en"]), "pt-BR");
  assert.equal(pickLang("", ["pt-PT", "en"]), "pt-BR");
  assert.equal(pickLang("", ["fr-FR", "pt"]), "pt-BR", "the first of the two the browser speaks");
  assert.equal(pickLang("?lang=xx", ["es-ES", "de"]), "en");
  assert.equal(pickLang("", []), "pt-BR", "a browser that says nothing gets the site's own");
});

// The page speaks two languages, the app five: what is written into a profile is the app's.
test("a kids profile without a language gets the family's, not the page's", async () => {
  const { appLanguage } = await import("../site/app/src/strings.mjs");
  assert.equal(appLanguage(undefined, "en", ["de-DE", "de", "en"]), "de");
  assert.equal(appLanguage(undefined, "en", ["es-AR"]), "es");
  assert.equal(appLanguage(undefined, "en", ["fr", "en"]), "fr");
  assert.equal(appLanguage(undefined, "pt-BR", ["en-US"]), "pt-BR", "the app opened the page in Portuguese");
  assert.equal(appLanguage(undefined, "en", ["pt-BR"]), "pt-BR");
  assert.equal(appLanguage(undefined, "en", ["ja", "ko"]), "en");
  assert.equal(appLanguage("fr", "pt-BR", ["de"]), "fr", "the main profile's choice wins");
});

test("a missing file of the app is a 404 nobody keeps, never the app's page", async () => {
  const { default: worker } = await import("../site/app/worker.js");
  const asked = [];
  const env = { ASSETS: { fetch: async (r) => (asked.push(new URL(r.url).pathname), new Response("<html>", { headers: { "Content-Type": "text/html" } })) } };
  for (const path of ["/_app/immutable/chunks/old.js", "/_app/version.json", "/pkg/tutio_web_bg.wasm", "/avatars/s/a99.webp"]) {
    const res = await worker.fetch(new Request(`https://app.tutio.online${path}`), env);
    assert.equal(res.status, 404, path);
    assert.equal(res.headers.get("Cache-Control"), "no-store", path);
    assert.equal(res.headers.get("X-Robots-Tag"), "noindex, nofollow");
    assert.equal(res.headers.get("X-Content-Type-Options"), "nosniff");
  }
  assert.deepEqual(asked, []);
  // The app's own addresses still open it: a title's id may well have a dot in it.
  for (const path of ["/library", "/detail/movie/tt1", "/detail/series/some.id"]) {
    assert.equal((await worker.fetch(new Request(`https://app.tutio.online${path}`), env)).status, 200, path);
  }
  assert.equal(asked.length, 3);
  // Files that exist never reach it (no invocation spent on them): only what isn't there does.
  const config = JSON.parse(read("site/app/wrangler.jsonc").replace(/^\s*\/\/.*$/gm, ""));
  assert.equal(config.main, "./worker.js");
  assert.equal(config.assets.binding, "ASSETS");
  assert.equal(config.assets.run_worker_first, undefined);
  assert.equal(config.observability.logs.invocation_logs, false);
});

test("the kids mark never goes on the main profile", async () => {
  const { acc, server } = account({
    "POST /auth/v1/token?grant_type=password": () => tokenAnswer(),
    ...household("b"),
    "PATCH /rest/v1/profiles": (c) => [{ uid: "x", ...c.body }],
  });
  await acc.signIn("ana@example.com", "pw");
  await rejects(acc.setKids("b", true), "main_profile");
  assert.equal(server.calls.filter((c) => c.method === "PATCH").length, 0);
  await acc.setKids("a", true);
  await acc.setKids("b", false); // taking a mark off is always fine
  const patches = server.calls.filter((c) => c.method === "PATCH");
  assert.deepEqual(
    patches.map((c) => [c.query, c.body]),
    [
      ["?uid=eq.a&deleted=eq.false", { kids: true }],
      ["?uid=eq.b&deleted=eq.false", { kids: false }],
    ],
  );
});

// Devices rate a kids profile's titles by its language: with none of its own, each would go
// by its system's.
test("marking a kids profile gives it a language when it chose none", async () => {
  const rows = [{ key: MAIN_PROFILE_KEY, value: "b", updated_at: 5 }];
  const { acc, server } = account({
    "POST /auth/v1/token?grant_type=password": () => tokenAnswer(),
    ...household("b"),
    "GET /rest/v1/settings": (c) => rows.filter((r) => !c.query.includes("key=eq.") || c.query.includes(`key=eq.${r.key}`)),
    "POST /rest/v1/settings": (c) => void rows.push(...c.body),
    "PATCH /rest/v1/profiles": (c) => [{ uid: "x", ...c.body }],
  });
  await acc.signIn("ana@example.com", "pw");
  await acc.setKids("a", true, "pt-BR");
  const written = server.calls.filter((c) => c.method === "POST" && c.path === "/rest/v1/settings");
  assert.deepEqual(
    written.map((c) => [c.body[0].key, JSON.parse(c.body[0].value)]),
    [["account.prefs.a", { lang: "pt-BR" }]],
  );
});

test("the family lock is dated after both this clock and the server's row, and read back", async () => {
  let row = { value: "0", updated_at: 2_000_000 }; // a device whose clock runs ahead
  const { acc, server, clock } = account({
    "POST /auth/v1/token?grant_type=password": () => tokenAnswer(),
    "GET /rest/v1/settings": () => (row ? [row] : []),
    "POST /rest/v1/settings": (c) => {
      const [r] = c.body;
      // tutio_touch: an older write is dropped without a word.
      if (!row || r.updated_at >= row.updated_at) row = { value: r.value, updated_at: r.updated_at };
    },
  });
  await acc.signIn("ana@example.com", "pw");
  assert.deepEqual(await acc.setFamilyLock(true), { value: "1", updatedAt: 2_000_001 });
  const post = server.calls.find((c) => c.method === "POST" && c.path === "/rest/v1/settings");
  assert.equal(post.headers.Prefer, "resolution=merge-duplicates,return=minimal");
  assert.deepEqual(post.body, [{ key: FAMILY_LOCK_KEY, value: "1", updated_at: 2_000_001 }]);
  // No row yet: dated now.
  row = null;
  clock.now += 10;
  assert.deepEqual(await acc.setFamilyLock(false), { value: "0", updatedAt: 1_000_010 });
});

test("a device writing the lock between the read and the write: tried again, then an error", async () => {
  let row = { value: "0", updated_at: 10 };
  let races = 0;
  const { acc, server } = account({
    "POST /auth/v1/token?grant_type=password": () => tokenAnswer(),
    "GET /rest/v1/settings": () => [row],
    "POST /rest/v1/settings": (c) => {
      if (races-- > 0) row = { value: "0", updated_at: c.body[0].updated_at + 50 }; // a device got there first
      else row = { value: c.body[0].value, updated_at: c.body[0].updated_at };
    },
  });
  await acc.signIn("ana@example.com", "pw");
  races = 1;
  assert.equal((await acc.setFamilyLock(true)).value, "1");
  assert.equal(server.calls.filter((c) => c.method === "POST" && c.path === "/rest/v1/settings").length, 2);
  races = 2;
  await rejects(acc.setFamilyLock(true), "setting_race");
});

test("household changes ask for the password again after five minutes", async () => {
  const { acc, server, clock } = account({
    "POST /auth/v1/token?grant_type=password": (c) =>
      c.body.password === "pw" ? tokenAnswer("user-1", "ana@example.com", server.calls.length) : new Response('{"error_code":"invalid_credentials"}', { status: 400 }),
    "POST /auth/v1/token?grant_type=refresh_token": () => tokenAnswer("user-1", "ana@example.com", 99),
    "PATCH /rest/v1/profiles": () => [{ uid: "a" }],
    "POST /rest/v1/rpc/delete_my_account": () => undefined,
  });
  await acc.signIn("ana@example.com", "pw");
  clock.now += REAUTH_AFTER_SECS + 1;
  assert.ok(acc.needsReauth());
  await rejects(acc.setPin("a", "1234"), "reauth_needed");
  await rejects(acc.setKids("a", true), "reauth_needed");
  await rejects(acc.setFamilyLock(true), "reauth_needed");
  await rejects(acc.deleteAccount("ana@example.com"), "reauth_needed");
  assert.equal(server.calls.filter((c) => c.method === "PATCH").length, 0);
  // A refresh keeps the token alive but is not the person typing their password.
  clock.now += 3600;
  await acc.fresh();
  assert.ok(acc.needsReauth());
  await rejects(acc.reauth("wrong"), "invalid_credentials");
  await acc.reauth("pw");
  assert.ok(!acc.needsReauth());
  await acc.setPin("a", "1234");
});

test("typing the password again leaves no second session behind", async () => {
  let n = 0;
  const { acc, server } = account({
    "POST /auth/v1/token?grant_type=password": () => tokenAnswer("user-1", "ana@example.com", ++n),
    "POST /auth/v1/logout": () => undefined,
  });
  await acc.signIn("ana@example.com", "pw");
  await acc.reauth("pw");
  const out = server.calls.filter((c) => c.path === "/auth/v1/logout");
  assert.deepEqual(out.map((c) => [c.query, c.headers.Authorization]), [["?scope=local", "Bearer access-1"]]);
  assert.equal(acc.session.accessToken, "access-2");
});

test("signing in ends the session a closed tab left, and only the page's own", async () => {
  let n = 0;
  const opened = () => ({ ...tokenAnswer(), access_token: jwt({ session_id: `s${++n}` }) });
  const local = memoryStorage();
  const tab = () =>
    account(
      {
        "POST /auth/v1/token?grant_type=password": opened,
        "POST /auth/v1/verify": opened,
        "POST /auth/v1/logout": () => undefined,
        "POST /rest/v1/rpc/delete_my_account": () => undefined,
        // A server that can't end them yet: nothing to say to whoever signs in.
        "POST /rest/v1/rpc/tutio_end_session": () => new Response("{}", { status: 404 }),
      },
      { local },
    );
  const ended = ({ server }) => server.calls.filter((c) => c.path.endsWith("tutio_end_session")).map((c) => c.body.p_session);
  const first = tab();
  await first.acc.signIn("ana@example.com", "pw");
  assert.deepEqual([ended(first), local.getItem(LAST_SESSION_KEY)], [[], "s1"]);
  assert.ok(![...local.m.values()].some((v) => v.includes(first.acc.session.accessToken)), "the id alone outlives the tab");
  // The tab was closed; the next one signs in, by a code this time.
  const second = tab();
  await second.acc.signInWithCode("ana@example.com", "12345678");
  assert.deepEqual(ended(second), ["s1"]);
  // The password typed again ends the one it replaces by itself.
  await second.acc.reauth("pw");
  assert.deepEqual([ended(second), local.getItem(LAST_SESSION_KEY)], [["s1"], "s3"]);
  await second.acc.signOut();
  assert.equal(local.getItem(LAST_SESSION_KEY), null);
  const third = tab();
  await third.acc.signIn("ana@example.com", "pw");
  assert.deepEqual(ended(third), []);
  await third.acc.deleteAccount("ana@example.com");
  assert.equal(local.getItem(LAST_SESSION_KEY), null);
});

test("a token that can't be read says nothing", () => {
  assert.deepEqual(tokenClaims(jwt({ session_id: "ü?>", amr: [] })).amr, []);
  for (const token of ["access-1", "a.b.c", "a.bnVsbA.c", "", undefined]) assert.deepEqual(tokenClaims(token), {}, String(token));
});

/** A server holding these rows, as the page's writes expect it. */
function rowsServer(tables) {
  const hit = (table, q) => {
    const wanted = [...new URLSearchParams(q)].filter(([, v]) => v.startsWith("eq.")).map(([k, v]) => [k, v.slice(3)]);
    return tables[table].filter((r) => wanted.every(([k, v]) => String(r[k] ?? false) === v));
  };
  const routes = { "POST /auth/v1/token?grant_type=password": () => tokenAnswer() };
  for (const table of Object.keys(tables)) {
    const path = `/rest/v1/${table}`;
    routes[`GET ${path}`] = (c) => {
      const q = new URLSearchParams(c.query);
      const from = Number(q.get("offset") ?? 0);
      const newest = q.get("order") === "updated_at.desc";
      const rows = q.get("key")?.startsWith("like.") ? tables[table] : hit(table, c.query);
      return (newest ? [...rows].sort((a, b) => b.updated_at - a.updated_at) : rows).slice(from, from + Number(q.get("limit") ?? 1000));
    };
    routes[`PATCH ${path}`] = (c) => hit(table, c.query).filter((r) => c.body.updated_at >= r.updated_at).map((r) => Object.assign(r, c.body));
    routes[`POST ${path}`] = (c) => {
      for (const row of c.body) {
        const keys = { settings: ["key"], watched: ["profile_uid", "item_id"] }[table] ?? ["uid"];
        const same = tables[table].find((r) => keys.every((k) => r[k] === row[k]));
        if (same) Object.assign(same, row);
        else tables[table].push({ ...row });
      }
    };
  }
  return routes;
}
const person = (uid, position, more = {}) => ({ uid, name: uid.toUpperCase(), color: "#fff", avatar: "a01", position, pin: null, kids: false, updated_at: 7, ...more });

test("a preference goes over what the server holds, field by field, one change at a time", async () => {
  const key = `${PROFILE_PREFS_PREFIX}a`;
  const settings = [{ key, value: '{"lang":"pt-BR","newer":[1],"subsOff":true}', updated_at: 2_000_000 }];
  const { acc, server, clock } = account(rowsServer({ settings }));
  await acc.signIn("ana@example.com", "pw");
  const a = { uid: "a", kids: false };
  const [first, second] = await Promise.all([acc.setPrefs(a, { autoSkip: true }), acc.setPrefs(a, { subsOff: null, lang: "fr" })]);
  assert.deepEqual(first, { lang: "pt-BR", newer: [1], subsOff: true, autoSkip: true });
  assert.deepEqual(second, { lang: "fr", newer: [1], autoSkip: true });
  assert.deepEqual(JSON.parse(settings[0].value), second);
  assert.equal(settings[0].updated_at, 2_000_002, "each one dated after the one before, whatever this clock says");
  const sent = server.calls.filter((c) => c.method === "POST" && c.path === "/rest/v1/settings");
  assert.deepEqual(Object.keys(sent[0].body[0]), ["key", "value", "updated_at"]);
  // What can't be read is replaced, as in the core.
  settings[0].value = "{";
  assert.deepEqual(await acc.setPrefs(a, { autoNext: false }), { autoNext: false });
  // Long after signing in, only a kids profile's language asks for the password (R-PROF-10).
  clock.now += REAUTH_AFTER_SECS + 1;
  await acc.setPrefs(a, { lang: "de" });
  await acc.setPrefs({ uid: "a", kids: true }, { autoNext: true });
  await rejects(acc.setPrefs({ uid: "a", kids: true }, { lang: "en" }), "reauth_needed");
  // One that failed doesn't hold the next.
  assert.deepEqual(await acc.setPrefs(a, { autoNext: null }), { lang: "de" });
});

test("each profile is read with what it chose", async () => {
  const { acc } = account(rowsServer({ profiles: [person("a", 0), person("b", 1)], settings: [{ key: `${PROFILE_PREFS_PREFIX}b`, value: '{"lang":"es"}', updated_at: 1 }] }));
  await acc.signIn("ana@example.com", "pw");
  assert.deepEqual((await acc.household()).profiles.map((p) => p.prefs), [{}, { lang: "es" }]);
});

test("a profile's name and portrait are dated after the server's copy, so the change wins", async () => {
  const profiles = [person("a", 0, { updated_at: 3_000_000 })];
  const { acc } = account(rowsServer({ profiles }));
  await acc.signIn("ana@example.com", "pw");
  await acc.renameProfile("a", { name: `  ${"é".repeat(60)}`, avatar: "a09" });
  assert.equal(profiles[0].name, "é".repeat(MAX_PROFILE_NAME));
  assert.equal(profiles[0].avatar, "a09");
  assert.equal(profiles[0].updated_at, 3_000_001);
  await rejects(acc.renameProfile("a", { name: "   ", avatar: "a09" }), "name_empty");
  await rejects(acc.renameProfile("gone", { name: "X", avatar: "a09" }), "profile_gone");
  assert.equal(profileName(" Ana "), "Ana");
});

test("a new profile goes last, with its language there before it", async () => {
  const profiles = [person("a", 0), person("b", 4)];
  const settings = [];
  const { acc, server, clock } = account(rowsServer({ profiles, settings }));
  await acc.signIn("ana@example.com", "pw");
  const uid = await acc.createProfile({ name: "Bia", avatar: "a03", kids: true, lang: "es" });
  assert.match(uid, /^[0-9a-f]{32}$/);
  assert.deepEqual(profiles[2], { uid, name: "Bia", color: PROFILE_COLOR, avatar: "a03", position: 5, kids: true, updated_at: clock.now, deleted: false });
  assert.deepEqual(settings, [{ key: PROFILE_PREFS_PREFIX + uid, value: '{"lang":"es"}', updated_at: clock.now }]);
  const writes = server.calls.filter((c) => c.method === "POST" && c.path.startsWith("/rest/")).map((c) => c.path);
  assert.deepEqual(writes, ["/rest/v1/settings", "/rest/v1/profiles"]);
  // No language chosen, none written: it goes on in each device's (R-SET-1).
  await acc.createProfile({ name: "Leo", avatar: "a04" });
  assert.deepEqual([profiles.length, settings.length], [4, 1]);
  for (let i = profiles.length; i < MAX_PROFILES; i++) profiles.push(person(`x${i}`, i));
  await rejects(acc.createProfile({ name: "Nine", avatar: "a03", lang: "es" }), "profile_limit");
  clock.now += REAUTH_AFTER_SECS + 1;
  await rejects(acc.createProfile({ name: "Late", avatar: "a03", lang: "es" }), "reauth_needed");
});

test("a profile is deleted with a mark the apps follow; never the main one", async () => {
  const profiles = [person("a", 0), person("b", 1)];
  const { acc, server, clock } = account(rowsServer({ profiles, settings: [] }));
  await acc.signIn("ana@example.com", "pw");
  await rejects(acc.deleteProfile("a"), "main_profile_delete");
  await acc.deleteProfile("b");
  assert.deepEqual([profiles[1].deleted, profiles[1].updated_at], [true, clock.now]);
  // Whose it was goes with it; its PIN and kids mark stay, for a device that brings it back.
  const sent = server.calls.find((c) => c.method === "PATCH").body;
  assert.deepEqual(sent, { name: "-", color: "#000000", avatar: null, deleted: true, updated_at: clock.now });
  clock.now += REAUTH_AFTER_SECS + 1;
  await rejects(acc.deleteProfile("b"), "reauth_needed");
});

test("taking a title out of the history marks its rows, dated after the newest", async () => {
  const progress = [
    { profile_uid: "a", video_id: "s:1:1", meta_id: "s", updated_at: 5 },
    { profile_uid: "a", video_id: "s:1:2", meta_id: "s", updated_at: 4_000_000 },
    { profile_uid: "b", video_id: "s:1:1", meta_id: "s", updated_at: 5 },
  ];
  const watched = [
    { profile_uid: "a", item_id: "m", meta_id: "m", updated_at: 5 },
    { profile_uid: "a", item_id: "s:1:1", meta_id: "s", updated_at: 5 },
  ];
  const { acc, server, clock } = account(rowsServer({ progress, watched, settings: [] }));
  await acc.signIn("ana@example.com", "pw");
  await acc.forgetWatched("a", "s");
  // What was watched goes, as when a device deletes it: only the row's ids and its date stay.
  const bodies = server.calls.filter((c) => c.method === "PATCH").map((c) => [c.path.split("/").pop(), c.body]);
  assert.deepEqual(bodies, [
    ["progress", { meta_id: "", meta_type: "", name: "", poster: null, background: null, position_secs: 0, duration_secs: 0, deleted: true, updated_at: 4_000_001 }],
    ["watched", { meta_id: "", meta_type: "", name: "", marked_at: 0, deleted: true, updated_at: clock.now }],
  ]);
  assert.deepEqual(progress.map((r) => [r.deleted ?? false, r.updated_at]), [[true, 4_000_001], [true, 4_000_001], [false, 5]]);
  assert.deepEqual(watched.slice(0, 2).map((r) => [r.deleted ?? false, r.updated_at]), [[false, 5], [true, clock.now]]);
  // The one stopped without a mark leaves the mark's deletion, or an import would bring it back.
  assert.deepEqual(watched.filter((r) => r.item_id === "s:1:2").map((r) => [r.profile_uid, r.deleted, r.updated_at]), [["a", true, 4_000_001]]);
  // All of it asks for a recent password; one title doesn't.
  clock.now += REAUTH_AFTER_SECS + 1;
  await rejects(acc.forgetWatched("a"), "reauth_needed");
  await acc.forgetWatched("a", "m");
  assert.equal(watched[0].deleted, true);
});

/** A row of the time watched as the core packs it: Ana's Dark and the news, and Leo's Dark. */
const VIEWED = read("crates/tutio-core/src/viewing.rs").match(/const SAMPLE_ROW: &str = r#"(.+)"#;/)[1];

test("the time watched is read as the core writes it, and loses only what is asked", () => {
  const row = (value) => {
    const { t, p } = JSON.parse(value);
    return Object.fromEntries(Object.entries(p).map(([uid, days]) => [uid, days.map(([day, lines]) => [day, lines.map(([i, ...rest]) => [t[i][0], ...rest])])]));
  };
  assert.deepEqual(row(VIEWED), {
    ana: [[20891, [["news", 0, 2, 60]]], [20892, [["news", 0, 2, 90], ["tt5753856", 2, 6, 2400, 7, 900]]]],
    leo: [[20892, [["tt5753856", 0, 1, 60]]]],
  });
  const noNews = withoutViewing(VIEWED, "ana", "news");
  assert.deepEqual(row(noNews), { ana: [[20892, [["tt5753856", 2, 6, 2400, 7, 900]]]], leo: [[20892, [["tt5753856", 0, 1, 60]]]] });
  assert.ok(!noNews.includes("news"), "a title nobody has leaves the row");
  const noAna = withoutViewing(VIEWED, "ana");
  assert.deepEqual(row(noAna), { leo: [[20892, [["tt5753856", 0, 1, 60]]]] });
  assert.equal(withoutViewing(noAna, "leo", "tt5753856"), "");
  // Nothing of theirs, a title nobody watched, a newer app's row, a damaged one.
  for (const [value, uid, id] of [[VIEWED, "bia", null], [VIEWED, "leo", "news"], ['{"v":2,"p":{"ana":[]}}', "ana", null], ["{", "ana", null], ["", "ana", null]])
    assert.equal(withoutViewing(value, uid, id), null, value.slice(0, 20));
  const core = read("crates/tutio-core/src/store/viewing.rs");
  assert.ok(core.includes(`const ERASED: &str = "${VIEWING_ERASED}";`) && core.includes('const EVERYTHING: &str = "*";'));
  assert.ok(read("crates/tutio-core/src/keys.rs").includes(`VIEWING_PREFIX: &str = "${VIEWING_PREFIX}";`));
});

test("clearing the history clears the time watched: a mark for the devices, and the rows here", async () => {
  const settings = [
    { key: `${VIEWING_PREFIX}0a.2027.0`, value: VIEWED, updated_at: 5_000_000 },
    { key: `${VIEWING_PREFIX}0b.2027.0`, value: withoutViewing(VIEWED, "leo"), updated_at: 5 },
  ];
  const watched = [];
  const { acc, server } = account(rowsServer({ progress: [], watched, settings }));
  await acc.signIn("ana@example.com", "pw");
  await acc.forgetWatched("ana", "news");
  assert.deepEqual(watched.map((r) => [r.profile_uid, r.item_id, r.updated_at, r.deleted]), [["ana", "viewing|news", 5_000_001, true]]);
  assert.ok(settings.every((r) => !r.value.includes("news") && r.updated_at > 5_000_001 && r.deleted === false));
  await acc.forgetWatched("ana");
  assert.equal(watched[1].item_id, "viewing|*");
  assert.ok(watched[1].updated_at > 5_000_001);
  assert.equal(settings[0].value, withoutViewing(VIEWED, "ana"), "Leo's stays");
  assert.deepEqual([settings[1].value, settings[1].deleted], ["", true], "an empty row gives its place back");
  // Nothing there: the mark still goes, for what a device hasn't sent.
  const posts = () => server.calls.filter((c) => c.method === "POST" && c.path === "/rest/v1/settings").length;
  const before = posts();
  await acc.forgetWatched("bia");
  assert.deepEqual([watched[2].profile_uid, posts()], ["bia", before]);
});

test("a long history comes a page at a time, whole", async () => {
  const watched = Array.from({ length: 2300 }, (_, i) => ({ profile_uid: "a", item_id: `m${i}`, meta_id: `m${i}`, meta_type: "movie", name: "M", marked_at: i, updated_at: i }));
  const { acc, server } = account(rowsServer({ progress: [], watched }));
  await acc.signIn("ana@example.com", "pw");
  assert.equal((await acc.watchedBy("a")).watched.length, 2300);
  const asked = server.calls.filter((c) => c.path === "/rest/v1/watched");
  assert.equal(asked.length, 3);
  assert.match(asked[0].query, /order=marked_at\.desc,item_id\.asc/, "no ties: a page could repeat or miss a row");
});

test("the devices: listed when the server can, one or all of the others signed out", async () => {
  let known = false;
  const { acc, server } = account({
    "POST /auth/v1/token?grant_type=password": () => tokenAnswer(),
    "POST /rest/v1/rpc/tutio_sessions": () => (known ? [{ id: "s1" }] : new Response('{"code":"PGRST202"}', { status: 404 })),
    "POST /rest/v1/rpc/tutio_end_session": () => undefined,
    "POST /auth/v1/logout": () => undefined,
  });
  await acc.signIn("ana@example.com", "pw");
  assert.equal(await acc.devices(), null);
  known = true;
  assert.deepEqual(await acc.devices(), [{ id: "s1" }]);
  await acc.signOutDevice("s1");
  assert.deepEqual(server.calls.at(-1).body, { p_session: "s1" });
  await acc.signOutOthers();
  assert.equal(server.calls.at(-1).query, "?scope=others");
  assert.ok(acc.session, "this tab stays in");
});

test("the email moves only after both codes, and the tab goes on under the new one", async () => {
  const { acc, server } = account({
    "POST /auth/v1/token?grant_type=password": () => tokenAnswer(),
    "PUT /auth/v1/user": (c) => (c.body.email === "taken@example.com" ? new Response('{"error_code":"email_exists","msg":"x"}', { status: 422 }) : {}),
    "POST /auth/v1/verify": (c) => (c.body.email === "ana@example.com" ? { msg: "proceed to confirm the other", code: 200 } : tokenAnswer("user-1", "ana@new.example", 2)),
    "POST /auth/v1/logout": () => undefined,
  });
  await acc.signIn("ana@example.com", "pw");
  await rejects(acc.requestEmailChange("taken@example.com"), "email_exists");
  await acc.requestEmailChange(" ana@new.example ");
  assert.deepEqual(server.calls.at(-1).body, { email: "ana@new.example" });
  assert.equal(await acc.confirmEmail("ana@example.com", "1234 5678"), false);
  assert.deepEqual(server.calls.at(-1).body, { type: "email_change", email: "ana@example.com", token: "12345678" });
  assert.equal(acc.session.email, "ana@example.com");
  assert.equal(await acc.confirmEmail("ana@new.example", "87654321"), true);
  assert.equal(acc.session.email, "ana@new.example");
});

test("the history shows one line per title: what was finished, and where the rest stopped", () => {
  const at = (video_id, position_secs, updated_at, meta_type = "series") => ({ video_id, meta_id: video_id.split(":")[0], meta_type, name: video_id, position_secs, duration_secs: 100, updated_at });
  const seen = (item_id, marked_at, meta_type = "series") => ({ item_id, meta_id: item_id.split(":")[0], meta_type, name: item_id, marked_at });
  const list = watchHistory({
    progress: [at("s:1:2", 95, 30), at("s:1:3", 40, 50), at("s:1:4", 10, 40), at("m", 50, 20, "movie"), at("m2", 30, 5, "movie")],
    watched: [seen("s:1:1", 10), seen("s:1:2", 30), seen("w", 60), seen("m2", 6, "movie")],
  });
  assert.deepEqual(
    list.map((t) => [t.metaId, t.at, t.episodes, t.whole, t.stopped]),
    [
      ["w", 60, 0, true, null],
      ["s", 50, 2, false, 0.4], // the last one stopped, not the furthest
      ["m", 20, 0, false, 0.5],
      ["m2", 6, 0, true, null], // seen already: watching it again isn't unfinished
    ],
  );
  assert.deepEqual(watchHistory({ progress: [], watched: [] }), []);
});

test("the CSV opens in a spreadsheet as text, never as a formula", () => {
  const labels = { date: "Date", title: "Title", episode: "Episode", type: "Type", state: "State", seen: "Watched", types: { movie: "Movie" } };
  const csv = historyCsv(
    {
      progress: [{ video_id: "tt1:2:10", meta_type: "other", name: '=HYPERLINK("x")', position_secs: 0, duration_secs: 0, updated_at: 2_000 }],
      watched: [{ item_id: "tt2", meta_type: "movie", name: "+1, two", marked_at: 100_000 }],
    },
    labels,
  );
  const lines = csv.split("\r\n");
  assert.equal(lines[0], '\ufeff"Date","Title","Episode","Type","State"');
  assert.match(lines[1], /^"1970-01-0\d \d\d:46","'\+1, two","","Movie","Watched"$/);
  assert.match(lines[2], /^"[^"]+","'=HYPERLINK\(""x""\)","S2 E10","other","0%"$/);
});

test("an episode is named by what its id says: an anime's counts episodes alone", () => {
  const ids = { "tt0944947:1:2": "S1 E2", "tmdb:1399:1:2": "S1 E2", "kitsu:1376:12": "E12", "mal:20:5": "E5", tt2: "", "tmdb:603": "", "tt1:x:2": "", "some:id:here": "" };
  for (const [id, said] of Object.entries(ids)) assert.equal(episodeOf(id), said, id);
  assert.equal(episodeOf(null), "");
});

test("each session is named by what its User-Agent says", () => {
  const on = (ua) => Object.values(deviceOf(ua));
  assert.deepEqual(on("Tutio/1.90.2026 (Windows)"), ["Tutio", "Windows"]);
  assert.deepEqual(on("Tutio/1.90.2026"), ["Tutio", ""]);
  assert.deepEqual(on("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0 Safari/537.36 Edg/143.0.0.0"), ["Edge", "Windows"]);
  assert.deepEqual(on("Mozilla/5.0 (iPhone; CPU iPhone OS 19_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/19.0 Mobile/15E148 Safari/604.1"), ["Safari", "iOS"]);
  assert.deepEqual(on("Mozilla/5.0 (X11; Linux x86_64; rv:145.0) Gecko/20100101 Firefox/145.0"), ["Firefox", "Linux"]);
  assert.deepEqual(on(null), ["", ""]);
});

test("an emailed code signs in and re-confirms too, never making an account", async () => {
  const { acc, server, clock } = account({
    "POST /auth/v1/otp": (c) =>
      c.body.email === "nobody@example.com"
        ? new Response('{"code":422,"error_code":"otp_disabled","msg":"Signups not allowed for otp"}', { status: 422 })
        : c.body.email === "busy@example.com"
          ? new Response('{"code":429,"error_code":"over_email_send_rate_limit"}', { status: 429 })
          : {},
    "POST /auth/v1/verify": (c) =>
      c.body.token === "12345678" ? tokenAnswer() : new Response('{"error_code":"otp_expired"}', { status: 403 }),
  });
  await acc.requestCode("ana@example.com");
  await acc.requestCode("nobody@example.com"); // answered like a known address
  await rejects(acc.requestCode("busy@example.com"), "too_many_requests");
  for (const c of server.calls) assert.equal(c.body.create_user, false);
  await rejects(acc.signInWithCode("ana@example.com", "00000000"), "code_invalid");
  await acc.signInWithCode("ana@example.com", " 1234 5678 ");
  const verify = server.calls.filter((c) => c.path === "/auth/v1/verify").at(-1);
  assert.deepEqual(verify.body, { type: "email", email: "ana@example.com", token: "12345678" });
  clock.now += REAUTH_AFTER_SECS + 1;
  await acc.reauthWithCode("12345678");
  assert.ok(!acc.needsReauth());
});

test("the token is refreshed within two minutes of expiring; a dead one signs the tab out", async () => {
  let refreshOk = true;
  const { acc, server, clock, storage } = account({
    "POST /auth/v1/token?grant_type=password": () => tokenAnswer(),
    "POST /auth/v1/token?grant_type=refresh_token": () =>
      refreshOk ? tokenAnswer("user-1", "ana@example.com", 2) : new Response('{"error_code":"refresh_token_not_found"}', { status: 400 }),
  });
  await acc.signIn("ana@example.com", "pw");
  clock.now += 3600 - 121;
  assert.equal((await acc.fresh()).accessToken, "access-1");
  clock.now += 2;
  const s = await acc.fresh();
  assert.equal(s.accessToken, "access-2");
  assert.deepEqual(server.calls.at(-1).body, { refresh_token: "refresh-1" });
  refreshOk = false;
  clock.now += 3600;
  await rejects(acc.fresh(), "session_expired");
  assert.equal(storage.getItem(SESSION_KEY), null);
});

test("a new password is checked first, then set after the current one signs in again", async () => {
  const { acc, server } = account({
    "POST /auth/v1/token?grant_type=password": (c) =>
      c.body.password === "old-password" ? tokenAnswer("user-1", "ana@example.com", 3) : new Response('{"error_code":"invalid_credentials"}', { status: 400 }),
    "PUT /auth/v1/user": (c) =>
      c.body.password === "old-password" ? new Response('{"error_code":"same_password"}', { status: 422 }) : {},
  });
  await acc.signIn("ana@example.com", "old-password");
  await rejects(acc.changePassword("old-password", "short"), "weak_password");
  await rejects(acc.changePassword("old-password", "ã".repeat(40)), "password_too_long");
  await rejects(acc.changePassword("not-it", "a brand new one"), "invalid_credentials");
  assert.equal(server.calls.filter((c) => c.method === "PUT").length, 0);
  await rejects(acc.changePassword("old-password", "old-password"), "same_password");
  await acc.changePassword("old-password", "a brand new one");
  const put = server.calls.at(-1);
  assert.equal(put.path, "/auth/v1/user");
  assert.equal(put.headers.Authorization, "Bearer access-3", "with the session the current password just made");
  assert.deepEqual(put.body, { password: "a brand new one" });
  assert.equal(passwordProblem("12345678"), null);
  assert.equal(passwordProblem("a".repeat(72)), null);
  assert.equal(passwordProblem("a".repeat(73)), "password_too_long");
});

test("a code emailed just now stands in for a forgotten password, and nothing else does", async () => {
  let n = 0;
  const by = (amr) => ({ ...tokenAnswer("user-1", "ana@example.com", ++n), access_token: jwt({ session_id: `s${n}`, amr }) });
  let otp = [{ method: "otp", timestamp: 1 }];
  const { acc, server, clock } = account({
    "POST /auth/v1/token?grant_type=password": (c) => (c.body.password === "old-password" ? by([{ method: "password", timestamp: 1 }]) : new Response('{"error_code":"invalid_credentials"}', { status: 400 })),
    "POST /auth/v1/verify": () => by(otp),
    "POST /auth/v1/logout": () => undefined,
    "PUT /auth/v1/user": () => ({}),
  });
  const puts = () => server.calls.filter((c) => c.method === "PUT").length;
  // Signed in by password, however recently: the current one is typed all the same.
  await acc.signIn("ana@example.com", "old-password");
  assert.ok(!acc.needsReauth() && !acc.confirmedByCode());
  await rejects(acc.changePassword("", "a brand new one"), "invalid_credentials");
  assert.equal(puts(), 0);
  await acc.reauthWithCode("12345678");
  assert.ok(acc.confirmedByCode());
  await rejects(acc.changePassword("", "short"), "weak_password");
  await acc.changePassword("", "a brand new one");
  assert.deepEqual([puts(), server.calls.at(-1).body], [1, { password: "a brand new one" }]);
  // Five minutes later the code is as old as any confirmation.
  clock.now += REAUTH_AFTER_SECS + 1;
  assert.ok(!acc.confirmedByCode());
  await rejects(acc.changePassword("", "yet another one"), "invalid_credentials");
  // A token that doesn't say how, or says it in another way, is no code.
  for (otp of [undefined, "otp", ["otp"], [null], [{ method: "password" }]]) {
    await acc.signInWithCode("ana@example.com", "12345678");
    assert.ok(!acc.confirmedByCode(), JSON.stringify(otp));
  }
  await acc.signOut();
  assert.ok(!acc.confirmedByCode());
  assert.equal(puts(), 1);
});

test("deleting the account takes the email typed back, then forgets the session", async () => {
  const { acc, server, storage } = account({
    "POST /auth/v1/token?grant_type=password": () => tokenAnswer("user-1", "Ana@Example.com"),
    "POST /rest/v1/rpc/delete_my_account": () => undefined,
  });
  await acc.signIn("ana@example.com", "pw");
  await rejects(acc.deleteAccount("someone@else.com"), "confirm_mismatch");
  assert.equal(server.calls.filter((c) => c.path.includes("delete_my_account")).length, 0);
  await acc.deleteAccount(" ana@example.COM ");
  const del = server.calls.at(-1);
  assert.equal(del.method, "POST");
  assert.equal(del.path, "/rest/v1/rpc/delete_my_account");
  assert.deepEqual(del.body, {});
  assert.equal(del.headers.Authorization, "Bearer access-1");
  assert.equal(storage.getItem(SESSION_KEY), null);
});

test("signing out ends this tab's session only", async () => {
  const { acc, server, storage } = account({
    "POST /auth/v1/token?grant_type=password": () => tokenAnswer(),
    "POST /auth/v1/logout": () => undefined,
  });
  await acc.signIn("ana@example.com", "pw");
  await acc.signOut();
  assert.equal(server.calls.at(-1).query, "?scope=local", "global would sign every device out");
  assert.equal(storage.getItem(SESSION_KEY), null);
});

test("storage used is counted per table without reading rows", async () => {
  const { acc, server } = account({
    "POST /auth/v1/token?grant_type=password": () => tokenAnswer(),
    "HEAD /rest/v1/": (c) => new Response(null, { status: 200, headers: { "Content-Range": c.path.endsWith("library") ? "0-0/42" : "*/0" } }),
  });
  await acc.signIn("ana@example.com", "pw");
  const used = await acc.usage();
  assert.deepEqual(used[0], { table: "library", used: 42, cap: 20000 });
  assert.ok(used.slice(1).every((u) => u.used === 0));
  for (const c of server.calls.filter((c) => c.method === "HEAD")) {
    assert.equal(c.headers.Prefer, "count=exact");
    assert.match(c.query, /deleted=eq\.false/);
  }
  // The caps shown are the server's (supabase/migrations).
  const caps = read("supabase/migrations/20261206000000_tutio_sync.sql");
  assert.match(caps, /library_cap after insert on public\.library\s+for each row execute function public\.tutio_row_cap\(20000,/);
});

test("server text reaches the page only as text, and the page runs no inline code", () => {
  for (const file of ["account", "ui", "dom", "view"].map((f) => `site/app/src/${f}.mjs`)) {
    const src = read(file);
    assert.doesNotMatch(src, /innerHTML|outerHTML|insertAdjacentHTML|document\.write|eval\(|new Function/, file);
  }
  const html = read("site/app/src/account.html");
  assert.doesNotMatch(html, /<script(?![^>]*\bsrc=)[^>]*>/, "no inline script");
  assert.doesNotMatch(html, /\sstyle=|\son[a-z]+=/i, "no inline style or handler");
});

test("the app host's build: strict CSP naming only the sync server, kept out of search", async () => {
  const { buildApp, syncOrigin } = await import("../site/app/build.mjs");
  const { mkdtempSync, readdirSync, rmSync } = await import("node:fs");
  const { tmpdir } = await import("node:os");
  const { join } = await import("node:path");
  const out = mkdtempSync(join(tmpdir(), "tutio-app-"));
  try {
    buildApp({ url: "https://abc123.supabase.co", key: "fake-public-key-for-tests", out });
    const files = readdirSync(out).sort();
    for (const f of ["_headers", "_redirects", "account.css", "account.html", "account.mjs", "robots.txt", "strings.mjs", "ui.mjs"]) {
      assert.ok(files.includes(f), f);
    }
    // Every module the page asks for is there.
    for (const m of files.filter((f) => f.endsWith(".mjs"))) {
      for (const [, asked] of readFileSync(join(out, m), "utf8").matchAll(/from "\.\/([^"]+)"/g)) assert.ok(files.includes(asked), `${m} asks for ${asked}`);
    }
    const headers = readFileSync(join(out, "_headers"), "utf8");
    const csp = headers.match(/Content-Security-Policy: (.+)/)[1];
    assert.equal(
      csp,
      "default-src 'self'; script-src 'self'; connect-src 'self' https://abc123.supabase.co; img-src 'self' data:; style-src 'self'; font-src 'self'; object-src 'none'; form-action 'self'; frame-ancestors 'none'; base-uri 'self'",
    );
    assert.doesNotMatch(csp, /unsafe|cloudflareinsights/, "no inline code, no analytics beacon");
    assert.match(headers, /X-Robots-Tag: noindex/);
    assert.equal(readFileSync(join(out, "robots.txt"), "utf8"), "User-agent: *\nAllow: /\n", "a page it may not ask for is one whose noindex it never reads");
    const html = readFileSync(join(out, "account.html"), "utf8");
    assert.match(html, /<meta name="tutio-sync-url" content="https:\/\/abc123\.supabase\.co">/);
    assert.match(html, /<meta name="tutio-sync-key" content="fake-public-key-for-tests">/);
    assert.doesNotMatch(html, /cloudflareinsights|\{\{/);
  } finally {
    rmSync(out, { recursive: true, force: true });
  }
  assert.equal(syncOrigin("http://127.0.0.1:54321"), "http://127.0.0.1:54321");
  for (const bad of ["http://abc.supabase.co", "https://abc.supabase.co/rest/v1", "nope"]) {
    assert.throws(() => syncOrigin(bad), bad);
  }
  assert.throws(() => buildApp({ url: "https://abc.supabase.co", key: '"><script>', out: join(tmpdir(), "never") }));
  // No key in the repository's copy of the page.
  assert.match(read("site/app/src/account.html"), /content="\{\{SYNC_KEY\}\}"/);
});

test("with the browser app, it takes the host's root under its own CSP and the account page keeps the strict one", async () => {
  const { buildApp, accountCsp, inlineScripts } = await import("../site/app/build.mjs");
  const { mkdtempSync, mkdirSync, readdirSync, rmSync, writeFileSync } = await import("node:fs");
  const { tmpdir } = await import("node:os");
  const { join } = await import("node:path");
  const web = mkdtempSync(join(tmpdir(), "tutio-web-"));
  const out = mkdtempSync(join(tmpdir(), "tutio-app-"));
  try {
    const start = '\n  import("/_app/immutable/entry/start.Ab1_-.js").then((kit) => kit.start(app, element));\n';
    writeFileSync(join(web, "index.html"), `<html><body><script>${start}</script></body></html>`);
    mkdirSync(join(web, "pkg"));
    writeFileSync(join(web, "pkg", "tutio_web_bg.wasm"), "");
    writeFileSync(join(web, "tutio-worker.js"), "");
    writeFileSync(join(web, "favicon.png"), "the interface's own");
    buildApp({ url: "https://abc123.supabase.co", key: "fake-public-key-for-tests", out, web });
    const files = readdirSync(out);
    for (const f of ["index.html", "tutio-worker.js", "pkg", "account.html"]) assert.ok(files.includes(f), f);
    assert.ok(!files.includes("_redirects"), "the app answers at /");

    const headers = readFileSync(join(out, "_headers"), "utf8");
    // Each address ends with exactly one policy: the app's, or the account page's alone.
    const rules = headers.split(/\n(?=\/)/);
    const app = rules.find((r) => r.startsWith("/*\n"));
    const account = rules.find((r) => r.startsWith("/account*"));
    const [appCsp] = app.match(/Content-Security-Policy: (.+)/).slice(1);
    assert.match(appCsp, /script-src 'self' 'wasm-unsafe-eval' 'sha256-[A-Za-z0-9+/=]+'/);
    assert.ok(appCsp.includes(`'${inlineScripts(readFileSync(join(web, "index.html"), "utf8"))[0]}'`));
    assert.match(appCsp, /connect-src 'self' https: https:\/\/abc123\.supabase\.co/);
    // A <video> plays from the sources' servers (https) and the page's own blob: subtitles:
    // never this computer or the home network, whose addresses would come from an add-on.
    assert.match(appCsp, /media-src 'self' blob: https:;/);
    assert.doesNotMatch(appCsp, /localhost|127\.0\.0\.1|http:/);
    assert.match(appCsp, /frame-ancestors 'none'/);
    assert.doesNotMatch(appCsp, /[ ]'unsafe-eval'|script-src[^;]*unsafe-inline/, "no eval, no inline code beyond the hashed start");
    assert.match(account, /! Content-Security-Policy\n/);
    assert.ok(account.includes(`Content-Security-Policy: ${accountCsp("https://abc123.supabase.co")}`));
    assert.match(headers, /X-Robots-Tag: noindex/);
    // The page goes untouched, so Cloudflare puts no script in it; the program's files don't
    // carry that (it would also stop their compression).
    assert.match(headers, /\n\/\n  Cache-Control: [^\n]*no-transform\n/);
    assert.equal(headers.match(/no-transform/g).length, 1);

    // The service worker knows the files as this host serves them, and nothing of the account page.
    const worker = readFileSync(join(out, "sw.js"), "utf8");
    const kept = JSON.parse(worker.match(/^const BUILD = (.*);$/m)[1]);
    assert.deepEqual(Object.keys(kept.files), ["/favicon.png", "/pkg/tutio_web_bg.wasm", "/tutio-worker.js"]);
    const icon = webcrypto.subtle.digest("SHA-256", readFileSync(join(out, "favicon.png")));
    assert.equal(kept.files["/favicon.png"], Buffer.from(await icon).toString("base64"));
    // Another server is another CSP, kept with the page: another version.
    buildApp({ url: "https://other.supabase.co", key: "fake-public-key-for-tests", out, web });
    assert.notEqual(readFileSync(join(out, "sw.js"), "utf8"), worker);
  } finally {
    rmSync(web, { recursive: true, force: true });
    rmSync(out, { recursive: true, force: true });
  }
});

test("ci runs these checks when a file they read changes", () => {
  const read = [
    "docs/domain-model.md",
    "crates/tutio-core/src/store/pin.rs",
    "crates/tutio-core/src/store/household.rs",
    "crates/tutio-core/src/keys.rs",
    "crates/tutio-core/src/store/prefs.rs",
    "crates/tutio-core/src/store/mod.rs",
    "crates/tutio-core/src/store/model.rs",
    "supabase/migrations/20261206000000_tutio_sync.sql",
    "supabase/migrations/20261220000000_profile_pin.sql",
    "site/app/src/account.mjs",
    "site/app/build.mjs",
    "packages/ui/src/lib/avatars.ts",
    "packages/ui/src/lib/hash.ts",
    "packages/ui/src/lib/mock.ts",
    "packages/ui/src/lib/langChoices.ts",
    "packages/ui/src/lib/i18n/index.svelte.ts",
    "packages/ui/src/routes/settings/+page.svelte",
    "site/app/src/ui.mjs",
    "site/app/src/view.mjs",
  ];
  const globs = ciFilter("tooling");
  const missing = read.filter((p) => !globs.some((g) => globMatches(g, p)));
  assert.deepEqual(missing, [], `the tooling filter misses ${missing.join(", ")}`);
  // The interface's flows open the page too (packages/ui/e2e).
  const ui = ciFilter("ui");
  for (const p of ["site/app/src/ui.mjs", "apps/web/worker.js"]) assert.ok(ui.some((g) => globMatches(g, p)), `the ui filter misses ${p}`);
});

test("parallel requests near expiry share a single rotating refresh token call", async () => {
  let validRefresh = "ref-1";
  let refreshes = 0;
  const { acc, clock } = account({
    "POST /auth/v1/token?grant_type=password": () => ({ ...tokenAnswer(), refresh_token: validRefresh }),
    "POST /auth/v1/token?grant_type=refresh_token": (c) => {
      refreshes++;
      if (c.body.refresh_token !== validRefresh) {
        return new Response('{"error_code":"refresh_token_already_used"}', { status: 400 });
      }
      validRefresh = "ref-2";
      return { ...tokenAnswer("user-1", "ana@example.com", 2), refresh_token: validRefresh };
    },
    ...household("b"),
  });
  await acc.signIn("ana@example.com", "pw");
  // Within the 120s refresh window: household() fires two GETs in Promise.all.
  clock.now += 3550;
  const house = await acc.household();
  assert.equal(refreshes, 1, "must not spend the rotating refresh token twice");
  assert.equal(house.profiles.length, 3);
  assert.equal(acc.session?.refreshToken, "ref-2");
});

test("a password typed again while the token was being refreshed keeps the newer session", async () => {
  let answer;
  const { acc, clock } = account({
    "POST /auth/v1/token?grant_type=password": () => tokenAnswer("user-1", "ana@example.com", 1),
    // The server already spent the token the password's session replaced.
    "POST /auth/v1/token?grant_type=refresh_token": () => new Promise((resolve) => (answer = resolve)),
  });
  await acc.signIn("ana@example.com", "pw");
  clock.now += 3550;
  const refreshing = acc.fresh();
  await new Promise((r) => setTimeout(r, 0));
  const typed = { ...acc.session, refreshToken: "typed", expiresAt: clock.now + 3600 };
  acc.save(typed);
  answer(tokenAnswer("user-1", "ana@example.com", 2));
  assert.equal((await refreshing).refreshToken, "typed");
  assert.equal(acc.session?.refreshToken, "typed");
  // Signed out meanwhile: it stays signed out.
  clock.now += 3550;
  const again = acc.fresh();
  await new Promise((r) => setTimeout(r, 0));
  acc.save(null);
  answer(tokenAnswer("user-1", "ana@example.com", 3));
  await assert.rejects(again, { code: "session_expired" });
  assert.equal(acc.session, null);
});
