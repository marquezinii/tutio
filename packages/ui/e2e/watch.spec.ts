import { devices, expect, test, type Page } from "@playwright/test";

// "Watch" does the same wherever a title is offered (R-PLAY-22), the list Settings is on a phone
// (R-SET-6), and what an import leaves on the screen (R-IMP-1).
const WIDE = "data:image/gif;base64,R0lGODlhAQABAAAAACw=";
const titles = (type: string) =>
  Array.from({ length: 12 }, (_, i) => ({
    id: `tt${type === "movie" ? 1 : 2}${String(i).padStart(3, "0")}`,
    type,
    name: `${type === "movie" ? "Film" : "Show"} ${i + 1}`,
    releaseInfo: "2024",
    genres: ["Drama"],
    background: WIDE,
  }));

async function openHome(page: Page, flags = "") {
  await page.route(/^https?:\/\/(?!127\.0\.0\.1|localhost)/, async (route) => {
    const url = new URL(route.request().url());
    if (url.hostname !== "v3-cinemeta.strem.io") return route.abort();
    const path = decodeURIComponent(url.pathname);
    if (path.endsWith("/manifest.json")) {
      const extra = [{ name: "search" }, { name: "genre", options: ["Drama"] }];
      const catalogs = ["movie", "series"].map((type) => ({ type, id: "top", name: "Popular", extra }));
      return route.fulfill({
        json: { id: "com.linvo.cinemeta", version: "3.0.0", name: "Cinemeta", resources: ["catalog", "meta"], types: ["movie", "series"], idPrefixes: ["tt"], catalogs },
      });
    }
    const [, what, type, id] = path.match(/\/(catalog|meta)\/(movie|series)\/([^/]+)/) ?? [];
    if (!what) return route.fulfill({ json: {} });
    const list = titles(type);
    const videos = type === "series" ? [1, 2].map((n) => ({ id: `${id.replace(".json", "")}:1:${n}`, title: `Part ${n}`, season: 1, episode: n, released: "2020-01-01T00:00:00.000Z" })) : [];
    return route.fulfill({ json: what === "catalog" ? { metas: list } : { meta: { ...(list.find((m) => `${m.id}.json` === id) ?? list[0]), videos } } });
  });
  await page.goto(`/?seed${flags}`);
  await page.getByRole("dialog", { name: "Who's watching?" }).getByRole("button", { name: /Felipe/ }).click();
  await expect(page.locator("a.card").first()).toBeVisible();
}
const hero = (page: Page) => page.getByRole("region", { name: "Featured" });
async function search(page: Page, q: string) {
  await page.getByRole("link", { name: "Search" }).locator("visible=true").first().click();
  await page.getByRole("textbox", { name: "Search" }).fill(q);
  await expect(page.getByRole("status").filter({ hasText: `“${q}”` })).toBeAttached();
}
const topResult = (page: Page) => page.locator("section").filter({ has: page.getByRole("heading", { name: /^Top results?$/ }) });

test("Watch on Home's highlight plays the film; its details have their own way in", async ({ page }) => {
  await openHome(page);
  await hero(page).getByRole("link", { name: /^Watch: Film/ }).click();
  await expect(page).toHaveURL(/\/player/);
  // Leaving goes back to where it was started.
  await page.keyboard.press("Escape");
  await hero(page).getByRole("link", { name: /^Details/ }).click();
  await expect(page).toHaveURL(/\/detail\/movie\/tt1\d+$/);
});

test("Watch on the top result plays a film, and opens a series on its episodes", async ({ page }) => {
  await openHome(page);
  await search(page, "film 3");
  await topResult(page).getByRole("link", { name: "Watch: Film 3" }).click();
  await expect(page).toHaveURL(/\/player/);

  await page.goto("/search?seed");
  await search(page, "show 3");
  // The card is the series' own link; it says what it leads to.
  await expect(topResult(page).getByRole("link", { name: /^Watch/ })).toHaveCount(0);
  await topResult(page).getByRole("link", { name: /Show 3/ }).click();
  await expect(page).toHaveURL(/\/detail\/series\/tt2002/);
  await expect(page.locator("ol > li").first()).toBeVisible();
});

test("with nothing that plays, Watch opens the film's page at its sources", async ({ page }) => {
  await openHome(page, "&nosource");
  const watch = hero(page).getByRole("link", { name: /^Watch: Film/ });
  await expect(watch).toHaveAttribute("href", /\?pick=1$/);
  await watch.click();
  await expect(page).toHaveURL(/\/detail\/movie\/tt1\d+/);
});

test.describe("on a phone", () => {
  const { defaultBrowserType: _, ...phone } = devices["Pixel 7"];
  test.use(phone);

  test("the highlight's artwork opens the film's page", async ({ page }) => {
    await openHome(page);
    const { x, y, width } = (await hero(page).boundingBox())!;
    await page.touchscreen.tap(x + width / 2, y + 120);
    await expect(page).toHaveURL(/\/detail\/movie\/tt1\d+$/);
  });

  test("Settings is a list: a section opens on its own, and Back returns to its line", async ({ page }) => {
    await openHome(page);
    await page.getByRole("link", { name: "Settings", exact: true }).last().tap();
    const list = page.getByRole("navigation", { name: "Settings" });
    await expect(list.getByRole("link", { name: "Subtitles", exact: true })).toBeVisible();
    await expect(page.locator("#legendas")).toBeHidden();

    const line = list.getByRole("link", { name: "Subtitles", exact: true });
    await line.tap();
    await expect(page.locator("#legendas")).toBeVisible();
    await expect(page.locator("#reproducao")).toBeHidden();
    await expect(list).toBeHidden();
    await page.goBack();
    await expect(line).toBeInViewport();
    await expect(line).toBeFocused();

    // The arrow on the screen goes to the same place, also from an address opened by itself.
    await page.goto("/settings?seed#legendas");
    await expect(page.locator("#legendas")).toBeVisible();
    await page.getByRole("link", { name: "Back", exact: true }).tap();
    await expect(line).toBeVisible();
    await expect(page.locator("#legendas")).toBeHidden();
  });
});
