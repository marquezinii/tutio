// Tutio's service worker: keeps the program (page, scripts, styles, the core's wasm) in the
// browser, so it opens at once and without internet, installed or in a tab. Only the program:
// what add-ons, the sync server and TMDB answer never passes through here, nor does the account
// page (/account), which has a CSP of its own and always comes from the server.
//
// A version enters whole or not at all: every file is checked against the build's hash as it is
// kept, and what an open page asks for comes from the version it started with. A new version
// waits until the page lets it in (packages/ui/src/lib/pwa.svelte.ts).

/** This version's files, written in by the build (`stampWorker`, build.mjs). */
const BUILD = { version: "", start: "", files: {}, later: {} };

const CACHE = "tutio";
/** The app's page, which answers every address of its own. */
const PAGE = `/?${BUILD.version}`;
/** Addresses on this host that aren't the app's pages: the account page and the files. */
const NOT_THE_APP = /^\/account(?:[/.]|$)|^\/(?:_app|pkg|avatars|brand|fonts|icons)\/|^\/[^/]+\.\w+$/;

/** Kept by content: a file that didn't change between two versions is downloaded once. */
const kept = (path) => `${path}?${BUILD.files[path] ?? BUILD.later[path]}`;
const full = (path) => new URL(path, location.origin).href;

async function install() {
  const cache = await caches.open(CACHE);
  const have = new Set((await cache.keys()).map((r) => r.url));
  const missing = Object.keys(BUILD.files).filter((path) => !have.has(full(kept(path))));
  await Promise.all(
    missing.map(async (path) => {
      // Right after a deploy the old version's files may still be served for a moment: they
      // don't match, and the browser tries this version again later.
      const file = await fetch(path, { cache: "no-cache", integrity: `sha256-${BUILD.files[path]}` });
      await cache.put(kept(path), file);
    }),
  );
  // Not by hash: the host may add to a page on its way. It must start this version's scripts.
  const page = await fetch("/", { cache: "no-cache" });
  if (!page.ok || !(await page.clone().text()).includes(BUILD.start)) throw new Error("the page is another version's");
  await cache.put(PAGE, page);
}

/** Lets go of what only older versions had. */
async function clean() {
  const cache = await caches.open(CACHE);
  const mine = new Set([PAGE, ...Object.keys({ ...BUILD.files, ...BUILD.later }).map(kept)].map(full));
  await Promise.all((await cache.keys()).filter((r) => !mine.has(r.url)).map((r) => cache.delete(r)));
}

/** What is kept as `name`, else the server's answer (kept from then on, with `keep`). */
async function answer(event, name, keep) {
  const cache = await caches.open(CACHE);
  const hit = await cache.match(name);
  if (hit) return hit;
  const fresh = await fetch(event.request);
  if (keep && fresh.ok) event.waitUntil(cache.put(name, fresh.clone()));
  return fresh;
}

self.addEventListener("install", (event) => event.waitUntil(install()));
self.addEventListener("activate", (event) => event.waitUntil(clean()));
self.addEventListener("message", ({ data }) => {
  if (data === "enter") self.skipWaiting();
});
self.addEventListener("fetch", (event) => {
  const { request } = event;
  const { origin, pathname } = new URL(request.url);
  if (request.method !== "GET" || origin !== location.origin) return;
  if (request.mode === "navigate") {
    if (!NOT_THE_APP.test(pathname)) event.respondWith(answer(event, PAGE));
  } else if (BUILD.files[pathname]) event.respondWith(answer(event, kept(pathname)));
  else if (BUILD.later[pathname]) event.respondWith(answer(event, kept(pathname), true));
});
