// Starts a Tutio account: emails a one-time code (Supabase's invite email, branded in
// supabase/templates/invite.html) that the app trades for a session, then sets the password,
// the same way "forgot password" works. Direct sign-ups stay off; accounts come only from here.
//
// The answer never says whether the address already has an account: a taken address gets the
// same "code sent" answer, after the same minimum time, and simply no email. The app tells
// people who already have an account to sign in or reset their password instead. (GoTrue's own
// public /recover endpoint still gives it away, by timing and by its per-address resend limit;
// that can't be closed from here while installed apps use it.)
//
// The password is set here once the code is in ({ action: "finish" }), not through the user
// endpoint: that one emails "your password was changed", which a brand-new account shouldn't get.
// Only an account still finishing its sign-up (a flag in app_metadata, which users can't edit)
// may do it; later changes go through the normal, notified path.
//
// Needs a real SMTP provider (the built-in mailer only reaches the project's team). The app
// also understands the old answer ({ ok: true } without `confirm`, account ready to sign in).
import { createClient } from "jsr:@supabase/supabase-js@2";

const admin = createClient(Deno.env.get("SUPABASE_URL")!, Deno.env.get("SUPABASE_SERVICE_ROLE_KEY")!, {
  auth: { persistSession: false, autoRefreshToken: false },
});

const EMAIL = /^[^\s@]+@[^\s@]+\.[^\s@]{2,}$/;
// App languages; emails are written in the one stored on the account.
const LOCALES = new Set(["en", "pt-BR", "es", "fr", "de"]);

// The address the platform's proxy saw. The left-most X-Forwarded-For entry is whatever the
// client sent, so it is never used; the right-most one is appended by the trusted proxy.
// The global daily cap in tutio_signup_allowed bounds abuse even if this were forged.
function clientIp(req: Request): string {
  const direct = req.headers.get("cf-connecting-ip") ?? req.headers.get("x-real-ip");
  if (direct?.trim()) return direct.trim();
  const chain = (req.headers.get("x-forwarded-for") ?? "").split(",").map((s) => s.trim()).filter(Boolean);
  return chain.at(-1) ?? "unknown";
}

// The network an address belongs to: IPv4 /24, IPv6 /48 (IPv4-mapped IPv6 counts as the
// IPv4 address). Limits per network stop one host with many addresses from using up the
// day's sign-ups for everyone. Anything that doesn't parse cleanly is its own bucket.
const V4 = /^(\d{1,3})\.(\d{1,3})\.(\d{1,3})\.(\d{1,3})$/;
function v4Net(ip: string): string | null {
  const m = V4.exec(ip);
  if (!m || m.slice(1).some((o) => Number(o) > 255)) return null;
  return `${Number(m[1])}.${Number(m[2])}.${Number(m[3])}.0/24`;
}
function v6Groups(ip: string): string[] | null {
  if (!/^[0-9a-f:.]+$/.test(ip) || ip.split("::").length > 2) return null;
  let tail4: string[] = [];
  const lastColon = ip.lastIndexOf(":");
  if (ip.slice(lastColon + 1).includes(".")) {
    // Embedded IPv4 (::ffff:1.2.3.4): two groups.
    const m = V4.exec(ip.slice(lastColon + 1));
    if (!m) return null;
    const b = m.slice(1).map(Number);
    if (b.some((o) => o > 255)) return null;
    tail4 = [((b[0] << 8) | b[1]).toString(16), ((b[2] << 8) | b[3]).toString(16)];
    ip = ip.slice(0, lastColon + 1) + "0";
  }
  const [head, tail] = ip.split("::");
  const left = head ? head.split(":") : [];
  const right = tail ? tail.split(":") : [];
  if (tail4.length) right.splice(right.length - 1, 1, ...tail4);
  const missing = 8 - left.length - right.length;
  if (tail === undefined ? missing !== 0 : missing < 1) return null;
  const groups = [...left, ...Array(Math.max(missing, 0)).fill("0"), ...right];
  if (groups.some((g) => !/^[0-9a-f]{1,4}$/.test(g))) return null;
  return groups.map((g) => parseInt(g, 16).toString(16));
}
function network(raw: string): string {
  const ip = raw.trim().toLowerCase();
  const v4 = v4Net(ip);
  if (v4) return v4;
  const g = v6Groups(ip);
  if (!g) return `ip:${ip}`;
  // IPv4-mapped (::ffff:a.b.c.d) and IPv4-compatible addresses are IPv4 hosts.
  if (g.slice(0, 5).every((x) => x === "0") && (g[5] === "ffff" || g[5] === "0")) {
    const n = (parseInt(g[6], 16) << 16) | parseInt(g[7], 16);
    return v4Net([(n >>> 24) & 255, (n >>> 16) & 255, (n >>> 8) & 255, n & 255].join("."))!;
  }
  // A /48: homes usually get a /56 or more, so a /64 let one home count as many networks.
  return g.slice(0, 3).join(":") + "::/48";
}

// Sending an email takes longer than finding the address taken: answer no sooner than this
// (plus a little noise), so the time it takes says nothing either.
const MIN_MS = 2500;
async function settle(started: number) {
  const wait = MIN_MS + Math.random() * 500 - (Date.now() - started);
  if (wait > 0) await new Promise((r) => setTimeout(r, wait));
}

// The account's web page (ADR 0007) calls this from the browser: its preflight is answered and
// every reply says which page may read it. Only those origins, never a wildcard; the local one
// is the web page's dev server. Non-browser callers (the apps) ignore these headers.
const ORIGINS = new Set(["https://app.tutio.online", "http://localhost:5173"]);
function cors(req: Request): Record<string, string> {
  const origin = req.headers.get("Origin") ?? "";
  return {
    "Access-Control-Allow-Origin": ORIGINS.has(origin) ? origin : "https://app.tutio.online",
    "Access-Control-Allow-Methods": "POST, OPTIONS",
    "Access-Control-Allow-Headers": "authorization, apikey, content-type, x-client-info",
    "Access-Control-Max-Age": "86400",
    Vary: "Origin",
  };
}

function reply(status: number, body: Record<string, unknown>) {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json" },
  });
}

// How fresh the session and the confirmation must be for `finish`: it follows the code at once.
const FINISH_WINDOW_S = 600;

/** Seconds since the token was issued (getUser has already checked it is genuine). */
function tokenAge(accessToken: string): number {
  try {
    const payload = JSON.parse(atob(accessToken.split(".")[1].replace(/-/g, "+").replace(/_/g, "/")));
    return Date.now() / 1000 - Number(payload.iat);
  } catch {
    return Infinity;
  }
}

/**
 * Sets the first password of an account that has just typed its code. Only while the account
 * is still finishing its sign-up (the flag goes away whenever a password is set, by a trigger;
 * see the 20261216010000 migration), with a session from the last few minutes, for an address
 * confirmed in that time. Anything else changes passwords the normal, notified way.
 */
async function finish(accessToken: string, password: string) {
  const { data, error } = await admin.auth.getUser(accessToken);
  const user = data?.user;
  // Only a session GoTrue refuses is "invalid". Anything else (GoTrue down, a network error)
  // is "try again": the code is spent by now, and the app answers a refusal by giving up,
  // which would leave the account with no password.
  const status = (error as { status?: number } | null)?.status ?? 0;
  if (error && !(status >= 400 && status < 500)) return reply(503, { code: "sync_auth_failed" });
  if (error || !user) return reply(401, { code: "sync_code_invalid" });
  const confirmedAgo = (Date.now() - Date.parse(user.email_confirmed_at ?? "")) / 1000;
  const fresh = tokenAge(accessToken) < FINISH_WINDOW_S && confirmedAgo < FINISH_WINDOW_S + 300;
  if (user.app_metadata?.signup_pending !== true || !fresh) return reply(409, { code: "signup_done" });
  const { error: updateError } = await admin.auth.admin.updateUserById(user.id, {
    password,
    app_metadata: { signup_pending: false },
  });
  if (updateError) return reply(400, { code: "signup_failed" });
  return reply(200, { ok: true });
}

Deno.serve(async (req) => {
  if (req.method === "OPTIONS") return new Response(null, { status: 204, headers: cors(req) });
  let res: Response;
  try {
    res = await handle(req);
  } catch (e) {
    console.error("tutio-signup unexpected error:", e);
    res = reply(503, { code: "signup_failed" });
  }
  for (const [k, v] of Object.entries(cors(req))) res.headers.set(k, v);
  return res;
});

async function handle(req: Request): Promise<Response> {
  if (req.method !== "POST") return reply(405, { code: "method_not_allowed" });
  let email = "";
  let password = "";
  let locale = "en";
  let action = "";
  let accessToken = "";
  try {
    const body = await req.json();
    action = String(body.action ?? "");
    accessToken = String(body.access_token ?? "");
    email = String(body.email ?? "").trim().toLowerCase();
    password = String(body.password ?? "");
    if (LOCALES.has(String(body.locale))) locale = String(body.locale);
  } catch {
    return reply(400, { code: "bad_request" });
  }
  // GoTrue refuses passwords over 72 bytes (bcrypt's limit), but only once the code has been
  // used up and the address confirmed, which stranded the new account. Checked here, before any
  // email. `weak_password` because every installed app explains it.
  const bytes = new TextEncoder().encode(password).length;
  if (password.length < 8 || bytes > 72) return reply(400, { code: "weak_password" });
  if (action === "finish") return finish(accessToken, password);
  // Length first: the pattern is slow on long, odd input, and this runs before the throttle.
  if (email.length > 254 || !EMAIL.test(email)) return reply(400, { code: "invalid_email" });

  // Throttle per client address and per day (see tutio_signup_allowed in the migrations). A
  // resend for an address asked for in the last hour counts once (20261219000000); the older
  // two-argument form answers until that migration is in.
  const ip = clientIp(req);
  let limit = await admin.rpc("tutio_signup_allowed", { p_ip: ip, p_net: network(ip), p_email: email });
  if (limit.error?.code === "PGRST202") {
    limit = await admin.rpc("tutio_signup_allowed", { p_ip: ip, p_net: network(ip) });
  }
  if (limit.error) return reply(503, { code: "signup_failed" });
  if (!limit.data) return reply(429, { code: "too_many_signups" });

  // From here on the answer never depends on whether the address has an account, timing
  // included.
  const started = Date.now();
  const { data: invited, error } = await admin.auth.admin.inviteUserByEmail(email, { data: { locale } });
  if (error) {
    const code = (error as { code?: string }).code;
    // A confirmed account: no email, and the same answer as a new one. (An address still
    // finishing its sign-up is invited again, with a new code, so it never lands here.)
    // Older GoTrue versions only say it in the message.
    if (code === "email_exists" || (!code && /already been registered/i.test(error.message))) {
      await settle(started);
      return reply(200, { ok: true, confirm: true });
    }
    console.error("invite failed:", code, error.message);
    await settle(started);
    // The project's hourly email allowance is used up: nothing was sent (GoTrue rolls the
    // invite back), and the app says to wait. Saying "code sent" here left people waiting for
    // an email that never came.
    if (code === "over_email_send_rate_limit") return reply(429, { code });
    return reply(503, { code: "signup_failed" });
  }
  // Without the flag `finish` can't set the password and the account would be stranded.
  const { error: flagError } = invited?.user
    ? await admin.auth.admin.updateUserById(invited.user.id, { app_metadata: { signup_pending: true } })
    : { error: new Error("invite returned no user") };
  if (flagError) {
    console.error("could not mark the sign-up as pending:", flagError.message);
    await settle(started);
    return reply(503, { code: "signup_failed" });
  }
  await settle(started);
  return reply(200, { ok: true, confirm: true });
}
