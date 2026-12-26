// Before the first test: the development server compiles a page the first time it is asked for,
// which on a busy machine takes longer than a test waits. So each of the app's main pages is
// opened once.
import { chromium, type FullConfig } from "@playwright/test";

export default async function warm(config: FullConfig) {
  const { baseURL } = config.projects[0].use;
  const browser = await chromium.launch();
  const page = await browser.newPage();
  for (const path of ["/?seed", "/detail/movie/tt1?seed", "/player?seed", "/settings?seed"]) {
    await page.goto(baseURL + path, { timeout: 120_000 }).catch(() => {});
    await page.waitForLoadState("networkidle", { timeout: 60_000 }).catch(() => {});
  }
  await browser.close();
}
