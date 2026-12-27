import { defineConfig, devices } from "@playwright/test";

// The browser version as it was built (apps/web/dist, from `node apps/web/build.mjs`), opened in a
// real browser: the released wasm, its bindings and the database in OPFS, which nothing else runs.
// Everything else about the interface is in playwright.config.ts, over a stand-in for the core.
//   pnpm --filter @tutio/ui e2e:web
const port = Number(process.env.TUTIO_E2E_PORT ?? 4174);
if (!Number.isInteger(port) || port < 1 || port > 65535) throw new Error("Invalid TUTIO_E2E_PORT");
const baseURL = "http://127.0.0.1:" + port;

export default defineConfig({
  testDir: "e2e-web",
  forbidOnly: !!process.env.CI,
  retries: process.env.CI ? 1 : 0,
  timeout: 90_000,
  expect: { timeout: 20_000 },
  reporter: process.env.CI ? "github" : "list",
  use: {
    baseURL,
    locale: "en-US",
    trace: "retain-on-failure",
    // The build carries the sync server's real address: nothing leaves this computer, whatever
    // asks (the worker and the core included). The service worker would answer in its own way.
    launchOptions: { args: ["--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1"] },
    serviceWorkers: "block",
  },
  projects: [{ name: "chromium", use: { ...devices["Desktop Chrome"] } }],
  webServer: {
    command: "node ../../apps/web/serve.mjs",
    env: { PORT: String(port) },
    url: baseURL,
    reuseExistingServer: false,
  },
});
