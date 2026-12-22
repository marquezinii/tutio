// app.tutio.online's Worker script: runs only for what no file answers and isn't a page being
// opened (Cloudflare serves both by itself, wrangler.jsonc). A page left open from before a
// deploy asks for scripts that are gone: given the app's page instead, as every other address
// is, the browser would keep that page as the script, for a year (`_headers`).

/** Folders and files the build writes; everything else is an address of the app. */
const FILES = /^\/(?:_app|pkg|avatars|brand|fonts|icons)\/|^\/[^/]+\.(?:js|mjs|css|png|webmanifest)$/;

export default {
  async fetch(request, env) {
    if (!FILES.test(new URL(request.url).pathname)) return env.ASSETS.fetch(request);
    return new Response("Not found", {
      status: 404,
      headers: {
        "Content-Type": "text/plain; charset=utf-8",
        "Cache-Control": "no-store",
        "X-Content-Type-Options": "nosniff",
        "X-Robots-Tag": "noindex, nofollow",
        "Strict-Transport-Security": "max-age=31536000",
      },
    });
  },
};
