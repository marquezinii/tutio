// Builds app.tutio.online (ADR 0007) into site/app/dist: the account page, its own headers
// (a strict CSP naming only the sync server, noindex) and a robots.txt that disallows all.
//
// The sync server is the one the apps embed, from the same variables CI builds them with:
//   TUTIO_SUPABASE_URL=https://<ref>.supabase.co TUTIO_SUPABASE_KEY=<publishable key> node site/app/build.mjs
// The key is public by design (it only names the project; row security guards the data), but
// it is kept out of the repository like the apps' copy. Deploy: docs/releasing.md.
import { cpSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = dirname(fileURLToPath(import.meta.url));
const site = join(root, "..");

const esc = (s) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");

/** The sync server's origin, if `url` is one the page may talk to: https, or the local stack. */
export function syncOrigin(url) {
  let u;
  try {
    u = new URL(url);
  } catch {
    throw new Error(`TUTIO_SUPABASE_URL is not an address: ${url}`);
  }
  const local = u.protocol === "http:" && ["127.0.0.1", "localhost"].includes(u.hostname);
  if (u.protocol !== "https:" && !local) throw new Error("TUTIO_SUPABASE_URL must be https (or the local stack)");
  if (u.pathname !== "/" || u.search || u.hash) throw new Error("TUTIO_SUPABASE_URL is the project's address, nothing after it");
  return u.origin;
}

/** The headers of every answer: CSP with only `origin` to talk to, kept out of search. */
export function headers(origin) {
  const csp = [
    "default-src 'self'",
    "script-src 'self'",
    `connect-src 'self' ${origin}`,
    "img-src 'self' data:",
    "style-src 'self'",
    "font-src 'self'",
    "object-src 'none'",
    "form-action 'self'",
    "frame-ancestors 'none'",
    "base-uri 'self'",
  ].join("; ");
  return `/*
  Strict-Transport-Security: max-age=31536000
  X-Content-Type-Options: nosniff
  Referrer-Policy: no-referrer
  Permissions-Policy: camera=(), microphone=(), geolocation=()
  Cross-Origin-Opener-Policy: same-origin
  X-Robots-Tag: noindex, nofollow
  Content-Security-Policy: ${csp}

/*.mjs
  Content-Type: text/javascript; charset=utf-8

/fonts/*
  Cache-Control: public, max-age=31536000, immutable
`;
}

/** Writes the app host's files for the sync server at `url` with public key `key` into `out`. */
export function buildApp({ url, key, out = join(root, "dist") }) {
  const origin = syncOrigin(url);
  if (!/^[A-Za-z0-9._-]{20,}$/.test(key ?? "")) throw new Error("TUTIO_SUPABASE_KEY is missing or not a key");
  rmSync(out, { recursive: true, force: true });
  mkdirSync(out, { recursive: true });
  const html = readFileSync(join(root, "src/account.html"), "utf8")
    .replace("{{SYNC_URL}}", esc(origin))
    .replace("{{SYNC_KEY}}", esc(key));
  writeFileSync(join(out, "account.html"), html);
  for (const f of ["ui.mjs", "account.mjs", "strings.mjs", "account.css"]) cpSync(join(root, "src", f), join(out, f));
  cpSync(join(site, "public/favicon.png"), join(out, "favicon.png"));
  cpSync(join(site, "public/img/mark-dark.png"), join(out, "mark-dark.png"));
  cpSync(join(site, "public/fonts"), join(out, "fonts"), { recursive: true });
  writeFileSync(join(out, "_headers"), headers(origin));
  // The host's only page so far; the browser app will take "/" when it ships.
  writeFileSync(join(out, "_redirects"), "/ /account 302\n");
  writeFileSync(join(out, "robots.txt"), "User-agent: *\nDisallow: /\n");
  return out;
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  const { TUTIO_SUPABASE_URL: url, TUTIO_SUPABASE_KEY: key } = process.env;
  if (!url || !key) {
    console.error("Set TUTIO_SUPABASE_URL and TUTIO_SUPABASE_KEY (the sync server the apps embed).");
    process.exit(1);
  }
  console.log(`${buildApp({ url, key })} ready for ${syncOrigin(url)}`);
}
