import { expect, test, type Locator, type Page } from "@playwright/test";

// Home and its rows on longer lists than smoke.spec.ts has: where each row was scrolled, what the
// keyboard finds going back, a row that fails, and the highlight that turns by itself.
const WIDE = "data:image/gif;base64,R0lGODlhAQABAAAAACw=";
const titles = (type: string, count: number, more: object = {}) =>
  Array.from({ length: count }, (_, i) => ({
    id: `tt${type === "movie" ? 1 : 2}${String(i).padStart(4, "0")}`,
    type,
    name: `${type === "movie" ? "Film" : "Show"} ${i + 1}`,
    releaseInfo: "2024",
    genres: ["Drama"],
    ...more,
  }));

interface Options {
  /** How many films the list has. */
  films?: number;
  /** What each film says besides. */
  film?: object;
  /** The answer to a list of titles, when it isn't that list. */
  instead?: (path: string) => number | undefined;
}

async function openHome(page: Page, { films = 30, film, instead }: Options = {}) {
  await page.route(/^https?:\/\/(?!127\.0\.0\.1|localhost)/, async (route) => {
    const url = new URL(route.request().url());
    if (url.hostname !== "v3-cinemeta.strem.io") return route.abort();
    const path = decodeURIComponent(url.pathname);
    const lists = { movie: titles("movie", films, film), series: titles("series", 30) };
    if (path.endsWith("/manifest.json")) {
      const extra = [{ name: "search" }, { name: "genre", options: ["Drama"] }];
      const catalogs = ["movie", "series"].map((type) => ({ type, id: "top", name: "Popular", extra }));
      const manifest = { id: "com.linvo.cinemeta", version: "3.0.0", name: "Cinemeta", resources: ["catalog", "meta"] };
      return route.fulfill({ json: { ...manifest, types: ["movie", "series"], idPrefixes: ["tt"], catalogs } });
    }
    const status = instead?.(path);
    if (status) return route.fulfill({ status });
    const [, what, type, id] = path.match(/\/(catalog|meta)\/(movie|series)\/([^/]+)\.json$/) ?? [];
    if (!what) return route.fulfill({ json: {} });
    const list = lists[type as "movie" | "series"];
    return route.fulfill({ json: what === "catalog" ? { metas: list } : { meta: { ...list.find((m) => m.id === id), videos: [] } } });
  });
  await page.goto("/?seed");
  await page.getByRole("dialog", { name: "Who's watching?" }).getByRole("button", { name: /Felipe/ }).click();
  await expect(page.locator("a.card").first()).toBeVisible();
}

const row = (page: Page, title: string) =>
  page.locator(".rows .shelf").filter({ has: page.getByRole("heading", { name: title }) });
const slots = (page: Page) =>
  page.locator(".rows > .slot").evaluateAll((all) => all.map((s) => Math.round(s.getBoundingClientRect().height)));
/** Rows are built as they come near the screen. */
async function scrollToRow(page: Page, title: string) {
  await expect(async () => {
    await page.mouse.wheel(0, 400);
    await expect(row(page, title).locator("a.card").first()).toBeInViewport({ timeout: 300 });
  }).toPass();
  return row(page, title);
}
const scrolled = (row: Locator) => row.locator(".scroll-x").evaluate((el) => el.scrollLeft);
/** Notes where the page is as something is followed: Playwright may scroll some more to reach it. */
const noteLeaving = (page: Page) =>
  page.evaluate(() => addEventListener("click", () => Object.assign(window, { leftAt: scrollY }), { capture: true, once: true }));
const movedSince = (page: Page) => page.evaluate(() => Math.abs(scrollY - (window as unknown as { leftAt: number }).leftAt));

for (const size of [{ width: 390, height: 844 }, { width: 1280, height: 700 }]) {
  test(`going back to Home finds each row where it was scrolled (${size.width} wide)`, async ({ page }) => {
    await page.setViewportSize(size);
    await openHome(page);
    const films = await scrollToRow(page, "Popular movies");
    await films.locator(".scroll-x").evaluate((el) => el.scrollTo({ left: 900, behavior: "instant" }));
    const series = await scrollToRow(page, "Popular series");
    await series.locator(".scroll-x").evaluate((el) => el.scrollTo({ left: 700, behavior: "instant" }));
    const card = series.locator("a.card").nth(7);
    await noteLeaving(page);
    await card.click();
    await expect(page.getByRole("heading", { level: 1, name: "Show 18" })).toBeVisible();
    const left = [900, 700];
    await page.goBack();
    await expect(card).toBeInViewport({ ratio: 0.5 });
    expect(await scrolled(series)).toBeCloseTo(left[1], -1);
    expect(await movedSince(page)).toBeLessThan(3);
    // The one above, once it is back in sight.
    await expect(async () => {
      await page.mouse.wheel(0, -300);
      await expect(films).toBeVisible({ timeout: 300 });
      expect(await scrolled(films)).toBeCloseTo(left[0], -1);
    }).toPass();
    // Opened again rather than gone back to, it starts over.
    await page.getByRole("link", { name: "Library", exact: true }).locator("visible=true").first().click();
    await expect(page.getByRole("heading", { level: 1, name: "Library" })).toBeVisible();
    await page.getByRole("link", { name: "Home", exact: true }).locator("visible=true").first().click();
    expect(await scrolled(await scrollToRow(page, "Popular movies"))).toBe(0);
  });
}

test("a row's arrows bring whole posters in line with its title, both ways", async ({ page }) => {
  await page.setViewportSize({ width: 1366, height: 700 });
  await page.emulateMedia({ reducedMotion: "reduce" });
  await openHome(page, { films: 60 });
  const films = await scrollToRow(page, "Popular movies");
  await films.locator(".track").hover();
  const margin = (await films.locator("a.card").first().boundingBox())!.x;
  /** Whose poster is at the margin. */
  const first = () => films.locator("a.card").evaluateAll((all, x) => all.findIndex((c) => Math.abs(c.getBoundingClientRect().left - x) < 2), margin);
  const stops: number[] = [];
  for (const way of ["Next", "Next", "Previous", "Previous"]) {
    await films.locator(".track").getByRole("button", { name: way }).click();
    stops.push(await first());
  }
  expect(stops).toEqual([7, 14, 7, 0]);
});

// Channels and videos come with wide pictures: their rows are lower than the others.
test("a row of wide pictures keeps its place at its own height", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 400 });
  await openHome(page, { film: { posterShape: "landscape" } });
  await scrollToRow(page, "Popular movies");
  const series = await scrollToRow(page, "Popular series");
  const filled = await slots(page);
  // Far enough from it for the row above not to be built on the way back.
  await page.addStyleTag({ content: ".rows > .slot:last-child { margin-top: 500px !important }" });
  await series.locator("a.card").first().scrollIntoViewIfNeeded();
  await noteLeaving(page);
  await series.locator("a.card").first().click();
  await expect(page.getByRole("heading", { level: 1, name: "Show 11" })).toBeVisible();
  await page.goBack();
  await expect(series.locator("a.card").first()).toBeInViewport();
  expect(await movedSince(page)).toBeLessThan(3);
  await expect(row(page, "Popular movies")).toHaveCount(0);
  const again = await slots(page);
  filled.forEach((height, i) => expect(Math.abs(again[i] - height)).toBeLessThan(2));
});

test("a list that comes with everything it has is drawn in part, with the rest under See all", async ({ page }) => {
  await openHome(page, { films: 1500 });
  const films = await scrollToRow(page, "Popular movies");
  await expect(films.locator("a.card").first()).toHaveAttribute("href", "/detail/movie/tt10010");
  await expect(films.locator("a.card")).toHaveCount(100);
  await expect(films.getByRole("link", { name: /See all/ })).toBeVisible();
});

test("a row whose add-on didn't answer can be asked again there", async ({ page }) => {
  let down = true;
  await openHome(page, { instead: (path) => (down && path.includes("/catalog/movie/") ? 503 : undefined) });
  const top = page.locator(".rows .shelf").filter({ has: page.getByRole("heading", { name: "Top 10 movies" }) });
  await expect(top.getByText("Couldn't load this catalog from Cinemeta")).toBeVisible();
  const height = (await top.boundingBox())!.height;
  down = false;
  await top.getByRole("button", { name: "Try again" }).click();
  await expect(top.locator("a.card")).toHaveCount(10);
  expect((await top.boundingBox())!.height).toBeCloseTo(height, 0);
});

test("a card taken out of Continue watching by mistake can be put back", async ({ page }) => {
  await openHome(page);
  const going = row(page, "Continue watching");
  const card = going.getByRole("link", { name: /Show 1 S1/ });
  await expect(card).toContainText("30 min left");
  await card.hover();
  await page.getByRole("button", { name: "Remove Show 1 from Continue watching" }).click();
  await expect(page.getByRole("status").filter({ hasText: "Show 1 removed from Continue watching" })).toBeVisible();
  await expect(card).toHaveCount(0);
  await page.getByRole("button", { name: "Undo" }).click();
  await expect(card).toContainText("30 min left");
  await expect(page.getByRole("button", { name: "Undo" })).toHaveCount(0);
});

// Every Tab of the way there would have to be pressed again.
test("going back, the keyboard is on the title it had opened", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 500 });
  await openHome(page);
  const series = await scrollToRow(page, "Popular series");
  const cards = series.locator("a.card");
  await cards.first().focus();
  for (let i = 0; i < 9; i++) await page.keyboard.press("Tab");
  await expect(cards.nth(9)).toBeFocused();
  await noteLeaving(page);
  await page.keyboard.press("Enter");
  await expect(page.getByRole("heading", { level: 1, name: "Show 20" })).toBeVisible();
  await page.goBack();
  await expect(cards.nth(9)).toBeFocused();
  await expect(cards.nth(9)).toBeInViewport({ ratio: 0.9 });
  expect(await movedSince(page)).toBeLessThan(3);

  // One opened with the mouse leaves no ring behind.
  await cards.nth(8).click();
  await expect(page.getByRole("heading", { level: 1, name: "Show 19" })).toBeVisible();
  await page.goBack();
  await expect(cards.nth(8)).toBeInViewport();
  await page.waitForTimeout(300);
  await expect(page.locator("a.card:focus")).toHaveCount(0);
});

const hero = (page: Page) => page.getByRole("region", { name: "Featured" });
const current = (page: Page) => hero(page).locator('.dots [aria-current="true"]');

test("the highlight stops when the system asks for less motion while it turns", async ({ page }) => {
  await openHome(page, { film: { background: WIDE } });
  await page.mouse.move(640, 715); // off the hero, which a resting mouse holds
  await expect(page.locator(".hero .fill")).toBeAttached();
  const before = await current(page).getAttribute("aria-label");
  await page.emulateMedia({ reducedMotion: "reduce" });
  await expect(page.locator(".hero .fill")).toHaveCount(0);
  await page.waitForTimeout(1000);
  await expect(current(page)).toHaveAttribute("aria-label", before!);
  await expect(hero(page).getByRole("button", { name: "Change the title at the top by itself" })).toHaveCount(0);
});

for (const size of [{ width: 390, height: 844 }, { width: 1280, height: 720 }]) {
  test(`the highlight can be stopped where it turns (${size.width} wide)`, async ({ page }) => {
    await page.setViewportSize(size);
    await openHome(page, { film: { background: WIDE } });
    const rotate = hero(page).getByRole("button", { name: "Change the title at the top by itself" });
    await expect(rotate).toHaveAttribute("aria-pressed", "true");
    // Beside the dots, over none of them.
    const [button, dots] = [(await rotate.boundingBox())!, (await page.locator(".hero .dots button").last().boundingBox())!];
    expect(button.x).toBeGreaterThanOrEqual(dots.x + dots.width - 1);
    expect(button.y + button.height / 2).toBeCloseTo(dots.y + dots.height / 2, 0);
    await rotate.click();
    await expect(rotate).toHaveAttribute("aria-pressed", "false");
    await expect(page.locator(".hero .fill")).toHaveCount(0);
    // It is the switch in Settings.
    await page.getByRole("link", { name: "Settings", exact: true }).locator("visible=true").first().click();
    // On a phone Settings is a list of its sections.
    const phone = size.width < 700;
    if (phone) await page.getByRole("link", { name: "Home screen", exact: true }).click();
    await expect(page.getByRole("checkbox", { name: "Change the title at the top by itself" })).not.toBeChecked();
    // Which title Watch is about is said with it.
    await page.goBack();
    if (phone) await page.goBack();
    await expect(hero(page).getByRole("link", { name: "Watch: Film 1", exact: true })).toBeVisible();
  });
}

// The bars float over the page: the browser took what was under them for in sight.
for (const [where, size] of [["a computer", { width: 1280, height: 600 }], ["a small window enlarged to 200%", { width: 683, height: 325 }]] as const) {
  test(`on ${where} the keyboard goes up through Settings without passing under the bars`, async ({ page }) => {
    await page.setViewportSize(size);
    await openHome(page);
    await page.getByRole("link", { name: "Settings", exact: true }).locator("visible=true").first().click();
    await expect(page.getByRole("heading", { level: 1, name: "Settings" })).toBeVisible();
    await page.locator("main a, main button").last().focus();
    const hidden: string[] = [];
    for (let i = 0; i < 60; i++) {
      await page.keyboard.press("Shift+Tab");
      const under = await page.evaluate(async () => {
        // The strip of sections slides with the bar it is under.
        await Promise.all(document.getAnimations().filter((a) => a.effect?.getTiming().iterations !== Infinity).map((a) => a.finished.catch(() => {})));
        const at = document.activeElement!;
        if (!at.closest("main .sections")) return null;
        const box = at.getBoundingClientRect();
        const bars = [...document.querySelectorAll("header.bar, nav.side, nav.bottom")].map((b) => b.getBoundingClientRect()).filter((b) => b.width > innerWidth / 2);
        const covered = bars.some((b) => box.top < b.bottom - 1 && box.bottom > b.top + 1);
        return covered ? `${at.tagName} ${at.textContent?.trim() || at.id} at ${Math.round(box.top)}` : null;
      });
      if (under) hidden.push(under);
    }
    expect(hidden).toEqual([]);
  });
}

test("on a phone the bar tucked away comes back for the keyboard", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 600 });
  await openHome(page);
  await page.mouse.wheel(0, 500);
  const root = page.locator("html");
  await expect(root).toHaveClass(/bar-hidden/);
  // Before the first card come Home's own links, then the bar's.
  await page.evaluate(() => document.querySelector<HTMLElement>("main a.card")!.focus({ preventScroll: true }));
  const inBar = page.locator("header.bar :focus");
  while (!(await inBar.count())) await page.keyboard.press("Shift+Tab");
  await expect(root).not.toHaveClass(/bar-hidden/);
  await expect(inBar).toBeInViewport({ ratio: 1 });
});
