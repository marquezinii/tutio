import { devices, expect, test, type Page } from "@playwright/test";

// "For you" (R-DESC-5, R-DESC-7 to R-DESC-10, R-DESC-15) over the mock's stand-in taste (src/lib/mockForYou.ts) and a
// small fixed Cinemeta with genres, so there is something to be alike in.
const KINDS: Record<string, Record<string, string[]>> = {
  movie: { Crime: ["Crime", "Mystery"], Romance: ["Romance", "Comedy"], Animation: ["Animation", "Family"] },
  series: { Crime: ["Crime", "Mystery"], Heist: ["Crime"], Animation: ["Animation", "Family"], Comedy: ["Comedy"] },
};
const titles = (type: string) =>
  Object.entries(KINDS[type]).flatMap(([name, genres], kind) =>
    Array.from({ length: 8 }, (_, i) => ({
      id: `tt${type === "movie" ? 1 : 2}${kind}0${i}`,
      type,
      name: `${name} ${type === "movie" ? "Film" : "Show"} ${i + 1}`,
      releaseInfo: "2015",
      description: "A title served by the smoke test.",
      genres,
      cast: ["Ann Actor"],
      // Only some have a rating: TMDB's suggestions come without IMDb's.
      ...(name === "Crime" ? { imdbRating: "8.1" } : {}),
    })),
  );

interface Net {
  /** Lists of titles can't be reached. */
  down: boolean;
}

async function open(page: Page, { who = "Felipe", at = "/?seed", touch = false } = {}): Promise<Net> {
  const net: Net = { down: false };
  await page.route(/^https?:\/\/(?!127\.0\.0\.1|localhost)/, async (route) => {
    const url = new URL(route.request().url());
    if (url.hostname !== "v3-cinemeta.strem.io") return route.abort();
    const path = decodeURIComponent(url.pathname);
    if (path.endsWith("/manifest.json"))
      return route.fulfill({
        json: {
          id: "com.linvo.cinemeta",
          version: "3.0.0",
          name: "Cinemeta",
          resources: ["catalog", "meta"],
          types: ["movie", "series"],
          idPrefixes: ["tt"],
          catalogs: ["movie", "series"].map((type) => ({
            type,
            id: "top",
            name: "Popular",
            extra: [{ name: "search" }, { name: "genre", options: ["Crime", "Animation"] }],
          })),
        },
      });
    const list = path.match(/\/catalog\/(movie|series)\/[^/]+?(?:\/genre=([^/]+)|\/search=[^/]+)?\.json$/);
    if (list) {
      if (net.down) return route.abort();
      const all = titles(list[1]);
      return route.fulfill({ json: { metas: list[2] ? all.filter((m) => m.genres.includes(list[2])) : all } });
    }
    return route.fulfill({ json: {} });
  });
  await page.goto(at);
  const gate = page.getByRole("dialog", { name: "Who's watching?" });
  await expect(gate).toBeVisible();
  const card = gate.getByRole("button", { name: new RegExp(who) });
  await (touch ? card.tap() : card.click());
  await expect(gate).toHaveCount(0);
  return net;
}

const discover = (page: Page) => page.getByRole("link", { name: "Discover", exact: true }).last();
const opening = (page: Page) => page.getByRole("region", { name: "Your best match" });

test("Discover opens on titles with their reason, one step from Explore", async ({ page }) => {
  await open(page);
  await discover(page).click();
  await expect(page).toHaveURL(/\/for-you$/);
  await expect(page.getByRole("heading", { name: "For you", level: 1 })).toBeVisible();
  await expect(opening(page).getByText("Because you finished Dark")).toBeVisible();
  // The row under it has another reason to give.
  await expect(page.locator(".shelf h2").first()).not.toContainText("Dark");
  await expect(discover(page)).toHaveAttribute("aria-current", "page");

  const halves = page.getByRole("navigation", { name: "Discover" });
  await halves.getByRole("link", { name: "Explore" }).click();
  await expect(page).toHaveURL(/\/discover$/);
  await expect(page.getByRole("heading", { name: "Explore", level: 1 })).toBeVisible();
  await expect(discover(page)).toHaveAttribute("aria-current", "page");
  await page.getByRole("navigation", { name: "Discover" }).getByRole("link", { name: "For you" }).click();
  await expect(opening(page)).toBeVisible();
});

test("not interested takes a title away at once, and undo brings it back", async ({ page }) => {
  await open(page);
  await discover(page).click();
  const cards = page.locator("[data-suggestion]");
  const id = await cards.first().getAttribute("data-suggestion");
  const next = await cards.nth(1).getAttribute("data-suggestion");
  const mine = page.locator(`[data-suggestion="${id}"]`);
  // From the keyboard: the next title takes the focus.
  await mine.getByRole("button", { name: /^Not interested in / }).focus();
  await page.keyboard.press("Enter");
  await expect(mine).toHaveCount(0);
  await expect(page.locator(`[data-suggestion="${next}"] button`)).toBeFocused();
  await expect(page.getByRole("status").filter({ hasText: "won't be suggested again" })).toBeVisible();
  await page.getByRole("button", { name: "Undo" }).click();
  await expect(mine.getByRole("link")).toBeFocused();

  // The opening's too: the next best one takes its place.
  const first = await opening(page).getByRole("heading").textContent();
  await opening(page).getByRole("button", { name: /^Not interested in / }).click();
  await expect(opening(page).getByRole("heading")).not.toHaveText(first!);

  // And it can be taken back later, where the page is adjusted.
  await page.getByRole("link", { name: "Adjust" }).click();
  await page.getByRole("button", { name: `Allow ${first!.trim()} again` }).click();
  await page.getByRole("button", { name: "Show my suggestions" }).click();
  await expect(opening(page).getByRole("heading")).toHaveText(first!);
});

test("the filters keep to their titles, say what a rating can't tell, and are back with the page", async ({ page }) => {
  await open(page);
  await discover(page).click();
  const cards = page.locator("[data-suggestion]");
  await expect(cards.filter({ hasText: /Crime Show/ }).first()).toBeVisible();
  await page.getByRole("combobox", { name: "Genre" }).selectOption("Mystery");
  await expect(cards.filter({ hasText: /Heist/ })).toHaveCount(0);
  const kept = await cards.count();
  expect(kept).toBeGreaterThan(0);
  await cards.last().getByRole("link").click();
  await expect(page).toHaveURL(/\/detail\//);
  await page.goBack();
  await expect(page.getByRole("combobox", { name: "Genre" })).toHaveValue("Mystery");
  await expect(cards).toHaveCount(kept);
  await page.getByRole("combobox", { name: "Genre" }).selectOption("");
  await page.getByRole("combobox", { name: "Minimum IMDb rating" }).selectOption("8");
  await expect(cards.filter({ hasNotText: /Crime/ })).toHaveCount(0);
  await expect(page.getByText(/^\d+ titles? without an IMDb rating (is|are) left out\.$/)).toBeVisible();
  // A new visit starts from everything.
  await page.getByRole("link", { name: "Home", exact: true }).first().click();
  await discover(page).click();
  await expect(page.getByRole("combobox", { name: "Genre" })).toHaveValue("");
});

test("without a history, three picks are enough", async ({ page }) => {
  // Ana has watched nothing.
  await open(page, { who: "Ana" });
  await discover(page).click();
  await expect(page.getByRole("heading", { name: "Pick a few titles you like" })).toBeVisible();
  const go = page.locator(".picks + .bar").getByRole("button");
  await expect(go).toBeDisabled();
  for (const n of [1, 2, 3]) await page.getByRole("button", { name: `Crime Show ${n}`, exact: true }).click();
  await expect(page.getByRole("button", { name: "Crime Show 1", exact: true })).toHaveAttribute("aria-pressed", "true");
  await go.click();
  await expect(opening(page).getByText("Because you like Crime Show 1")).toBeVisible();
  await expect(page.getByText("it goes by 3 titles so far")).toBeVisible();
  // The picks are Ana's: another profile neither sees them nor her page.
  await page.getByRole("button", { name: /^Profile: Ana/ }).click();
  await page.getByRole("menuitemradio", { name: /Felipe/ }).click();
  await expect(page.getByText("Because you like Crime Show 1")).toHaveCount(0);
});

test("offline with nothing kept says so, and trying again works", async ({ page }) => {
  const net = await open(page);
  net.down = true;
  await discover(page).click();
  await expect(page.getByRole("heading", { name: "Couldn't look for suggestions" })).toBeVisible();
  net.down = false;
  await page.getByRole("button", { name: "Try again" }).click();
  await expect(opening(page)).toBeVisible();
});

test("a kids profile is offered only what it may see", async ({ page }) => {
  await open(page, { who: "Bia" });
  await discover(page).click();
  const picks = page.locator(".picks button[aria-pressed]");
  await expect(picks.first()).toBeVisible();
  for (const name of await picks.evaluateAll((all) => all.map((b) => b.getAttribute("aria-label"))))
    expect(name).toMatch(/^Animation /);
});

test("a kids profile nothing can be shown to has no adjust view either", async ({ page }) => {
  // Straight to its address: nothing leads there.
  await open(page, { who: "Bia", at: "/for-you?taste&seed&kidsblocked" });
  await expect(page.getByRole("heading", { name: "Nothing to show on this kids profile" })).toBeVisible();
  await expect(page.locator(".picks")).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Show my suggestions" })).toHaveCount(0);
});

const nothingToShow = (page: Page) => page.getByText("Nothing to show on this kids profile");
const tmdbAnswers = (page: Page, yes: boolean) =>
  page.evaluate((on) => dispatchEvent(new CustomEvent("mock:tmdb", { detail: on })), yes);

// The internet is still coming up as the app opens: the first rows are what finds TMDB quiet.
test("a kids home left empty by TMDB says why, and fills itself once it is back", async ({ page }) => {
  await page.clock.install();
  await open(page, { who: "Bia", at: "/?seed&kidsblocked=late" });
  const animation = page.locator("main").getByText("Animation Film 1", { exact: true });
  await expect(nothingToShow(page)).toBeVisible();
  await expect(animation).toHaveCount(0);
  // Still quiet: the reason stays.
  await page.clock.runFor(20_000);
  await expect(nothingToShow(page)).toBeVisible();
  await tmdbAnswers(page, true);
  await page.clock.runFor(20_000);
  await expect(animation.first()).toBeVisible();
  await expect(nothingToShow(page)).toHaveCount(0);
});

test("a kids profile is told when ratings, not titles, are missing", async ({ page }) => {
  await open(page, { who: "Bia", at: "/?seed&kidsblocked" });
  await page.getByRole("link", { name: "Library" }).first().click();
  await expect(page.getByRole("heading", { name: "Library", level: 1 })).toBeVisible();
  await expect(nothingToShow(page)).toBeVisible();
  await expect(page.getByText("Your library is empty")).toHaveCount(0);
  await expect(page.locator("main").getByRole("link", { name: "Explore" })).toHaveCount(0);

  await page.getByRole("link", { name: "Search" }).first().click();
  await page.locator("main input").fill("film");
  await expect(page).toHaveURL(/\/search/);
  await expect(nothingToShow(page)).toBeVisible();
  await expect(page.getByText("Nothing found")).toHaveCount(0);

  // Each search says how things are by then.
  await tmdbAnswers(page, true);
  await page.route(/\/catalog\/.*search=/, (route) => route.fulfill({ json: { metas: [] } }));
  await page.locator("main input").fill("nothing like it");
  await expect(page.getByText("Nothing found")).toBeVisible();
  await expect(nothingToShow(page)).toHaveCount(0);

  await tmdbAnswers(page, false);
  await discover(page).click();
  await page.getByRole("link", { name: "Explore" }).click();
  await expect(page).toHaveURL(/\/discover/);
  await expect(nothingToShow(page)).toBeVisible();
  await expect(page.getByText("No titles here")).toHaveCount(0);
});

// An empty page kept from then would come back blaming the spelling, or the genre.
test("pages a kids profile left empty are asked again when gone back to", async ({ page }) => {
  await open(page, { who: "Bia", at: "/?seed&kidsblocked" });
  const animation = page.locator("main").getByText("Animation Film 1", { exact: true }).first();
  await discover(page).click();
  await page.getByRole("link", { name: "Explore" }).click();
  await expect(page).toHaveURL(/\/discover/);
  await expect(nothingToShow(page)).toBeVisible();
  await page.getByRole("link", { name: "Search" }).first().click();
  await page.locator("main input").fill("film");
  await expect(page).toHaveURL(/\/search/);
  await expect(nothingToShow(page)).toBeVisible();
  await page.getByRole("link", { name: "Library" }).first().click();
  await expect(page.getByRole("heading", { name: "Library", level: 1 })).toBeVisible();

  await tmdbAnswers(page, true);
  await page.goBack();
  await expect(page).toHaveURL(/\/search/);
  await expect(page.locator("main input")).toHaveValue("film");
  await expect(animation).toBeVisible();
  await page.goBack();
  await expect(page).toHaveURL(/\/discover/);
  await expect(animation).toBeVisible();
});

/** Another device put the kids mark on Bia (id 5), or took it off, and it just synced. */
const markKids = (page: Page, kids: boolean) =>
  page.evaluate((on) => dispatchEvent(new CustomEvent("mock:sync-changed", { detail: [{ id: 5, kids: on }] })), kids);

test("a kids profile isn't sent to the add-ons it can't manage", async ({ page }) => {
  await open(page, { who: "Bia", at: "/?seed&nosource" });
  await page.route(/\/meta\/movie\//, (route) => route.fulfill({ json: { meta: titles("movie").at(-1) } }));
  await page.locator('.rows > .slot a[href*="/movie/"]').first().click();
  await expect(page).toHaveURL(/\/detail\//);
  await page.getByRole("button", { name: "Pick a source myself" }).click();
  await expect(page.getByText("None of your installed add-ons has sources for this title.")).toBeVisible();
  await expect(page.locator('main a[href="/addons"]')).toHaveCount(0);
});

test("a kids mark that arrives by sync takes the adult's titles off the screen", async ({ page }) => {
  await open(page, { who: "Bia" });
  await discover(page).click();
  const crime = page.locator(".picks").getByRole("button", { name: /^Crime / });
  const animation = page.locator(".picks").getByRole("button", { name: /^Animation / });
  await expect(animation.first()).toBeVisible();
  await expect(crime).toHaveCount(0);

  await markKids(page, false);
  await expect(crime.first()).toBeVisible();
  // The kids page is still in memory: the same view stays, and must not keep these titles.
  await markKids(page, true);
  await expect(animation.first()).toBeVisible();
  await expect(crime).toHaveCount(0);
});

test("a kids mark that arrives by sync takes the adult's titles off Explore and Search too", async ({ page }) => {
  await open(page, { who: "Bia" });
  await discover(page).click();
  await page.getByRole("link", { name: "Explore" }).click();
  await expect(page).toHaveURL(/\/discover/);
  const crime = page.locator("main").getByText(/^Crime (Film|Show) 1$/);
  const animation = page.locator("main").getByText(/^Animation (Film|Show) 1$/);
  await expect(animation.first()).toBeVisible();
  await markKids(page, false);
  await expect(crime.first()).toBeVisible();
  await markKids(page, true);
  await expect(animation.first()).toBeVisible();
  await expect(crime).toHaveCount(0);

  await markKids(page, false);
  await page.getByRole("link", { name: "Search" }).first().click();
  await page.locator("main input").fill("film");
  await expect(crime.first()).toBeVisible();
  await markKids(page, true);
  await expect(crime).toHaveCount(0);
});

test("a kids mark that arrives by sync takes a message about a title with it", async ({ page }) => {
  await open(page, { who: "Bia" });
  await markKids(page, false);
  await discover(page).click();
  for (const n of [1, 2, 3]) await page.getByRole("button", { name: `Crime Show ${n}`, exact: true }).click();
  await page.getByRole("button", { name: "Show my suggestions" }).click();
  await opening(page).getByRole("button", { name: /^Not interested in / }).click();
  const message = page.getByText("won't be suggested again");
  await expect(message).toBeVisible();
  await markKids(page, true);
  // At once, not when its time is up.
  await expect(message).toHaveCount(0, { timeout: 2000 });
  await expect(page.getByText(/Crime Show/)).toHaveCount(0);
});

test.describe("on a phone", () => {
  const { defaultBrowserType: _, ...phone } = devices["Pixel 7"];
  test.use(phone);

  test("the page fits, and what is tapped is big enough", async ({ page }) => {
    await open(page, { touch: true });
    await discover(page).tap();
    await expect(opening(page)).toBeVisible();
    expect(await page.evaluate(() => document.documentElement.scrollWidth - innerWidth)).toBeLessThanOrEqual(0);
    const hide = page.locator("[data-suggestion] button").first();
    // No hover on a phone: the button is there to be seen.
    await expect(hide).toHaveCSS("opacity", "1");
    const targets = page.locator(".head a, .best .actions > *, .refine select, [data-suggestion] button");
    for (const box of await targets.evaluateAll((all) => all.map((e) => e.getBoundingClientRect().toJSON()))) {
      expect(box.height).toBeGreaterThanOrEqual(44);
      expect(box.width).toBeGreaterThanOrEqual(44);
    }
  });
});
