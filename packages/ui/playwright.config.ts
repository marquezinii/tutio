import { defineConfig, devices } from "@playwright/test";

// Smoke flows over the interface in a browser, with the built-in mock backend (?seed) and a
// fixed Cinemeta served by the tests themselves: no network, no Tauri.
//   pnpm --filter @tutio/ui e2e
// A second worktree may have its own development server on the default port.
const port = Number(process.env.TUTIO_E2E_PORT ?? 1420);
if (!Number.isInteger(port) || port < 1 || port > 65535) throw new Error("Invalid TUTIO_E2E_PORT");
const baseURL = 'http://127.0.0.1:' + port;

export default defineConfig({
  testDir: "e2e",
  globalSetup: "./e2e/warm.ts",
  fullyParallel: true,
  forbidOnly: !!process.env.CI,
  retries: process.env.CI ? 1 : 0,
  // A PC that is compiling meanwhile opens a page slowly: that alone is no failure.
  timeout: process.env.CI ? 30_000 : 90_000,
  expect: { timeout: process.env.CI ? 5000 : 20_000 },
  reporter: process.env.CI ? "github" : "list",
  use: {
    baseURL,
    locale: "en-US",
    trace: "retain-on-failure",
  },
  projects: [{ name: "chromium", use: { ...devices["Desktop Chrome"] } }],
  webServer: {
    command: "pnpm dev --port " + port,
    url: baseURL,
    reuseExistingServer: !process.env.CI && !process.env.TUTIO_E2E_PORT,
    timeout: 120_000,
  },
});
