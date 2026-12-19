import { expect, test, type Page } from "@playwright/test";

// A small, fixed Cinemeta: the mock backend reads its catalogs and titles from there.
// Posters only, unless `wide`: then the titles also have the artwork the home hero shows.
const titles = (type: string, wide = false) =>
  Array.from({ length: 8 }, (_, i) => ({
    id: `tt${type === "movie" ? 100 : 200}${i}`,
    type,
    name: `${type === "movie" ? "Film" : "Show"} ${i + 1}`,
    releaseInfo: "2024",
    description: "A title served by the smoke test.",
    genres: ["Drama"],
    ...(wide ? { background: "data:image/gif;base64,R0lGODlhAQABAAAAACw=" } : {}),
  }));

async function fixedCinemeta(page: Page, wide = false) {
  await page.route(/^https?:\/\/(?!127\.0\.0\.1|localhost)/, async (route) => {
    const url = new URL(route.request().url());
    const json = (body: unknown) => route.fulfill({ json: body });
    if (url.hostname !== "v3-cinemeta.strem.io") return route.abort();
    const path = decodeURIComponent(url.pathname);
    if (path.endsWith("/manifest.json"))
      return json({
        id: "com.linvo.cinemeta",
        version: "3.0.0",
        name: "Cinemeta",
        resources: ["catalog", "meta"],
        types: ["movie", "series"],
        idPrefixes: ["tt"],
        catalogs: [
          { type: "movie", id: "top", name: "Popular", extra: [{ name: "search" }, { name: "genre", options: ["Drama"] }] },
          { type: "series", id: "top", name: "Popular", extra: [{ name: "search" }, { name: "genre", options: ["Drama"] }] },
        ],
      });
    const catalog = path.match(/\/catalog\/(movie|series)\//);
    if (catalog) return json({ metas: titles(catalog[1], wide) });
    const meta = path.match(/\/meta\/(movie|series)\/([^/]+)\.json$/);
    if (meta) {
      const found = titles(meta[1]).find((m) => m.id === meta[2]) ?? titles(meta[1])[0];
      return json({ meta: { ...found, videos: [] } });
    }
    return json({});
  });
}

/** Opens the app with the mock's sample data, past "Who's watching?" when it shows. */
async function openHome(page: Page, wide = false) {
  await fixedCinemeta(page, wide);
  await page.goto("/?seed");
  const gate = page.getByRole("dialog", { name: "Who's watching?" });
  const card = page.locator("a.card").first();
  await expect(gate.or(card)).toBeVisible();
  if (await gate.isVisible()) await gate.getByRole("button", { name: /Felipe/ }).click();
  await expect(card).toBeVisible();
}

test("home shows rows of titles", async ({ page }) => {
  await openHome(page);
  expect(await page.locator("a.card").count()).toBeGreaterThan(3);
  await expect(page.getByText("Film 1").first()).toBeVisible();
});

// Add-ons without wide artwork: the hero gives way to the rows instead of a placeholder that
// shimmers forever.
test("home without wide artwork shows no endless hero placeholder", async ({ page }) => {
  await openHome(page);
  await expect(page.locator(".hero.placeholder")).toHaveCount(0);
  await expect(page.getByRole("region", { name: "Featured" })).toHaveCount(0);
  // The first row is not tucked under the top bar.
  const first = page.locator("a.card").first();
  const box = await first.boundingBox();
  expect(box!.y).toBeGreaterThan(60);
});

test("home with wide artwork features it", async ({ page }) => {
  await openHome(page, true);
  await expect(page.getByRole("region", { name: "Featured" })).toBeVisible();
  await expect(page.locator(".hero.placeholder")).toHaveCount(0);
});

test("a title opens and lists its sources", async ({ page }) => {
  await openHome(page);
  await page.locator('a.card[href*="/movie/"]').first().click();
  await expect(page.getByRole("heading", { name: /Film \d/ }).first()).toBeVisible();
  const sources = page.getByRole("region", { name: "Sources" });
  await sources.getByRole("button", { name: "Pick a source myself" }).click();
  // The mock has no streams: the list ends in its empty state, with a way to add add-ons.
  await expect(sources.getByRole("status")).toBeVisible();
  await expect(sources.getByRole("link", { name: /add-ons/i })).toBeVisible();
});

test("a title's library button adds it once the library has answered", async ({ page }) => {
  await openHome(page);
  await page.locator('a.card[href*="/movie/"]').first().click();
  const button = page.getByRole("button", { name: "Library", exact: true });
  await expect(button).toBeEnabled();
  await expect(button).toHaveAttribute("aria-pressed", "false");
  await button.click();
  const saved = page.getByRole("button", { name: "In library" });
  await expect(saved).toHaveAttribute("aria-pressed", "true");
});

test("settings change the subtitle size", async ({ page }) => {
  await openHome(page);
  await page.getByRole("link", { name: "Settings" }).first().click();
  const size = page.getByLabel("Subtitle size");
  await size.fill("1.5");
  await expect(page.getByText("150%")).toBeVisible();
  // Kept after leaving the page and coming back.
  await page.getByRole("link", { name: "Home" }).first().click();
  await page.getByRole("link", { name: "Settings" }).first().click();
  await expect(page.getByLabel("Subtitle size")).toHaveValue("1.5");
});
