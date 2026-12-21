// Characterization tests for the tutio.online Worker (site/worker.js): the download redirects,
// the updater feeds it relays, and what it caches. GitHub and the Cloudflare cache are faked.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { afterEach, beforeEach, test } from "node:test";

const { default: worker, accountRedirect } = await import("../site/worker.js");

const LATEST = "https://github.com/marquezinii/tutio/releases/latest/download/";
const RELEASES = "https://github.com/marquezinii/tutio/releases/latest";
const OURS = "https://github.com/marquezinii/tutio/releases/download/";

const realFetch = globalThis.fetch;
let upstream; // name -> () => Response | throws
let fetched; // [url, init]
let cache; // key url -> Response
let waited; // promises handed to ctx.waitUntil

beforeEach(() => {
  upstream = {};
  fetched = [];
  cache = new Map();
  waited = [];
  globalThis.fetch = async (url, init) => {
    fetched.push([url, init]);
    const name = url.slice(LATEST.length);
    if (!upstream[name]) return new Response("Not Found", { status: 404 });
    return upstream[name]();
  };
  globalThis.caches = {
    default: {
      match: async (req) => cache.get(req.url)?.clone(),
      put: async (req, res) => {
        cache.set(req.url, res);
      },
    },
  };
});

afterEach(() => {
  globalThis.fetch = realFetch;
  delete globalThis.caches;
});

const env = { ASSETS: { fetch: async (req) => new Response(`asset ${new URL(req.url).pathname}`) } };

/** The Worker's answer for `path`, once what it left running (ctx.waitUntil) has finished. */
async function getWith(path, withEnv, init) {
  const ctx = { waitUntil: (p) => waited.push(p) };
  const res = await worker.fetch(new Request(`https://tutio.online${path}`, init), withEnv, ctx);
  await Promise.all(waited);
  return res;
}
const get = (path) => getWith(path, env);

const json = (value) => () =>
  new Response(JSON.stringify(value), { headers: { "Content-Type": "application/json" } });

const desktopFeed = (url) => ({
  version: "1.2.2026",
  platforms: { "windows-x86_64": { url }, "windows-x86_64-nsis": { url } },
});

test("the_windows_feed_is_relayed_with_cors_and_cached_for_five_minutes", async () => {
  upstream["latest.json"] = json(desktopFeed(`${OURS}v1/Tutio.exe`));
  const res = await get("/latest.json");
  assert.equal(res.status, 200);
  assert.equal(res.headers.get("Access-Control-Allow-Origin"), "*");
  assert.equal(res.headers.get("Content-Type"), "application/json");
  assert.equal(res.headers.get("Cache-Control"), "public, max-age=300");
  assert.equal((await res.json()).version, "1.2.2026");
  // Asked from GitHub's "latest" release, with only good answers kept by Cloudflare's own cache.
  assert.equal(fetched[0][0], `${LATEST}latest.json`);
  assert.deepEqual(fetched[0][1].cf, { cacheTtlByStatus: { "200-299": 300, "300-599": 0 } });
  assert.ok(cache.has("https://tutio.online/__feed/latest.json"));
  // The next request is answered from the cache.
  const again = await get("/latest.json");
  assert.equal((await again.json()).version, "1.2.2026");
  assert.equal(fetched.length, 1);
});

test("the_android_feed_has_its_own_route_and_cache_entry", async () => {
  upstream["latest-android.json"] = json({ version: "1.3.2026", url: `${OURS}v1/Tutio.apk` });
  const res = await get("/latest-android.json");
  assert.equal(res.status, 200);
  assert.equal((await res.json()).version, "1.3.2026");
  assert.ok(cache.has("https://tutio.online/__feed/latest-android.json"));
  assert.ok(!cache.has("https://tutio.online/__feed/latest.json"));
});

test("a_missing_broken_or_unreachable_feed_is_a_502_and_is_not_cached", async () => {
  // 404 while a release is being published.
  assert.equal((await get("/latest.json")).status, 502);
  upstream["latest.json"] = () => new Response("oops", { status: 503 });
  assert.equal((await get("/latest.json")).status, 502);
  // An error page that happens to be JSON is still not a feed.
  upstream["latest.json"] = () => new Response('{"message":"Not Found"}', { status: 404 });
  assert.equal((await get("/latest.json")).status, 502);
  // A half-written or HTML answer is not a feed.
  upstream["latest.json"] = () => new Response("<html>rate limited</html>", { status: 200 });
  assert.equal((await get("/latest.json")).status, 502);
  upstream["latest.json"] = () => {
    throw new TypeError("network down");
  };
  const res = await get("/latest.json");
  assert.equal(res.status, 502);
  assert.equal(await res.text(), "Feed unavailable");
  assert.equal(cache.size, 0);
  // Once GitHub answers again, the feed is served right away (nothing bad stuck).
  upstream["latest.json"] = json(desktopFeed(`${OURS}v1/Tutio.exe`));
  assert.equal((await get("/latest.json")).status, 200);
});

test("download_redirects_to_the_newest_windows_installer", async () => {
  upstream["latest.json"] = json(desktopFeed(`${OURS}v1.2.2026/Tutio_setup.exe`));
  for (const path of ["/download", "/download/", "/download//"]) {
    const res = await get(path);
    assert.equal(res.status, 302, path);
    assert.equal(res.headers.get("Location"), `${OURS}v1.2.2026/Tutio_setup.exe`, path);
  }
});

test("download_android_redirects_to_the_newest_apk", async () => {
  upstream["latest-android.json"] = json({ url: `${OURS}v1.3.2026/Tutio.apk` });
  const res = await get("/download/android/");
  assert.equal(res.status, 302);
  assert.equal(res.headers.get("Location"), `${OURS}v1.3.2026/Tutio.apk`);
});

test("downloads_only_ever_redirect_to_this_projects_release_files", async () => {
  upstream["latest.json"] = json(desktopFeed("https://evil.example/Tutio.exe"));
  upstream["latest-android.json"] = json({ url: "https://github.com/someone/else/releases/download/v1/x.apk" });
  assert.equal((await get("/download")).headers.get("Location"), RELEASES);
  assert.equal((await get("/download/android")).headers.get("Location"), RELEASES);
});

test("downloads_fall_back_to_the_releases_page", async () => {
  // No feed at all.
  let res = await get("/download");
  assert.equal(res.status, 302);
  assert.equal(res.headers.get("Location"), RELEASES);
  // A feed without the installer, or with a URL that isn't a string.
  upstream["latest.json"] = json({ version: "1", platforms: {} });
  assert.equal((await get("/download")).headers.get("Location"), RELEASES);
  upstream["latest-android.json"] = json({ url: "not a url" });
  assert.equal((await get("/download/android")).headers.get("Location"), RELEASES);
  cache.clear();
  upstream["latest-android.json"] = json({ url: 42 });
  assert.equal((await get("/download/android")).headers.get("Location"), RELEASES);
});

test("every_other_path_is_a_static_page", async () => {
  for (const path of ["/", "/privacy", "/download/windows", "/latest.json.bak"]) {
    const res = await get(path);
    assert.equal(await res.text(), `asset ${path}`, path);
  }
  assert.equal(fetched.length, 0, "GitHub is never asked for a static page");
});

// Was a bug (docs/characterization-2026-12.md): the prefix was checked on the raw string, and
// the redirect normalizes dot segments, so they led to another repository's release files.
test("a_feed_url_cannot_climb_out_of_this_projects_releases", async () => {
  for (const url of [
    `${OURS}../../../../other/repo/releases/download/v1/x.exe`,
    `${OURS}%2e%2e/%2e%2e/%2e%2e/%2e%2e/other/repo/releases/download/v1/x.exe`,
    `${OURS}v1/..%2F..%2F..%2F..%2Fother/x.exe`,
  ]) {
    upstream["latest.json"] = json(desktopFeed(url));
    cache.clear();
    const location = (await get("/download")).headers.get("Location");
    assert.ok(location === RELEASES || location.startsWith(OURS), `${url} -> ${location}`);
    assert.ok(!new URL(location).pathname.includes("/other/"), `${url} -> ${location}`);
  }
});

test("a_release_file_url_with_a_query_still_redirects", async () => {
  upstream["latest.json"] = json(desktopFeed(`${OURS}v1.2.2026/Tutio_setup.exe?x=1`));
  assert.equal((await get("/download")).headers.get("Location"), `${OURS}v1.2.2026/Tutio_setup.exe?x=1`);
});

// Phase 4 (P-3): how many installed apps ask for updates each day, by platform. Nothing that
// tells one device or person from another is written.
function counting(throws = false) {
  const points = [];
  return {
    points,
    env: {
      ...env,
      FEEDS: {
        writeDataPoint: (p) => {
          if (throws) throw new Error("analytics down");
          points.push(p);
        },
      },
    },
  };
}

test("feed requests are counted by platform", async () => {
  upstream["latest.json"] = json(desktopFeed(`${OURS}v1/Tutio.exe`));
  upstream["latest-android.json"] = json({ version: "1.3.2026", url: `${OURS}v1/Tutio.apk` });
  const { points, env: e } = counting();
  assert.equal((await getWith("/latest.json", e)).status, 200);
  assert.equal((await getWith("/latest-android.json", e)).status, 200);
  assert.deepEqual(points, [
    { blobs: ["windows"], indexes: ["windows"] },
    { blobs: ["android"], indexes: ["android"] },
  ]);
});

test("points carry nothing that identifies a device", async () => {
  upstream["latest.json"] = json(desktopFeed(`${OURS}v1/Tutio.exe`));
  const { points, env: e } = counting();
  const headers = { "CF-Connecting-IP": "203.0.113.9", "User-Agent": "Tutio/1.2 (Windows NT 10.0)" };
  await getWith("/latest.json", e, { headers, cf: { country: "BR" } });
  assert.deepEqual(points, [{ blobs: ["windows"], indexes: ["windows"] }]);
});

test("downloads, pages and failed feeds are not counted", async () => {
  upstream["latest.json"] = json(desktopFeed(`${OURS}v1/Tutio.exe`));
  const { points, env: e } = counting();
  await getWith("/download", e);
  await getWith("/", e);
  await getWith("/privacidade", e);
  assert.equal((await getWith("/latest-android.json", e)).status, 502); // GitHub had no feed
  assert.deepEqual(points, []);
});

test("feed works without the analytics binding", async () => {
  upstream["latest.json"] = json(desktopFeed(`${OURS}v1/Tutio.exe`));
  const res = await getWith("/latest.json", env);
  assert.equal(res.status, 200);
  assert.equal((await res.json()).version, "1.2.2026");
});

test("a failing data point never breaks the feed", async () => {
  upstream["latest.json"] = json(desktopFeed(`${OURS}v1/Tutio.exe`));
  const res = await getWith("/latest.json", counting(true).env);
  assert.equal(res.status, 200);
  assert.equal((await res.json()).version, "1.2.2026");
});

// The site's own page asks for the feed to show the current version: a visit is not an install.
test("the site's own version lookup is not counted", async () => {
  upstream["latest.json"] = json(desktopFeed(`${OURS}v1/Tutio.exe`));
  const { points, env: e } = counting();
  const res = await getWith("/latest.json?site", e);
  assert.equal(res.status, 200);
  assert.equal((await res.json()).version, "1.2.2026");
  assert.deepEqual(points, []);
});

test("the home page asks for the feed as the site, not as an app", () => {
  const build = readFileSync(new URL("../site/build.mjs", import.meta.url), "utf8");
  assert.match(build, /fetch\("\/latest\.json\?site"\)/);
  assert.doesNotMatch(build, /fetch\("\/latest\.json"\)/);
});

// Request headers (with the client's IP) would otherwise sit in Workers Logs for days,
// which the privacy policy says is not kept.
test("workers logs keep no invocation logs", () => {
  const text = readFileSync(new URL("../site/wrangler.jsonc", import.meta.url), "utf8");
  const config = JSON.parse(text.replace(/^\s*\/\/.*$/gm, ""));
  assert.equal(config.observability?.logs?.invocation_logs, false);
});

// The apps open tutio.online/account; the page itself lives on the app host (ADR 0007).
const PAGE = "https://app.tutio.online/account";

test("the account paths redirect to the app host keeping the language", async () => {
  const cases = [
    ["/conta", undefined, "pt-BR"],
    ["/conta/", "en-US,en;q=0.9", "pt-BR"],
    ["/en/account", "pt-BR", "en"],
    ["/en/account/", undefined, "en"],
    ["/account", "en-GB,en;q=0.9", "en"],
    ["/account/", "pt-BR,pt;q=0.9,en;q=0.8", "pt-BR"],
    ["/account", "fr-FR,fr;q=0.9,en;q=0.5,pt;q=0.4", "en"],
    ["/account", "de-DE, pt;q=0.7, en;q=0.6", "pt-BR"],
    ["/account", "en;q=0, pt;q=0.1", "pt-BR"],
    ["/account", "fr", "pt-BR"],
    ["/account", undefined, "pt-BR"],
  ];
  for (const [path, lang, want] of cases) {
    const headers = lang ? { "Accept-Language": lang } : {};
    const res = await getWith(path, env, { headers });
    assert.equal(res.status, 302, path);
    assert.equal(res.headers.get("Location"), `${PAGE}?lang=${want}`, `${path} ${lang}`);
    // Chosen per visitor: no cache keeps one person's language for the next.
    assert.equal(res.headers.get("Cache-Control"), "no-store");
    assert.equal(res.headers.get("Vary"), "Accept-Language");
  }
  assert.equal(fetched.length, 0, "GitHub is never asked");
});

test("only the account paths redirect", () => {
  for (const path of ["/accounts", "/en/conta", "/account/x", "/", "/en/"]) {
    assert.equal(accountRedirect(path, "en"), null, path);
  }
});

test("the worker runs first on every account path, or the 404 page would answer", () => {
  const text = readFileSync(new URL("../site/wrangler.jsonc", import.meta.url), "utf8");
  const config = JSON.parse(text.replace(/^\s*\/\/.*$/gm, ""));
  for (const p of ["/account", "/conta", "/en/account"]) {
    for (const path of [p, `${p}/`]) {
      assert.ok(config.assets.run_worker_first.includes(path), path);
      assert.ok(accountRedirect(path.replace(/\/$/, ""), "") !== null, path);
    }
  }
});

// ---- Trakt's token exchange (worker.js traktToken) -------------------------------------------

const traktEnv = { ...env, TRAKT_CLIENT_ID: "fake-client-id", TRAKT_CLIENT_SECRET: "fake-client-secret" };

/** POST `body` to the token endpoint; Trakt answers with `answer` (a Response), seen in `fetched`. */
async function token(body, { withEnv = traktEnv, answer = () => new Response(null, { status: 400 }), headers = {}, method = "POST" } = {}) {
  globalThis.fetch = async (url, init) => {
    fetched.push([url, init]);
    return answer();
  };
  const init = { method, headers: { "Content-Type": "application/json", ...headers } };
  if (method === "POST") init.body = typeof body === "string" ? body : JSON.stringify(body);
  return getWith("/api/trakt/token", withEnv, init);
}

test("a device code is exchanged with the secret added, and Trakt's answer comes back as it was", async () => {
  // Not typed yet: Trakt's empty 400 goes back unchanged (the app reads it as "pending").
  let res = await token({ code: "fakedevicecode123" });
  assert.equal(res.status, 400);
  assert.equal(await res.text(), "");
  const [url, init] = fetched[0];
  assert.equal(url, "https://api.trakt.tv/oauth/device/token");
  assert.deepEqual(JSON.parse(init.body), {
    code: "fakedevicecode123",
    client_id: "fake-client-id",
    client_secret: "fake-client-secret",
  });
  assert.equal(init.headers["trakt-api-key"], "fake-client-id");
  assert.equal(init.headers["trakt-api-version"], "2");
  assert.ok(init.headers["User-Agent"]);
  // Approved: the tokens, never cached.
  const tokens = { access_token: "fake-access", refresh_token: "fake-refresh", expires_in: 604800, created_at: 1 };
  res = await token({ code: "fakedevicecode123" }, { answer: () => Response.json(tokens) });
  assert.equal(res.status, 200);
  assert.deepEqual(await res.json(), tokens);
  assert.equal(res.headers.get("Cache-Control"), "no-store");
  // Denied, expired, too fast: Trakt's own statuses.
  for (const status of [418, 410, 429]) {
    res = await token({ code: "fakedevicecode123" }, { answer: () => new Response(null, { status }) });
    assert.equal(res.status, status);
  }
});

test("a refresh token is renewed as Trakt's refresh grant", async () => {
  const res = await token({ refresh_token: "fake-refresh-token" }, { answer: () => Response.json({ access_token: "fake-new" }) });
  assert.equal(res.status, 200);
  const [url, init] = fetched[0];
  assert.equal(url, "https://api.trakt.tv/oauth/token");
  assert.deepEqual(JSON.parse(init.body), {
    refresh_token: "fake-refresh-token",
    client_id: "fake-client-id",
    client_secret: "fake-client-secret",
    redirect_uri: "urn:ietf:wg:oauth:2.0:oob",
    grant_type: "refresh_token",
  });
});

test("only a code or a refresh token goes through, never as a 400 the app would take for pending", async () => {
  const bad = [
    "not json",
    [],
    null,
    {},
    { code: 5 },
    { code: "" },
    { code: "a b" },
    { code: "abc", client_secret: "mine" },
    { refresh_token: "x", grant_type: "password" },
    { username: "a", password: "b" },
  ];
  for (const body of bad) {
    const res = await token(body);
    assert.equal(res.status, 422, JSON.stringify(body));
    assert.equal((await res.json()).error, "invalid_request");
  }
  const big = await token({ code: "a".repeat(2000) });
  assert.equal(big.status, 413);
  assert.equal(fetched.length, 0, "Trakt is never asked");
  // Only POST (and the web version's preflight).
  const get = await token(null, { method: "GET" });
  assert.equal(get.status, 405);
});

test("without its secret the endpoint says so instead of failing at Trakt", async () => {
  for (const withEnv of [env, { ...env, TRAKT_CLIENT_ID: "fake-client-id" }, { ...env, TRAKT_CLIENT_SECRET: "fake" }]) {
    const res = await token({ code: "abc" }, { withEnv });
    assert.equal(res.status, 503);
    assert.equal((await res.json()).error, "trakt_unavailable");
  }
  assert.equal(fetched.length, 0);
});

test("Trakt out of reach is a 502, not a pending code", async () => {
  const res = await token({ code: "abc" }, {
    answer: () => {
      throw new TypeError("network down");
    },
  });
  assert.equal(res.status, 502);
});

test("only the web version's own host may call it from a page", async () => {
  const fromApp = await token({ code: "abc" }, { headers: { Origin: "https://app.tutio.online" } });
  assert.equal(fromApp.headers.get("Access-Control-Allow-Origin"), "https://app.tutio.online");
  const preflight = await token(null, { method: "OPTIONS", headers: { Origin: "https://app.tutio.online" } });
  assert.equal(preflight.status, 204);
  assert.equal(preflight.headers.get("Access-Control-Allow-Methods"), "POST");
  // The apps send no Origin: no CORS header needed.
  const native = await token({ code: "abc" });
  assert.equal(native.headers.get("Access-Control-Allow-Origin"), null);
  for (const origin of ["https://evil.example", "https://tutio.online", "null"]) {
    const res = await token({ code: "abc" }, { headers: { Origin: origin } });
    assert.equal(res.status, 403, origin);
    assert.equal(res.headers.get("Access-Control-Allow-Origin"), null, origin);
  }
  const before = fetched.length;
  const other = await token(null, { method: "OPTIONS", headers: { Origin: "https://evil.example" } });
  assert.equal(other.status, 403);
  assert.equal(fetched.length, before);
});

test("the worker runs first on the token endpoint, and its client id is a plain var", () => {
  const text = readFileSync(new URL("../site/wrangler.jsonc", import.meta.url), "utf8");
  const config = JSON.parse(text.replace(/^\s*\/\/.*$/gm, ""));
  assert.ok(config.assets.run_worker_first.includes("/api/trakt/token"));
  assert.ok("TRAKT_CLIENT_ID" in config.vars);
  // The secret is never in the file: it is a Worker secret.
  assert.ok(!("TRAKT_CLIENT_SECRET" in config.vars));
  assert.doesNotMatch(text, /TRAKT_CLIENT_SECRET"\s*:/);
});
