// tutio.online: static pages come from ./dist; these routes are live.
//   /download             -> the newest Windows installer (always current, no site redeploy per release)
//   /download/android     -> the newest Android APK
//   /latest.json          -> the Windows updater feed, so installed apps can update through tutio.online
//   /latest-android.json  -> the Android updater feed
//   /account, /conta, /en/account -> the account page on the app host (ADR 0007), in the
//                            visitor's language; the apps link here, so the page can move
//   POST /api/trakt/token -> finishes Trakt's device flow and renews its tokens for the apps,
//                            adding the app's client secret, which no app can hold (see traktToken)
// Feed requests are counted per platform per day (Analytics Engine, `FEEDS`), see count().
// All read the feeds GitHub publishes with every release, cached for five minutes. When GitHub
// can't be reached the downloads fall back to the releases page instead of failing.
const LATEST = "https://github.com/marquezinii/tutio/releases/latest/download/";
const RELEASES = "https://github.com/marquezinii/tutio/releases/latest";
// Downloads only ever redirect to this project's own release files.
const OURS = "https://github.com/marquezinii/tutio/releases/download/";

async function feed(ctx, name = "latest.json") {
  try {
    const cache = caches.default;
    const key = new Request(`https://tutio.online/__feed/${name}`);
    let res = await cache.match(key);
    if (!res) {
      // Only good answers are cached: a 404 or 5xx while a release is being published must
      // not stick for five minutes.
      const upstream = await fetch(LATEST + name, {
        redirect: "follow",
        cf: { cacheTtlByStatus: { "200-299": 300, "300-599": 0 } },
      });
      if (!upstream.ok) return null;
      const text = await upstream.text();
      JSON.parse(text); // a half-written or HTML answer is not a feed
      res = new Response(text, {
        headers: { "Content-Type": "application/json", "Cache-Control": "public, max-age=300" },
      });
      ctx.waitUntil(cache.put(key, res.clone()));
    }
    return res;
  } catch {
    return null;
  }
}

/** Where a feed says its file is, if that is one of this project's release files. */
async function fileUrl(res, pick) {
  try {
    const url = pick(await res.json());
    if (typeof url !== "string") return null;
    // Checked once resolved: the redirect resolves dot segments, which would otherwise lead
    // from this project's release files to another repository's.
    const href = new URL(url).href;
    return href.startsWith(OURS) ? href : null;
  } catch {
    return null;
  }
}

/** The account page. It lives on the app host, never on the site (ADR 0007). */
const ACCOUNT_PAGE = "https://app.tutio.online/account";

/**
 * Where `/account` and its siblings send the visitor, keeping the language: the path's own
 * (`/conta` is Portuguese, `/en/account` English), else the browser's first choice between the
 * two by `Accept-Language` (with its q-values), else Portuguese, the site's own. Null for any
 * other path.
 */
export function accountRedirect(path, acceptLanguage) {
  if (path === "/conta") return `${ACCOUNT_PAGE}?lang=pt-BR`;
  if (path === "/en/account") return `${ACCOUNT_PAGE}?lang=en`;
  if (path !== "/account") return null;
  let best = { lang: "pt-BR", q: -1 };
  for (const part of String(acceptLanguage ?? "").split(",")) {
    const [tag, ...params] = part.trim().toLowerCase().split(";");
    const qParam = params.map((p) => p.trim()).find((p) => p.startsWith("q="));
    const q = qParam ? Number(qParam.slice(2)) : 1;
    if (!Number.isFinite(q) || q <= 0) continue;
    const lang = tag.startsWith("pt") ? "pt-BR" : tag.startsWith("en") ? "en" : null;
    if (lang && q > best.q) best = { lang, q };
  }
  return `${ACCOUNT_PAGE}?lang=${best.lang}`;
}

/**
 * One data point per updater feed served: how many installed apps ask for updates each day,
 * by platform, and nothing else (no address, agent, country or anything that tells one device
 * from another). The binding is optional and a failure here never costs the feed.
 */
function count(env, platform) {
  try {
    env.FEEDS?.writeDataPoint({ blobs: [platform], indexes: [platform] });
  } catch {
    // Counting is a nice-to-have; updates are not.
  }
}

const TRAKT_API = "https://api.trakt.tv";
/** The web version's host (ADR 0007): the only page that may call the token endpoint. */
const APP_ORIGIN = "https://app.tutio.online";
/** A device code or a refresh token in a small JSON object: nothing bigger is read. */
const MAX_TOKEN_BODY = 1024;

/**
 * Trakt's device flow for the apps (the integrations design, decision C-2). The app sends
 * `{ "code": <device code> }` while it waits for the person to type their code, or
 * `{ "refresh_token": … }` to renew; this adds the app's `client_id` (var `TRAKT_CLIENT_ID`) and
 * secret (`TRAKT_CLIENT_SECRET`, a Worker secret) and passes Trakt's answer back as it came
 * (status and body: 400 with no body means "not typed yet"). Anything else is refused with a
 * status Trakt never uses for "pending". Nothing is logged or kept: the answer holds tokens.
 */
export async function traktToken(request, env) {
  const origin = request.headers.get("Origin");
  // The apps call from Rust (no Origin); a page may only from the web version's own host.
  const cors = origin === APP_ORIGIN ? { "Access-Control-Allow-Origin": APP_ORIGIN } : {};
  const headers = { "Content-Type": "application/json", "Cache-Control": "no-store", Vary: "Origin", ...cors };
  const reply = (status, error) => new Response(JSON.stringify({ error }), { status, headers });
  if (origin !== null && origin !== APP_ORIGIN) return reply(403, "origin_not_allowed");
  if (request.method === "OPTIONS") {
    return new Response(null, {
      status: 204,
      headers: {
        ...headers,
        "Access-Control-Allow-Methods": "POST",
        "Access-Control-Allow-Headers": "Content-Type",
        "Access-Control-Max-Age": "86400",
      },
    });
  }
  if (request.method !== "POST") return reply(405, "method_not_allowed");
  const clientId = env.TRAKT_CLIENT_ID?.trim();
  const secret = env.TRAKT_CLIENT_SECRET?.trim();
  if (!clientId || !secret) return reply(503, "trakt_unavailable");
  if (Number(request.headers.get("Content-Length") ?? 0) > MAX_TOKEN_BODY) return reply(413, "too_large");
  const text = await request.text();
  if (text.length > MAX_TOKEN_BODY) return reply(413, "too_large");
  let body;
  try {
    body = JSON.parse(text);
  } catch {
    return reply(422, "invalid_request");
  }
  const fields = body && typeof body === "object" && !Array.isArray(body) ? Object.keys(body) : [];
  const token = /^[A-Za-z0-9._~-]{1,512}$/;
  let url;
  let payload;
  if (fields.length === 1 && typeof body.code === "string" && token.test(body.code)) {
    url = `${TRAKT_API}/oauth/device/token`;
    payload = { code: body.code, client_id: clientId, client_secret: secret };
  } else if (fields.length === 1 && typeof body.refresh_token === "string" && token.test(body.refresh_token)) {
    url = `${TRAKT_API}/oauth/token`;
    payload = {
      refresh_token: body.refresh_token,
      client_id: clientId,
      client_secret: secret,
      redirect_uri: "urn:ietf:wg:oauth:2.0:oob",
      grant_type: "refresh_token",
    };
  } else {
    return reply(422, "invalid_request");
  }
  let upstream;
  try {
    upstream = await fetch(url, {
      method: "POST",
      headers: {
        "Content-Type": "application/json",
        "User-Agent": "tutio.online",
        "trakt-api-version": "2",
        "trakt-api-key": clientId,
      },
      body: JSON.stringify(payload),
    });
  } catch {
    return reply(502, "trakt_unreachable");
  }
  const answer = await upstream.text();
  return new Response(answer.length ? answer : null, { status: upstream.status, headers });
}

export default {
  async fetch(request, env, ctx) {
    const url = new URL(request.url);
    // "/download/" and "/download" are the same page.
    const path = url.pathname.length > 1 ? url.pathname.replace(/\/+$/, "") : url.pathname;
    if (path === "/latest.json" || path === "/latest-android.json") {
      const res = await feed(ctx, path.slice(1));
      if (!res) return new Response("Feed unavailable", { status: 502 });
      // The site's own page asks with "?site" to show the version: a visit, not an install.
      if (!url.search) count(env, path === "/latest-android.json" ? "android" : "windows");
      const out = new Response(res.body, res);
      out.headers.set("Access-Control-Allow-Origin", "*");
      return out;
    }
    if (path === "/api/trakt/token") return traktToken(request, env);
    const account = accountRedirect(path, request.headers.get("Accept-Language"));
    if (account) {
      // Chosen per visitor by language: never kept by a cache.
      return new Response(null, {
        status: 302,
        headers: { Location: account, "Cache-Control": "no-store", Vary: "Accept-Language" },
      });
    }
    if (path === "/download" || path === "/download/android") {
      const android = path === "/download/android";
      const res = await feed(ctx, android ? "latest-android.json" : "latest.json");
      const target = res
        ? await fileUrl(res, (f) => (android ? f.url : f.platforms?.["windows-x86_64-nsis"]?.url))
        : null;
      return Response.redirect(target ?? RELEASES, 302);
    }
    return env.ASSETS.fetch(request);
  },
};
