// Builds app.tutio.online (ADR 0007) into site/app/dist: the account page, its own headers
// (a strict CSP naming only the sync server, noindex) and a robots.txt that lets it be read.
//
// The sync server is the one the apps embed, from the same variables CI builds them with:
//   TUTIO_SUPABASE_URL=https://<ref>.supabase.co TUTIO_SUPABASE_KEY=<publishable key> node site/app/build.mjs
// The key is public by design (it only names the project; row security guards the data), but
// it is kept out of the repository like the apps' copy. Deploy: docs/releasing.md.
//
// With --web, the host also serves Tutio in the browser (apps/web/build.mjs, built first with the
// same variables) at "/", under a CSP of its own; the account page keeps its strict one.
import { createHash } from "node:crypto";
import { cpSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { addresses, stampWorker } from "../../apps/web/build.mjs";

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

/** The account page's CSP: only `origin` to talk to, nothing from elsewhere. */
export function accountCsp(origin) {
  return [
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
}

/**
 * Tutio in the browser's CSP. Add-ons and their images live at any https address, so those stay
 * open; scripts are this host's and the page's own inline start (`scripts`: its sha256 hashes),
 * plus compiling the core's wasm. Styles allow inline: Svelte sets style attributes. Trailers
 * play in YouTube's privacy-enhanced player.
 */
export function webCsp(origin, scripts) {
  return [
    "default-src 'self'",
    `script-src 'self' 'wasm-unsafe-eval' ${scripts.map((h) => `'${h}'`).join(" ")}`.trim(),
    `connect-src 'self' https: ${origin}`,
    "img-src 'self' data: blob: https:",
    "style-src 'self' 'unsafe-inline'",
    "font-src 'self'",
    "worker-src 'self'",
    "frame-src https://www.youtube-nocookie.com",
    "media-src 'self' blob: https:",
    "object-src 'none'",
    "form-action 'self'",
    "frame-ancestors 'none'",
    "base-uri 'self'",
  ].join("; ");
}

/** The sha256 hashes (CSP form) of the inline scripts in `html`. */
export function inlineScripts(html) {
  return [...html.matchAll(/<script>([\s\S]*?)<\/script>/g)].map(
    (m) => `sha256-${createHash("sha256").update(m[1], "utf8").digest("base64")}`,
  );
}

/** The web app's page goes as it was built (`no-transform`): Cloudflare would put its analytics
 * script in, which the CSP blocks. */
const WEB_CACHING = `
/_app/immutable/*
  Cache-Control: public, max-age=31536000, immutable

/
  Cache-Control: public, max-age=0, must-revalidate, no-transform
`;

/**
 * The headers of every answer, kept out of search. Alone, the account page's strict CSP covers
 * the host; with the browser app (`web`: its inline scripts' hashes) the app's covers it and
 * the account page's addresses swap it for the strict one (`!` drops the header the "/*" rule
 * set: Cloudflare would otherwise join both).
 */
export function headers(origin, web = null) {
  const csp = web ? webCsp(origin, web) : accountCsp(origin);
  const account = web
    ? `
/account*
  ! Content-Security-Policy
  Content-Security-Policy: ${accountCsp(origin)}
`
    : "";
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
${web ? WEB_CACHING : ""}${account}`;
}

/**
 * Writes the app host's files for the sync server at `url` with public key `key` into `out`;
 * with `web` (apps/web/dist), Tutio in the browser too.
 */
export function buildApp({ url, key, out = join(root, "dist"), web = null }) {
  const origin = syncOrigin(url);
  if (!/^[A-Za-z0-9._-]{20,}$/.test(key ?? "")) throw new Error("TUTIO_SUPABASE_KEY is missing or not a key");
  rmSync(out, { recursive: true, force: true });
  mkdirSync(out, { recursive: true });
  let scripts = null;
  if (web) {
    if (!existsSync(join(web, "index.html"))) throw new Error(`${web} has no build: run node apps/web/build.mjs first`);
    cpSync(web, out, { recursive: true });
    scripts = inlineScripts(readFileSync(join(web, "index.html"), "utf8"));
  }
  const html = readFileSync(join(root, "src/account.html"), "utf8")
    .replace("{{SYNC_URL}}", esc(origin))
    .replace("{{SYNC_KEY}}", esc(key));
  writeFileSync(join(out, "account.html"), html);
  for (const f of ["ui.mjs", "dom.mjs", "view.mjs", "account.mjs", "strings.mjs", "account.css"]) cpSync(join(root, "src", f), join(out, f));
  cpSync(join(site, "public/favicon.png"), join(out, "favicon.png"));
  cpSync(join(site, "public/img/mark-dark.png"), join(out, "mark-dark.png"));
  cpSync(join(site, "public/fonts"), join(out, "fonts"), { recursive: true });
  writeFileSync(join(out, "_headers"), headers(origin, scripts));
  // Again, over the files as they are served here (the icon is the site's) and their headers.
  if (web) stampWorker(out, addresses(web), headers(origin, scripts));
  // Without the browser app the account page is the host's only page.
  if (!web) writeFileSync(join(out, "_redirects"), "/ /account 302\n");
  // The noindex header is what keeps the host out of search, and a crawler told not to ask never
  // reads it: the address, linked from the site, could still be listed. Without this file the
  // app's page would answer for it.
  writeFileSync(join(out, "robots.txt"), "User-agent: *\nAllow: /\n");
  return out;
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  const { TUTIO_SUPABASE_URL: url, TUTIO_SUPABASE_KEY: key } = process.env;
  if (!url || !key) {
    console.error("Set TUTIO_SUPABASE_URL and TUTIO_SUPABASE_KEY (the sync server the apps embed).");
    process.exit(1);
  }
  const web = process.argv.includes("--web") ? join(root, "../../apps/web/dist") : null;
  console.log(`${buildApp({ url, key, web })} ready for ${syncOrigin(url)}${web ? ", with Tutio in the browser" : ""}`);
}
