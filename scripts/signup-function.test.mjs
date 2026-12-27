// Characterization tests for the sign-up Edge Function (supabase/functions/tutio-signup), run
// in Node without Deno: Node strips the TypeScript types, a resolve hook swaps the
// `jsr:@supabase/supabase-js` import for a fake admin client, and a fake `Deno` global hands
// over the handler given to `Deno.serve`. The function's file is used as it is.
import assert from "node:assert/strict";
import { registerHooks } from "node:module";
import { beforeEach, test } from "node:test";

const FAKE_CLIENT = `data:text/javascript,export const createClient = () => globalThis.__signupAdmin;`;
registerHooks({
  resolve(specifier, context, next) {
    if (specifier.startsWith("jsr:@supabase/supabase-js")) return { url: FAKE_CLIENT, shortCircuit: true };
    return next(specifier, context);
  },
});

/** Records every admin call and answers from `answers`. */
function fakeAdmin() {
  const calls = [];
  const answers = {
    rpc: async () => ({ data: true, error: null }),
    invite: async (email) => ({ data: { user: { id: `id-${email}` } }, error: null }),
    update: async () => ({ error: null }),
    // What GoTrue answers for a token that isn't a live session (supabase-js: AuthApiError).
    getUser: async () => ({ data: { user: null }, error: Object.assign(new Error("bad jwt"), { status: 403 }) }),
  };
  const admin = {
    calls,
    answers,
    rpc: (name, args) => (calls.push(["rpc", name, args]), answers.rpc(name, args)),
    auth: {
      getUser: (token) => (calls.push(["getUser", token]), answers.getUser(token)),
      admin: {
        inviteUserByEmail: (email, opts) => (calls.push(["invite", email, opts]), answers.invite(email, opts)),
        updateUserById: (id, attrs) => (calls.push(["update", id, attrs]), answers.update(id, attrs)),
      },
    },
  };
  return admin;
}

let handler;
globalThis.__signupAdmin = fakeAdmin();
globalThis.Deno = {
  env: { get: (k) => ({ SUPABASE_URL: "http://supabase.test", SUPABASE_SERVICE_ROLE_KEY: "service" })[k] },
  serve: (h) => {
    handler = h;
  },
};
await import("../supabase/functions/tutio-signup/index.ts");

let admin;
beforeEach(() => {
  // The client is created once at load: swap what it does, not the object.
  admin = globalThis.__signupAdmin;
  const fresh = fakeAdmin();
  admin.calls.length = 0;
  Object.assign(admin.answers, fresh.answers);
});

/** Calls the function; the minimum answer time is skipped (the clock isn't what's tested). */
async function call(body, { method = "POST", headers = {} } = {}) {
  const realSetTimeout = globalThis.setTimeout;
  globalThis.setTimeout = (fn) => realSetTimeout(fn, 0);
  try {
    const req = new Request("http://fn.test/tutio-signup", {
      method,
      headers: { "Content-Type": "application/json", ...headers },
      body: method === "POST" ? (typeof body === "string" ? body : JSON.stringify(body)) : undefined,
    });
    const res = await handler(req);
    return { status: res.status, body: await res.json() };
  } finally {
    globalThis.setTimeout = realSetTimeout;
  }
}

const signUp = (extra = {}) => ({ email: " Ana@Example.com ", password: "secret123", locale: "pt-BR", ...extra });

test("a_new_address_gets_a_code_in_its_language_and_is_marked_pending", async () => {
  const res = await call(signUp(), { headers: { "cf-connecting-ip": "203.0.113.9" } });
  assert.deepEqual(res, { status: 200, body: { ok: true, confirm: true } });
  assert.deepEqual(admin.calls, [
    ["rpc", "tutio_signup_allowed", { p_ip: "203.0.113.9", p_net: "203.0.113.0/24", p_email: "ana@example.com" }],
    ["invite", "ana@example.com", { data: { locale: "pt-BR" } }],
    ["update", "id-ana@example.com", { app_metadata: { signup_pending: true } }],
  ]);
});

test("a_taken_address_gets_the_same_answer_and_no_email", async () => {
  admin.answers.invite = async () => ({ data: null, error: { code: "email_exists", message: "x" } });
  assert.deepEqual(await call(signUp()), { status: 200, body: { ok: true, confirm: true } });
  // Older GoTrue only says it in the message.
  admin.answers.invite = async () => ({ data: null, error: { message: "A user with this email address has already been registered" } });
  assert.deepEqual(await call(signUp()), { status: 200, body: { ok: true, confirm: true } });
  assert.ok(!admin.calls.some(([k]) => k === "update"), "nothing is flagged");
});

test("requests_are_checked_before_any_email_or_throttle", async () => {
  const cases = [
    [{ method: "GET" }, undefined, 405, "method_not_allowed"],
    [{}, "{not json", 400, "bad_request"],
    [{}, signUp({ password: "short" }), 400, "weak_password"],
    // 72 bytes is bcrypt's limit: 37 two-byte letters pass the length check but not this one.
    [{}, signUp({ password: "é".repeat(37) }), 400, "weak_password"],
    [{}, signUp({ email: "no-at-sign" }), 400, "invalid_email"],
    [{}, signUp({ email: "a@b.c" }), 400, "invalid_email"],
    [{}, signUp({ email: `${"a".repeat(250)}@x.com` }), 400, "invalid_email"],
  ];
  for (const [opts, body, status, code] of cases) {
    assert.deepEqual(await call(body, opts), { status, body: { code } }, JSON.stringify(body));
  }
  assert.deepEqual(admin.calls, [], "nothing reached the backend");
  // 72 bytes exactly is fine; an unknown language falls back to English.
  await call(signUp({ password: "é".repeat(36), locale: "it" }));
  assert.deepEqual(admin.calls[1], ["invite", "ana@example.com", { data: { locale: "en" } }]);
});

test("throttled_or_failing_sign_ups_say_so", async () => {
  admin.answers.rpc = async () => ({ data: false, error: null });
  assert.deepEqual(await call(signUp()), { status: 429, body: { code: "too_many_signups" } });
  admin.answers.rpc = async () => ({ data: null, error: { code: "57014" } });
  assert.deepEqual(await call(signUp()), { status: 503, body: { code: "signup_failed" } });
  admin.answers.rpc = async () => ({ data: true, error: null });
  admin.answers.invite = async () => ({ data: null, error: { code: "over_email_send_rate_limit", message: "x" } });
  assert.deepEqual(await call(signUp()), { status: 429, body: { code: "over_email_send_rate_limit" } });
  admin.answers.invite = async () => ({ data: null, error: { code: "unexpected_failure", message: "x" } });
  assert.deepEqual(await call(signUp()), { status: 503, body: { code: "signup_failed" } });
  // Without the pending flag the account couldn't get its password: refused.
  admin.answers.invite = async () => ({ data: { user: { id: "u" } }, error: null });
  admin.answers.update = async () => ({ error: new Error("db down") });
  assert.deepEqual(await call(signUp()), { status: 503, body: { code: "signup_failed" } });
});

test("an_older_throttle_without_the_email_argument_is_still_used", async () => {
  admin.answers.rpc = async (_name, args) =>
    "p_email" in args ? { data: null, error: { code: "PGRST202" } } : { data: true, error: null };
  assert.equal((await call(signUp())).status, 200);
  const rpcs = admin.calls.filter(([k]) => k === "rpc").map(([, , args]) => Object.keys(args));
  assert.deepEqual(rpcs, [["p_ip", "p_net", "p_email"], ["p_ip", "p_net"]]);
});

/** The address and network the throttle is asked about for these request headers. */
async function throttledAs(headers) {
  await call(signUp(), { headers });
  const [, , args] = admin.calls.find(([k]) => k === "rpc");
  admin.calls.length = 0;
  return [args.p_ip, args.p_net];
}

test("the_client_address_is_the_one_the_proxy_saw", async () => {
  assert.deepEqual(await throttledAs({ "cf-connecting-ip": " 198.51.100.7 " }), ["198.51.100.7", "198.51.100.0/24"]);
  assert.deepEqual(await throttledAs({ "x-real-ip": "198.51.100.8" }), ["198.51.100.8", "198.51.100.0/24"]);
  // The left-most X-Forwarded-For entry is whatever the client sent: the right-most counts.
  assert.deepEqual(await throttledAs({ "x-forwarded-for": "1.2.3.4, 198.51.100.9" }), ["198.51.100.9", "198.51.100.0/24"]);
  assert.deepEqual(await throttledAs({}), ["unknown", "ip:unknown"]);
});

test("limits_apply_per_network", async () => {
  const net = async (ip) => (await throttledAs({ "cf-connecting-ip": ip }))[1];
  assert.equal(await net("010.1.2.3"), "10.1.2.0/24");
  // IPv6 by /48: homes usually get a /56 or more, so a /64 let one home count as 256
  // networks (or more).
  assert.equal(await net("2001:DB8:1:2:3:4:5:6"), "2001:db8:1::/48");
  assert.equal(await net("2001:db8:1:ff00::9"), "2001:db8:1::/48");
  assert.equal(await net("2001:db8::1"), "2001:db8:0::/48");
  // IPv4-compatible addresses (::a.b.c.d, so ::1 too) count as IPv4 hosts.
  assert.equal(await net("::1"), "0.0.0.0/24");
  // IPv4 inside IPv6 is the IPv4 host.
  assert.equal(await net("::ffff:203.0.113.5"), "203.0.113.0/24");
  assert.equal(await net("::ffff:cb00:7105"), "203.0.113.0/24");
  // Anything that doesn't parse is a bucket of its own.
  assert.equal(await net("256.1.1.1"), "ip:256.1.1.1");
  assert.equal(await net("1::2::3"), "ip:1::2::3");
  assert.equal(await net("not-an-ip"), "ip:not-an-ip");
});

/** An access token issued `ago` seconds back (only `iat` is read; getUser checks the rest). */
const token = (ago) =>
  `h.${Buffer.from(JSON.stringify({ iat: Date.now() / 1000 - ago })).toString("base64url")}.s`;
const pendingUser = (confirmedAgo, pending = true) => async () => ({
  data: {
    user: {
      id: "u1",
      email_confirmed_at: new Date(Date.now() - confirmedAgo * 1000).toISOString(),
      app_metadata: { signup_pending: pending },
    },
  },
  error: null,
});

test("finish_sets_the_first_password_once_right_after_the_code", async () => {
  admin.answers.getUser = pendingUser(30);
  const res = await call({ action: "finish", access_token: token(30), password: "secret123" });
  assert.deepEqual(res, { status: 200, body: { ok: true } });
  assert.deepEqual(admin.calls.at(-1), ["update", "u1", { password: "secret123", app_metadata: { signup_pending: false } }]);
});

test("finish_refuses_everything_else", async () => {
  const finish = (access_token = token(30), password = "secret123") => call({ action: "finish", access_token, password });
  // Not a real session.
  assert.deepEqual(await finish("junk"), { status: 401, body: { code: "sync_code_invalid" } });
  // The sign-up was already finished, or the session or confirmation is too old.
  admin.answers.getUser = pendingUser(30, false);
  assert.deepEqual(await finish(), { status: 409, body: { code: "signup_done" } });
  admin.answers.getUser = pendingUser(30);
  assert.deepEqual(await finish(token(601)), { status: 409, body: { code: "signup_done" } });
  admin.answers.getUser = pendingUser(901);
  assert.deepEqual(await finish(), { status: 409, body: { code: "signup_done" } });
  admin.answers.getUser = pendingUser(30);
  assert.deepEqual(await finish("not.a-jwt"), { status: 409, body: { code: "signup_done" } });
  // The password rules apply here too, before the session is even looked at.
  admin.calls.length = 0;
  assert.deepEqual(await finish(token(30), "short"), { status: 400, body: { code: "weak_password" } });
  assert.deepEqual(admin.calls, []);
  admin.answers.update = async () => ({ error: new Error("x") });
  assert.deepEqual(await finish(), { status: 400, body: { code: "signup_failed" } });
});

// The code is spent and the address confirmed by the time `finish` runs: refusing the session
// for a moment's trouble on the server's side ("code invalid") made the app give up, leaving
// an account with no password that only "forgot password" could recover. A failure to check
// the session is a failure to try again (the app then sets the password itself).
test("finish_says_try_again_when_the_session_couldnt_be_checked", async () => {
  const finish = () => call({ action: "finish", access_token: token(30), password: "secret123" });
  for (const status of [500, 502, 503, undefined, 0]) {
    admin.answers.getUser = async () => ({
      data: { user: null },
      error: Object.assign(new Error("upstream"), { status }),
    });
    assert.deepEqual(await finish(), { status: 503, body: { code: "sync_auth_failed" } }, `status ${status}`);
  }
  for (const status of [401, 403, 404]) {
    admin.answers.getUser = async () => ({
      data: { user: null },
      error: Object.assign(new Error("bad jwt"), { status }),
    });
    assert.deepEqual(await finish(), { status: 401, body: { code: "sync_code_invalid" } }, `status ${status}`);
  }
  admin.answers.getUser = async () => ({ data: { user: null }, error: null });
  assert.deepEqual(await finish(), { status: 401, body: { code: "sync_code_invalid" } });
});

// The account's web page (app.tutio.online, ADR 0007) calls the function from the browser.
test("the_web_page_gets_its_preflight_and_cors_headers_on_every_reply", async () => {
  const app = "https://app.tutio.online";
  const pre = await handler(
    new Request("http://fn.test/tutio-signup", {
      method: "OPTIONS",
      headers: { Origin: app, "Access-Control-Request-Method": "POST", "Access-Control-Request-Headers": "authorization, apikey, content-type" },
    }),
  );
  assert.equal(pre.status, 204);
  assert.equal(pre.headers.get("Access-Control-Allow-Origin"), app);
  assert.match(pre.headers.get("Access-Control-Allow-Methods"), /POST/);
  for (const h of ["authorization", "apikey", "content-type", "x-client-info"]) {
    assert.match(pre.headers.get("Access-Control-Allow-Headers"), new RegExp(h));
  }
  assert.equal(pre.headers.get("Vary"), "Origin");
  assert.equal(admin.calls.length, 0, "a preflight does nothing");

  const realSetTimeout = globalThis.setTimeout;
  globalThis.setTimeout = (fn) => realSetTimeout(fn, 0);
  try {
    const ask = (origin, method = "POST") =>
      handler(
        new Request("http://fn.test/tutio-signup", {
          method,
          headers: { "Content-Type": "application/json", Origin: origin },
          body: method === "POST" ? JSON.stringify(signUp()) : undefined,
        }),
      );
    const ok = await ask(app);
    assert.equal(ok.status, 200);
    assert.equal(ok.headers.get("Access-Control-Allow-Origin"), app);
    assert.equal(ok.headers.get("Content-Type"), "application/json");
    // The web page's dev server too.
    const dev = await ask("http://localhost:5173");
    assert.equal(dev.headers.get("Access-Control-Allow-Origin"), "http://localhost:5173");
    // Refusals carry them as well, so the page can read the code.
    const wrong = await ask(app, "GET");
    assert.equal(wrong.status, 405);
    assert.equal(wrong.headers.get("Access-Control-Allow-Origin"), app);
    // Any other page is never named: the browser keeps the answer from it.
    const other = await ask("https://evil.example");
    assert.equal(other.headers.get("Access-Control-Allow-Origin"), app);
  } finally {
    globalThis.setTimeout = realSetTimeout;
  }
});
