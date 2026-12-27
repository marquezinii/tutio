import { expect, test, type Locator, type Page } from "@playwright/test";
import { pause, watch, webVersion } from "./web";

// How the pages look, where it can be measured: nothing moves as it loads, nothing is cut, and
// the first titles are near the top of a phone's screen.
const titles = (type: string) =>
  Array.from({ length: 50 }, (_, i) => ({
    id: `tt${type === "movie" ? 1 : 2}${String(i).padStart(4, "0")}`,
    type,
    name: `${type === "movie" ? "Film" : "Show"} ${i + 1}`,
    releaseInfo: "2024",
    genres: ["Drama"],
    background: "data:image/gif;base64,R0lGODlhAQABAAAAACw=",
  }));

/** Home, over a small fixed Cinemeta; `hold` keeps back a list of titles by its address. */
async function openHome(page: Page, hold: (path: string) => Promise<unknown> | undefined = () => undefined) {
  await page.route(/^https?:\/\/(?!127\.0\.0\.1|localhost)/, async (route) => {
    const url = new URL(route.request().url());
    if (url.hostname !== "v3-cinemeta.strem.io") return route.abort();
    const path = decodeURIComponent(url.pathname);
    if (path.endsWith("/manifest.json")) {
      const lists = [
        ["top", "Popular"],
        ["year", "New"],
        ["imdbRating", "Featured"],
      ];
      const extra = [{ name: "search" }, { name: "genre", options: ["Action", "Adventure", "Drama", "Comedy", "Documentary"] }];
      const catalogs = ["movie", "series"].flatMap((type) => lists.map(([id, name]) => ({ type, id, name, extra })));
      const manifest = { id: "com.linvo.cinemeta", version: "3.0.0", name: "Cinemeta", resources: ["catalog", "meta"] };
      return route.fulfill({ json: { ...manifest, types: ["movie", "series"], idPrefixes: ["tt"], catalogs } });
    }
    await hold(path);
    const [, what, type, id] = path.match(/\/(catalog|meta)\/(movie|series)\/([^/]+?)(?:\/.+)?\.json$/) ?? [];
    if (!what || path.includes("search=")) return route.fulfill({ json: { metas: [] } });
    const list = titles(type);
    return route.fulfill({ json: what === "catalog" ? { metas: list } : { meta: { ...list.find((m) => m.id === id), videos: [] } } });
  });
  await page.goto("/?seed");
  await page.getByRole("dialog", { name: /./ }).getByRole("button", { name: /Felipe/ }).click();
  await expect(page.locator(".rows")).toBeVisible();
}
const link = (page: Page, href: string) => page.locator(`a[href="${href}"]`).locator("visible=true").first();
const tops = (page: Page) =>
  page.locator(".poster-grid > *").evaluateAll((all) => [...new Set(all.map((e) => Math.round(e.getBoundingClientRect().top)))].slice(0, 3));

test("Explore's posters land where their placeholders were", async ({ page }) => {
  await page.setViewportSize({ width: 1920, height: 900 });
  let answer = () => {};
  const held = new Promise<void>((r) => (answer = r));
  await openHome(page, (path) => (path.includes("/catalog/movie/imdbRating") ? held : undefined));
  await link(page, "/for-you").click();
  await link(page, "/discover").click();
  await page.getByRole("button", { name: "Top rated" }).click();
  await expect(page.locator(".poster-grid a.card")).toHaveCount(0);
  await expect(page.locator(".poster-grid > *")).not.toHaveCount(0);
  const waiting = await tops(page);
  answer();
  await expect(page.locator(".poster-grid a.card").first()).toBeVisible();
  expect(waiting).toHaveLength(3);
  expect(await tops(page)).toEqual(waiting);
});

test("a search that finds nothing offers the popular titles, in whole rows", async ({ page }) => {
  await page.setViewportSize({ width: 1920, height: 900 });
  await openHome(page);
  await link(page, "/search").click();
  await page.getByRole("textbox", { name: "Search" }).fill("zzz");
  await expect(page.getByText("Nothing found for “zzz”")).toBeVisible();
  const popular = page.getByRole("region", { name: "Popular right now" });
  await expect(popular.getByRole("link")).toHaveCount(24);
  const across = await popular.getByRole("link").evaluateAll((all) => all.filter((e) => e.getBoundingClientRect().top === all[0].getBoundingClientRect().top).length);
  expect(24 % across).toBe(0);
});

for (const [name, width, height] of [["upright", 375, 812], ["sideways", 640, 360]] as const) {
  test(`on a phone ${name}, Home's rows stay where they are when the highlight comes`, async ({ page }) => {
    await page.setViewportSize({ width, height });
    let answer = () => {};
    const held = new Promise<void>((r) => (answer = r));
    await openHome(page, (path) => (path.includes("/catalog/") ? held : undefined));
    const rows = () => page.locator(".rows").evaluate((e) => e.getBoundingClientRect().top + scrollY);
    await expect(page.locator(".hero.placeholder")).toBeVisible();
    const waiting = await rows();
    answer();
    const card = page.locator(".hero .stage");
    await expect(card.getByRole("link", { name: /^Watch/ })).toBeVisible();
    expect(await rows()).toBe(waiting);
    // The whole of it is on the screen, over the bar, and nothing in it is cut.
    const box = (await card.boundingBox())!;
    expect(box.y + box.height).toBeLessThanOrEqual((await page.locator("nav.bottom").boundingBox())!.y);
    const save = (await card.getByRole("button").first().boundingBox())!;
    expect(save.x + save.width).toBeLessThanOrEqual(box.x + box.width);
  });
}

for (const language of ["en", "pt-BR", "es", "de", "fr"]) {
  test.describe(`in ${language}`, () => {
    test.use({ locale: language });
    test("a phone shows titles high up in Library and Explore", async ({ page }) => {
      await page.setViewportSize({ width: 360, height: 740 });
      await openHome(page);
      // Ten titles, films and series, and two lists.
      await page.evaluate(async (metas) => {
        const at = "/src/lib/api.ts";
        const { api } = (await import(/* @vite-ignore */ at)) as typeof import("../src/lib/api");
        for (const m of metas) await api.addToLibrary(m);
        for (const name of ["Sunday", "Films with the family"]) await api.createList(name);
      }, [...titles("movie").slice(0, 5), ...titles("series").slice(0, 5)]);
      const first = () => page.locator(".poster-grid a.card").first();
      const top = () => first().evaluate((e) => e.getBoundingClientRect().top);
      await link(page, "/library").click();
      await expect(page.locator(".poster-grid a.card")).toHaveCount(10);
      await expect(page.getByRole("button", { name: "Films with the family" })).toBeVisible();
      expect(await top()).toBeLessThanOrEqual(226);
      await link(page, "/for-you").click();
      await link(page, "/discover").click();
      await expect(first()).toBeVisible();
      expect(await top()).toBeLessThanOrEqual(295);
      expect(await page.evaluate(() => document.documentElement.scrollWidth - innerWidth)).toBe(0);
    });
  });
}

test("a Windows contrast theme still shows the keyboard's place, what is chosen and the switches", async ({ page }) => {
  await page.emulateMedia({ forcedColors: "active" });
  await openHome(page);
  const line = (at: Locator) => at.evaluate((e) => getComputedStyle(e).outlineStyle);
  await link(page, "/for-you").click();
  await link(page, "/discover").click();
  const card = page.locator(".poster-grid a.card");
  await card.first().focus();
  await page.keyboard.press("Tab");
  await expect(card.nth(1)).toBeFocused();
  expect(await line(card.nth(1))).toBe("solid");
  expect(await line(card.nth(2))).toBe("none");
  expect(await line(page.getByRole("button", { name: "Movies", pressed: true }))).toBe("solid");
  await link(page, "/settings").click();
  const track = page.locator(".switch .track").first();
  await expect(track).toBeAttached();
  expect(await line(track)).toBe("solid");
});

test("a Windows contrast theme leaves the player legible over the film", async ({ page, context }) => {
  await page.emulateMedia({ forcedColors: "active" });
  await webVersion(context, { "tt4000": {} });
  await watch(page);
  await expect(pause(page)).toBeVisible();
  const paint = (at: Locator) => at.evaluate((e) => getComputedStyle(e).backgroundColor);
  const played = page.locator(".rail > .played");
  await expect(played).toBeAttached();
  expect(await paint(played)).not.toBe(await paint(page.locator(".rail")));
  // The shade behind the text, how loud it is, and black around the film.
  for (const at of [page.locator(".ui .top"), page.getByRole("slider", { name: "Volume" })])
    expect(await at.evaluate((e) => getComputedStyle(e).backgroundImage)).toContain("gradient");
  expect(await paint(page.locator("video"))).toBe("rgb(0, 0, 0)");
});
