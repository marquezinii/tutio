import { devices, expect, test, type Locator, type Page } from "@playwright/test";

// Choosing a season, on the title page and in the player's episodes panel. Three fixed series,
// served by the tests themselves (as in smoke.spec.ts).
const video = (id: string, season: number, episode: number) => ({
  id: `${id}:${season}:${episode}`,
  title: `Part ${season}.${episode}`,
  season,
  episode,
  released: "2020-01-01T00:00:00.000Z",
});
const season = (id: string, n: number, episodes: number) => Array.from({ length: episodes }, (_, i) => video(id, n, i + 1));

const SERIES = [
  // Thirty seasons of three episodes, the second one of 24, and two extras.
  {
    id: "tt3000",
    name: "Long Show",
    videos: [
      ...season("tt3000", 0, 2),
      ...Array.from({ length: 30 }, (_, i) => season("tt3000", i + 1, i === 1 ? 24 : 3)).flat(),
    ],
  },
  { id: "tt3001", name: "Short Show", videos: season("tt3001", 1, 5) },
  // One season that crossed a new year, and one only announced.
  {
    id: "tt3003",
    name: "Coming Show",
    videos: [
      video("tt3003", 1, 1),
      { ...video("tt3003", 1, 2), released: "2021-02-01T00:00:00.000Z" },
      { ...video("tt3003", 2, 1), released: "2099-03-05T00:00:00.000Z" },
    ],
  },
  // Some anime add-ons number no seasons at all.
  { id: "tt3002", name: "Loose Show", videos: season("tt3002", 0, 5) },
];

async function openTitle(page: Page, name: string, touch = false) {
  await page.route(/^https?:\/\/(?!127\.0\.0\.1|localhost)/, async (route) => {
    const url = new URL(route.request().url());
    if (url.hostname !== "v3-cinemeta.strem.io") return route.abort();
    const about = ({ id, name }: { id: string; name: string }) => ({ id, name, type: "series", releaseInfo: "2020", genres: ["Drama"] });
    if (url.pathname.endsWith("/manifest.json"))
      return route.fulfill({
        json: {
          id: "com.linvo.cinemeta",
          version: "3.0.0",
          name: "Cinemeta",
          resources: ["catalog", "meta"],
          types: ["series"],
          catalogs: [{ type: "series", id: "top", name: "Popular" }],
        },
      });
    const id = url.pathname.match(/\/meta\/series\/([^/]+)\.json$/)?.[1];
    const found = SERIES.find((s) => s.id === id);
    if (found) return route.fulfill({ json: { meta: { ...about(found), videos: found.videos, cast: [], director: [] } } });
    return route.fulfill({ json: { metas: SERIES.map(about) } });
  });
  await page.goto("/?seed");
  const felipe = page.getByRole("dialog", { name: "Who's watching?" }).getByRole("button", { name: /Felipe/ });
  await (touch ? felipe.tap() : felipe.click());
  await visit(page, name, touch);
}

async function visit(page: Page, name: string, touch = false) {
  const card = page.locator(`a.card[href="/detail/series/${SERIES.find((s) => s.name === name)!.id}"]`).first();
  await (touch ? card.tap() : card.click());
  await expect(episodes(page).first()).toBeVisible();
}

const area = (page: Page) => page.getByRole("region", { name: "Episodes" });
const episodes = (page: Page) => area(page).locator("li.ep-row");
const picker = (page: Page, now: string) => area(page).getByRole("button", { name: now, exact: true });
const choices = (page: Page) => page.getByRole("menu", { name: "Seasons" });
const choice = (page: Page, name: RegExp) => choices(page).getByRole("menuitemradio", { name });

/** All of `box` is inside the window. */
async function expectInWindow(page: Page, box: Locator) {
  const at = (await box.boundingBox())!;
  const window = page.viewportSize()!;
  expect(at.x).toBeGreaterThanOrEqual(0);
  expect(at.y).toBeGreaterThanOrEqual(0);
  expect(at.x + at.width).toBeLessThanOrEqual(window.width);
  expect(at.y + at.height).toBeLessThanOrEqual(window.height);
}

test("a season is picked from one button with the mouse", async ({ page }) => {
  await openTitle(page, "Long Show");
  await picker(page, "Season 1").click();
  await expect(choices(page).getByRole("menuitemradio")).toHaveCount(31);
  await expect(choice(page, /^Season 1, 2020, 3 episodes$/)).toHaveAttribute("aria-checked", "true");
  await expect(choices(page).getByRole("menuitemradio").last()).toHaveAccessibleName("Extras, 2 episodes");
  await expectInWindow(page, choices(page));
  await choice(page, /^Season 3,/).click();
  await expect(choices(page)).toHaveCount(0);
  await expect(picker(page, "Season 3")).toBeFocused();
  await expect(episodes(page)).toHaveCount(3);
  await expect(episodes(page).first()).toContainText("Part 3.1");

  // A click beside the box only closes it: the episode under it doesn't start.
  await picker(page, "Season 3").click();
  await expect(choice(page, /^Season 3,/)).toBeFocused();
  const box = (await choices(page).boundingBox())!;
  await page.mouse.click(box.x + box.width + 60, box.y + 40);
  await expect(choices(page)).toHaveCount(0);
  await expect(page).toHaveURL(/\/detail\/series\/tt3000$/);
});

test("a season is picked from the keyboard", async ({ page }) => {
  await openTitle(page, "Long Show");
  await picker(page, "Season 1").focus();
  await page.keyboard.press("Enter");
  await expect(choice(page, /^Season 1,/)).toBeFocused();
  // The last of thirty-one: scrolled into the box, which is still inside the window.
  await page.keyboard.press("End");
  await expect(choice(page, /^Extras/)).toBeFocused();
  await expect(choice(page, /^Extras/)).toBeInViewport({ ratio: 1 });
  await expectInWindow(page, choices(page));
  // Esc leaves it as it was, on the button.
  await page.keyboard.press("Escape");
  await expect(choices(page)).toHaveCount(0);
  await expect(picker(page, "Season 1")).toBeFocused();
  await page.keyboard.press("ArrowDown");
  await expect(choice(page, /^Season 1,/)).toBeFocused();
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  await expect(picker(page, "Season 2")).toBeFocused();
  await expect(episodes(page).first()).toContainText("Part 2.1");
  // Tab leaves the list and closes it.
  await page.keyboard.press("Enter");
  await expect(choice(page, /^Season 2,/)).toBeFocused();
  await page.keyboard.press("Tab");
  await expect(choices(page)).toHaveCount(0);
  await expect(area(page).getByRole("button", { name: "Mark season as seen" })).toBeFocused();
});

test("each season says its years, and one still to come says the day", async ({ page }) => {
  await openTitle(page, "Coming Show");
  await picker(page, "Season 1").click();
  await expect(choice(page, /^Season 1, 2020–2021, 2 episodes$/)).toBeVisible();
  await expect(choice(page, /^Season 2, Coming Mar 5, 2099$/)).toBeVisible();
});

test("a list too long for its box ends in the middle of a season", async ({ page }) => {
  await openTitle(page, "Long Show");
  await picker(page, "Season 1").click();
  await expect(choice(page, /^Season 1,/)).toBeFocused();
  // The box and its rows in one go: it grows a little as it opens.
  const shown = await choices(page).evaluate((box) => {
    const end = box.getBoundingClientRect().bottom;
    const rows = [...box.querySelectorAll("[role=menuitemradio]")].map((e) => e.getBoundingClientRect());
    const cut = rows.find((r) => r.top < end && r.bottom > end)!;
    return (end - cut.top) / cut.height;
  });
  expect(shown).toBeCloseTo(0.5, 1);
});

test("the box opens upwards when the window ends right below its button", async ({ page }) => {
  await page.setViewportSize({ width: 960, height: 600 });
  await openTitle(page, "Long Show");
  const button = picker(page, "Season 1");
  // Opened from the keyboard: a click may scroll the button away from the edge first.
  await button.evaluate((el) => {
    scrollTo(0, el.getBoundingClientRect().bottom + scrollY - innerHeight + 30);
    el.focus({ preventScroll: true });
  });
  await page.keyboard.press("Enter");
  await expect(choice(page, /^Season 1,/)).toBeFocused();
  await expectInWindow(page, choices(page));
  expect((await choices(page).boundingBox())!.y).toBeLessThan((await button.boundingBox())!.y);
});

test("a long season shows a part around where the person is, and all of it on request", async ({ page }) => {
  await openTitle(page, "Long Show");
  await picker(page, "Season 1").click();
  await choice(page, /^Season 2, 2020, 24 episodes$/).click();
  await expect(episodes(page)).toHaveCount(10);
  await area(page).getByRole("button", { name: "Show all 24 episodes" }).click();
  await expect(episodes(page)).toHaveCount(24);
  await expect(area(page).getByRole("button", { name: "Show all 24 episodes" })).toHaveCount(0);
  // The keyboard goes on from the first of the ones that were hidden.
  await expect(episodes(page).nth(10).locator(".ep")).toBeFocused();

  // Seen up to the 12th, with season 1 whole.
  await episodes(page).nth(11).hover();
  await episodes(page).nth(11).getByRole("button", { name: "Mark episode 12 as seen" }).click();
  await area(page).getByRole("button", { name: "Mark them too" }).click();
  await picker(page, "Season 2").click();
  await expect(choice(page, /^Season 1, 2020, 3 episodes, All seen$/)).toBeVisible();
  await expect(choice(page, /^Season 2, 2020, 12 of 24 seen$/)).toHaveAttribute("aria-checked", "true");
  await page.keyboard.press("Escape");

  // Opened again: on that season, from the last episode seen, with the next one in sight.
  await page.getByRole("link", { name: "Home", exact: true }).first().click();
  await visit(page, "Long Show");
  await expect(picker(page, "Season 2")).toBeVisible();
  await expect(episodes(page).first()).toContainText("Part 2.12");
  await expect(episodes(page).nth(1)).toContainText("Part 2.13");
  await area(page).getByRole("button", { name: "Show all 24 episodes" }).click();
  await expect(episodes(page)).toHaveCount(24);
  await expect(episodes(page).first().locator(".ep")).toBeFocused();
});

test("a series with one season, or none numbered, has a heading and nothing to open", async ({ page }) => {
  await openTitle(page, "Short Show");
  await expect(area(page).getByRole("heading", { name: "Season 1", exact: true })).toBeVisible();
  await expect(picker(page, "Season 1")).toHaveCount(0);
  await page.getByRole("link", { name: "Home", exact: true }).first().click();
  await visit(page, "Loose Show");
  await expect(area(page).getByRole("heading", { name: "Episodes", exact: true })).toBeVisible();
});

test("in the player the seasons open over the episodes, and Esc closes them first", async ({ page }) => {
  await openTitle(page, "Long Show");
  // Not Watch: the mock has its first series half way through the third episode.
  await episodes(page).first().locator(".ep").click();
  await expect(page.getByRole("button", { name: "Pause" })).toBeVisible();
  await page.getByRole("button", { name: "Episodes", exact: true }).click();
  const panel = page.getByRole("dialog", { name: "Episodes" });
  await expect(panel.locator('[aria-current="true"]')).toBeFocused();
  // Up from the first episode: the close button, then the season's.
  await page.keyboard.press("ArrowUp");
  await page.keyboard.press("ArrowUp");
  await expect(panel.getByRole("button", { name: "Season 1", exact: true })).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(choice(page, /^Season 1,/)).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(choices(page)).toHaveCount(0);
  await expect(panel).toBeVisible();
  await expect(panel.getByRole("button", { name: "Season 1", exact: true })).toBeFocused();
  // Left and Right on the button step through the seasons without opening the list.
  await page.keyboard.press("ArrowRight");
  await expect(panel.getByRole("button", { name: "Season 2", exact: true })).toBeFocused();
  await expect(panel.locator("ol > li")).toHaveCount(24);
  await page.keyboard.press("Enter");
  await page.keyboard.press("ArrowDown");
  // No seeking behind the open list.
  await page.keyboard.press("ArrowRight");
  await expect(choice(page, /^Season 3,/)).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(panel.getByRole("button", { name: "Part 3.1" })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(panel).toHaveCount(0);
  await expect(page).toHaveURL(/\/player/);
  await expect(page.getByRole("button", { name: "Pause" })).toBeVisible();
});

test.describe("on a phone", () => {
  const { defaultBrowserType: _, ...phone } = devices["Pixel 7"];
  test.use(phone);

  test("the seasons come up from the bottom in rows a thumb can hit", async ({ page }) => {
    await openTitle(page, "Long Show", true);
    await picker(page, "Season 1").tap();
    const sheet = page.getByRole("dialog", { name: "Seasons" });
    await expect(sheet).toBeVisible();
    const row = choice(page, /^Season 4,/);
    // Once it has come up: against the bottom edge, over the navigation bar.
    await expect.poll(async () => {
      const at = (await choices(page).boundingBox())!;
      return Math.round(at.y + at.height);
    }).toBe(page.viewportSize()!.height);
    expect(Math.round((await row.boundingBox())!.height)).toBeGreaterThanOrEqual(44);
    await row.tap();
    await expect(sheet).toHaveCount(0);
    await expect(episodes(page).first()).toContainText("Part 4.1");
    // A tap above the sheet closes it and does nothing else.
    await picker(page, "Season 4").tap();
    await expect(sheet).toBeVisible();
    await page.touchscreen.tap(200, 60);
    await expect(sheet).toHaveCount(0);
    await expect(picker(page, "Season 4")).toBeVisible();
    await expect(page).toHaveURL(/\/detail\/series\/tt3000$/);
  });

  test("the sheet is pulled down by its head to close; a short pull puts it back", async ({ page }) => {
    await openTitle(page, "Long Show", true);
    await picker(page, "Season 1").tap();
    const sheet = page.getByRole("dialog", { name: "Seasons" });
    const title = sheet.getByText("Seasons", { exact: true });
    const bottom = async () => Math.round((await choices(page).boundingBox())!.y + (await choices(page).boundingBox())!.height);
    await expect.poll(bottom).toBe(page.viewportSize()!.height);
    const at = (await title.boundingBox())!;
    const pull = async (by: number) => {
      await page.mouse.move(at.x + 10, at.y + 10);
      await page.mouse.down();
      await page.mouse.move(at.x + 10, at.y + 10 + by, { steps: 5 });
      // Held a moment: how far it went decides, not how fast.
      await page.waitForTimeout(300);
      await page.mouse.up();
    };
    await pull(60);
    await expect.poll(bottom).toBe(page.viewportSize()!.height);
    await expect(sheet).toBeVisible();
    await pull(300);
    await expect(sheet).toHaveCount(0);
    await expect(picker(page, "Season 1")).toBeVisible();
  });
});
