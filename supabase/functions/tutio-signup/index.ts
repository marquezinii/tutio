// Creates a Tutio account with the address already confirmed, so sign-up works without
// an email provider (Supabase's built-in mailer only reaches the project's own team).
// The app then signs in with the normal password grant.
//
// Trade-off: without email confirmation an address can be registered by someone who doesn't
// own it. Once the project has a real SMTP provider, switch the app to the standard
// `auth/v1/signup` flow with confirmation and retire this function.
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

// The network an address belongs to: IPv4 /24, IPv6 /64. Limits per network stop one host
// with many addresses from using up the day's sign-ups for everyone.
function network(ip: string): string {
  if (ip.includes(".") && !ip.includes(":")) return ip.split(".").slice(0, 3).join(".") + ".0/24";
  if (ip.includes(":")) {
    const [head, tail = ""] = ip.split("::");
    const left = head ? head.split(":") : [];
    const right = tail ? tail.split(":") : [];
    const groups = ip.includes("::") ? [...left, ...Array(8 - left.length - right.length).fill("0"), ...right] : left;
    return groups.slice(0, 4).join(":") + "::/64";
  }
  return ip;
}

function reply(status: number, body: Record<string, unknown>) {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json" },
  });
}

Deno.serve(async (req) => {
  if (req.method !== "POST") return reply(405, { code: "method_not_allowed" });
  let email = "";
  let password = "";
  let locale = "en";
  try {
    const body = await req.json();
    email = String(body.email ?? "").trim().toLowerCase();
    password = String(body.password ?? "");
    if (LOCALES.has(String(body.locale))) locale = String(body.locale);
  } catch {
    return reply(400, { code: "bad_request" });
  }
  if (!EMAIL.test(email) || email.length > 254) return reply(400, { code: "invalid_email" });
  if (password.length < 8 || password.length > 128) return reply(400, { code: "weak_password" });

  // Throttle per client address and per day (see tutio_signup_allowed in the migration).
  const ip = clientIp(req);
  const { data: allowed, error: limitError } = await admin.rpc("tutio_signup_allowed", { p_ip: ip, p_net: network(ip) });
  if (limitError) return reply(503, { code: "signup_failed" });
  if (!allowed) return reply(429, { code: "too_many_signups" });

  const { error } = await admin.auth.admin.createUser({
    email,
    password,
    email_confirm: true,
    user_metadata: { locale },
  });
  if (error) {
    const taken = /already|exists|registered/i.test(error.message);
    return reply(taken ? 409 : 400, { code: taken ? "email_exists" : "signup_failed" });
  }
  return reply(200, { ok: true });
});
