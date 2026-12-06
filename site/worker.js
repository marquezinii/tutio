// tutio.tv: static pages come from ./dist; two routes are live.
//   /download     -> the newest Windows installer (always current, no site redeploy per release)
//   /latest.json  -> the updater feed, so installed apps can update through tutio.tv
// Both read the feed GitHub publishes with every release, cached for five minutes.
const FEED = "https://github.com/marquezinii/tutio/releases/latest/download/latest.json";
const RELEASES = "https://github.com/marquezinii/tutio/releases/latest";

async function feed(ctx) {
  const cache = caches.default;
  const key = new Request("https://tutio.tv/__feed");
  let res = await cache.match(key);
  if (!res) {
    const upstream = await fetch(FEED, { redirect: "follow", cf: { cacheTtl: 300 } });
    if (!upstream.ok) return null;
    res = new Response(await upstream.text(), {
      headers: { "Content-Type": "application/json", "Cache-Control": "public, max-age=300" },
    });
    ctx.waitUntil(cache.put(key, res.clone()));
  }
  return res;
}

export default {
  async fetch(request, env, ctx) {
    const { pathname } = new URL(request.url);
    if (pathname === "/latest.json") {
      const res = await feed(ctx);
      if (!res) return new Response("Feed unavailable", { status: 502 });
      const out = new Response(res.body, res);
      out.headers.set("Access-Control-Allow-Origin", "*");
      return out;
    }
    if (pathname === "/download") {
      const res = await feed(ctx);
      const url = res ? (await res.json()).platforms?.["windows-x86_64-nsis"]?.url : null;
      return Response.redirect(url ?? RELEASES, 302);
    }
    return env.ASSETS.fetch(request);
  },
};
