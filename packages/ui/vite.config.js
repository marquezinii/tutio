import { defineConfig } from "vite";
import { sveltekit } from "@sveltejs/kit/vite";
import adapter from "@sveltejs/adapter-static";
import { vitePreprocess } from "@sveltejs/vite-plugin-svelte";
import process from "node:process";
const host = process.env.TAURI_DEV_HOST;

// The web version (apps/web/build.mjs) builds the same interface in web mode, elsewhere: the
// apps embed `build`.
const out = process.env.VITE_TUTIO_WEB === "1" ? "build-web" : "build";

// https://vite.dev/config/
export default defineConfig(() => ({
  plugins: [
    // Tauri doesn't have a Node.js server to do proper SSR
    // so we use adapter-static with a fallback to index.html to put the site in SPA mode
    // See: https://svelte.dev/docs/kit/single-page-apps
    // See: https://v2.tauri.app/start/frontend/sveltekit/ for more info
    sveltekit({
      preprocess: vitePreprocess(),
      adapter: adapter({
        pages: out,
        assets: out,
        fallback: "index.html",
      }),
      // No hourly look for a newer build: the apps carry their own interface, nothing reads
      // `updated`, and SvelteKit asks anyway when a page fails to load (the web version after a
      // deploy). It also asks whenever the window comes back, which no option stops: that is why
      // the apps' CSP lets the page read its own files (`connect-src 'self'`).
      version: { pollInterval: 0 },
    }),
  ],
  test: {
    include: ["src/**/*.test.ts"],
  },
  // Pre-bundle every Tauri API module up front (src/lib/tauri-deps.test.ts keeps the list
  // complete). Some are imported only by lazily loaded pages: on a cold cache (a fresh clone,
  // CI) Vite found them late, re-optimized and reloaded the page mid-run, breaking the e2e flows.
  optimizeDeps: {
    include: [
      "@tauri-apps/api/app",
      "@tauri-apps/api/core",
      "@tauri-apps/api/event",
      "@tauri-apps/api/webview",
      "@tauri-apps/api/window",
    ],
  },

  // Vite options tailored for Tauri development and only applied in `tauri dev` or `tauri build`
  //
  // 1. prevent Vite from obscuring rust errors
  clearScreen: false,
  // 2. tauri expects a fixed port, fail if that port is not available
  server: {
    port: 1420,
    strictPort: true,
    host: host || "127.0.0.1",
    hmr: host
      ? {
          protocol: "ws",
          host,
          port: 1421,
        }
      : undefined,
    watch: {
      // 3. tell Vite to ignore watching `src-tauri`
      ignored: ["**/src-tauri/**"],
    },
  },
}));
