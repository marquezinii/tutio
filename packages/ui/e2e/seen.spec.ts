import { expect, test, type Page } from "@playwright/test";

// What was seen, at a glance (R-LIB-11, R-LIB-12): the check on the posters, "Hide what I've
// seen" and the library's two filters. `?seen=` says which titles the first profile has seen.
const PER_PAGE = 8;
const titles = (type: string, skip = 0) =>
  Array.from({ length: PER_PAGE }, (_, i) => ({
    id: `tt${type === "movie" ? 100 : 200}${skip + i}`,
    type,
    name: `${type === "movie" ? "Film" : "Show"} ${skip + i + 1}`,
    releaseInfo: "2024",
    genres: ["Drama", "Family"],
    background: "data:image/gif;base64,R0lGODlhAQABAAAAACw=",
  }));
const films = (from: number, to: number) =>
  Array.from({ length: to - from + 1 }, (_, i) => `tt100${from + i - 1}`).join(",");
const episodesOf = (id: string) =>
  [1, 2].map((n) => ({ id: `${id}:1:${n}`, title: `Part ${n}`, season: 1, episode: n, released: "2024-01-01T00:00:00.000Z" }));

/** The app with `seen` already seen; Explore's film list has `pages` pages of eight. */
async function open(page: Page, seen: string, { pages = 1 } = {}) {
  await page.route(/^https?:\/\/(?!127\.0\.0\.1|localhost)/, async (route) => {
    const url = new URL(route.request().url());
    const json = (body: unknown) => route.fulfill({ json: body });
    if (url.hostname !== "v3-cinemeta.strem.io") return route.abort();
    const path = decodeURIComponent(url.pathname);
    const extra = [{ name: "search" }, { name: "skip" }, { name: "genre", options: ["Drama"] }];
    if (path.endsWith("/manifest.json"))
      return json({
        id: "com.linvo.cinemeta",
        version: "3.0.0",
        name: "Cinemeta",
        resources: ["catalog", "meta"],
        types: ["movie", "series"],
        idPrefixes: ["tt"],
        catalogs: [
          { type: "movie", id: "top", name: "Popular", extra },
          { type: "series", id: "top", name: "Popular", extra },
          { type: "movie", id: "imdbRating", name: "Featured", extra },
        ],
      });
    const catalog = path.match(/\/catalog\/(movie|series)\//);
    if (catalog) {
      const skip = Number(path.match(/skip=(\d+)/)?.[1] ?? 0);
      return json({ metas: skip < pages * PER_PAGE ? titles(catalog[1], skip) : [] });
    }
    const meta = path.match(/\/meta\/(movie|series)\/([^/]+)\.json$/);
    if (meta) {
      const found = titles(meta[1]).find((m) => m.id === meta[2]) ?? titles(meta[1])[0];
      return json({ meta: { ...found, videos: meta[1] === "series" ? episodesOf(found.id) : [] } });
    }
    return json({});
  });
  await page.goto(`/?seed&seen=${seen}`);
  await page.getByRole("dialog", { name: "Who's watching?" }).getByRole("button", { name: /Felipe/ }).click();
  await expect(page.locator("a.card").first()).toBeVisible();
}

const nav = (page: Page, name: string) => page.getByRole("link", { name, exact: true }).first().click();
const row = (page: Page, title: string) => page.locator(".shelf").filter({ has: page.getByRole("heading", { name: title }) });
/** The page's last row: rows are built only as they come near the screen. */
async function lastRow(page: Page, title: string) {
  await expect(async () => {
    await page.evaluate(() => scrollTo(0, document.body.scrollHeight));
    await expect(row(page, title)).toBeVisible({ timeout: 500 });
  }).toPass({ timeout: 10_000 });
  return row(page, title);
}

async function hideSeen(page: Page) {
  await nav(page, "Settings");
  const hide = page.getByRole("checkbox", { name: /Hide what I've seen/ });
  await hide.focus();
  await page.keyboard.press("Space");
  await expect(hide).toBeChecked();
}

test("a film already seen says so on its poster, and one marked now at once", async ({ page }) => {
  await open(page, "tt1000");
  const top = row(page, "Top 10 movies");
  await expect(top.getByRole("link", { name: "Number 1: Film 1, Seen" })).toBeVisible();
  await expect(top.getByRole("link", { name: "Number 2: Film 2", exact: true })).toBeVisible();
  await top.getByRole("link", { name: "Number 2: Film 2" }).click();
  await page.getByRole("button", { name: "Mark as seen" }).click();
  await page.goBack();
  await expect(top.getByRole("link", { name: "Number 2: Film 2, Seen" })).toBeVisible();
});

test("hidden, what was seen leaves Home's highlights and rows but the Top 10", async ({ page }) => {
  await open(page, films(1, 3));
  await hideSeen(page);
  await nav(page, "Home");
  await expect(page.getByRole("button", { name: "Featured 1: Film 4" })).toBeVisible();
  const rated = await lastRow(page, "Top rated movies");
  await expect(rated.getByRole("link", { name: /Film 4/ })).toBeVisible();
  await expect(rated.getByRole("link", { name: /Film [123]\b/ })).toHaveCount(0);
  await expect(row(page, "Top 10 movies").getByRole("link", { name: "Number 1: Film 1, Seen" })).toBeVisible();
});

test("a row with everything seen takes no place", async ({ page }) => {
  await open(page, films(1, 8));
  await lastRow(page, "Top rated movies");
  await hideSeen(page);
  await nav(page, "Home");
  await expect(row(page, "Top 10 movies")).toBeVisible();
  // Every row was built and asked for: that one had nothing left to show.
  await expect(async () => {
    await page.evaluate(() => scrollTo(0, document.body.scrollHeight));
    await expect(page.locator(".slot:not(.mounted)")).toHaveCount(0, { timeout: 500 });
  }).toPass({ timeout: 10_000 });
  await expect(row(page, "Top rated movies")).toHaveCount(0);
});

// A film finished from the highlights: going back, it isn't there for a moment and then gone.
test("going back to Home, what was just seen is already out of the highlights", async ({ page }) => {
  await open(page, "tt1000");
  await hideSeen(page);
  await nav(page, "Home");
  await expect(page.getByRole("button", { name: "Featured 1: Film 2" })).toBeVisible();
  await row(page, "Top 10 movies").getByRole("link", { name: "Number 2: Film 2" }).click();
  await page.getByRole("button", { name: "Mark as seen" }).click();
  await expect(page.getByRole("button", { name: "Seen", exact: true })).toBeVisible();
  await page.evaluate(() => {
    const shown = new Set<string>();
    Object.assign(window, { shown });
    new MutationObserver(() => {
      for (const b of document.querySelectorAll(".hero button")) shown.add(b.getAttribute("aria-label") ?? "");
    }).observe(document.body, { childList: true, subtree: true, attributes: true });
  });
  await page.goBack();
  await expect(page.getByRole("button", { name: "Featured 1: Film 3" })).toBeVisible();
  const shown = await page.evaluate(() => [...(window as unknown as { shown: Set<string> }).shown]);
  expect(shown.filter((name) => /Film 2\b/.test(name))).toEqual([]);
});

// Children watch the same film again and again, and the switch on this device is a grown-up's.
test("a kids profile keeps what it has seen, and isn't offered to hide it", async ({ page }) => {
  await open(page, "tt1000");
  await hideSeen(page);
  await page.getByRole("button", { name: /^Profile: Felipe/ }).click();
  await page.getByRole("menuitemradio", { name: /Bia/ }).click();
  const first = row(page, "Top 10 movies").getByRole("link", { name: "Number 1: Film 1", exact: true });
  await first.click();
  await page.getByRole("button", { name: "Mark as seen" }).click();
  await expect(page.getByRole("button", { name: "Seen", exact: true })).toBeVisible();
  await nav(page, "Discover");
  await nav(page, "Explore");
  await expect(page.locator(".poster-grid").getByRole("link", { name: /Film 1\b.*Seen/ })).toBeVisible();
  await nav(page, "Settings");
  await expect(page.getByRole("checkbox", { name: "Show subtitles" })).toBeVisible();
  await expect(page.getByRole("checkbox", { name: /Hide what I've seen/ })).toHaveCount(0);
});

test("Explore leaves out what was seen, says so and shows it when asked", async ({ page }) => {
  await open(page, films(1, 8), { pages: 2 });
  await hideSeen(page);
  await nav(page, "Discover");
  await nav(page, "Explore");
  const grid = page.locator(".poster-grid");
  // The whole first page was seen: the next one comes by itself.
  await expect(grid.getByRole("link", { name: /Film 9/ })).toBeVisible();
  await expect(grid.getByRole("link", { name: /Film 1\b/ })).toHaveCount(0);
  await expect(page.getByText("That's everything: 8 titles.")).toBeVisible();
  await expect(page.getByText("Titles you've seen are hidden")).toBeVisible();
  await page.getByRole("button", { name: "Show them" }).click();
  await expect(grid.getByRole("link", { name: "Film 1, Seen", exact: true })).toBeVisible();
  await expect(page.getByText("That's everything: 16 titles.")).toBeVisible();
  await page.getByRole("button", { name: "Hide them" }).click();
  await expect(grid.getByRole("link", { name: /Film 1\b/ })).toHaveCount(0);
  // Search still finds it.
  await page.keyboard.press("Control+k");
  await page.getByRole("textbox", { name: "Search" }).fill("Film");
  await expect(page.locator("main, .page").getByRole("link", { name: /Film 1\b.*Seen/ }).first()).toBeVisible();
});

// Six pages in a row already seen: it stops asking the add-on by itself, but that isn't the end.
test("after many seen titles in a row Explore offers to keep looking", async ({ page }) => {
  await open(page, films(1, 7 * PER_PAGE), { pages: 8 });
  await hideSeen(page);
  await nav(page, "Discover");
  await nav(page, "Explore");
  await expect(page.getByText("Many titles in a row that you've already seen.")).toBeVisible();
  await expect(page.getByText(/everything/)).toHaveCount(0);
  await page.getByRole("button", { name: "Keep looking" }).focus();
  await page.keyboard.press("Enter");
  // The button is gone: the first title found has the focus.
  await expect(page.locator(".poster-grid").getByRole("link", { name: "Film 57" })).toBeFocused();
  await expect(page.getByText("That's everything: 8 titles.")).toBeVisible();
});

test("the library tells what is left to watch from what was seen", async ({ page }) => {
  await open(page, "tt1000,tt2000:1:1,tt2000:1:2");
  for (const n of [1, 2]) {
    await row(page, "Top 10 movies").getByRole("link", { name: `Number ${n}: Film ${n}` }).click();
    // Home's highlight has a Library button too.
    await expect(page.getByRole("button", { name: "Lists", exact: true })).toBeVisible();
    const save = page.getByRole("button", { name: "Library", exact: true });
    if ((await save.getAttribute("aria-pressed")) !== "true") await save.click();
    await page.goBack();
  }
  await nav(page, "Library");
  const grid = page.locator(".poster-grid");
  const seen = grid.getByRole("link", { name: /Film 1\b.*Seen/ });
  const left = grid.getByRole("link", { name: /Film 2/ });
  await expect(seen).toBeVisible();
  await expect(left).toBeVisible();
  await page.getByRole("button", { name: "To watch" }).click();
  await expect(seen).toHaveCount(0);
  await expect(left).toBeVisible();
  await page.getByRole("button", { name: "Seen", exact: true }).click();
  await expect(seen).toBeVisible();
  await expect(left).toHaveCount(0);
  // "All" is on alone, and puts every choice back; so does the choice itself, pressed again.
  const all = page.getByRole("button", { name: "All", exact: true });
  await expect(all).toHaveAttribute("aria-pressed", "false");
  await all.click();
  await expect(left).toBeVisible();
  await expect(seen).toBeVisible();
  await expect(all).toHaveAttribute("aria-pressed", "true");
  await page.getByRole("button", { name: "To watch" }).click();
  await page.getByRole("button", { name: "To watch" }).click();
  await expect(seen).toBeVisible();
});

test("a title taken out of the history isn't seen in the library any more", async ({ page }) => {
  await open(page, "");
  await row(page, "Top 10 movies").getByRole("link", { name: "Number 1: Film 1" }).click();
  await expect(page.getByRole("button", { name: "Lists", exact: true })).toBeVisible();
  await page.getByRole("button", { name: "Library", exact: true }).click();
  await page.getByRole("button", { name: "Mark as seen" }).click();
  await page.goBack();
  await nav(page, "Library");
  const film = page.locator(".poster-grid").getByRole("link", { name: /Film 1\b/ });
  await expect(film).toHaveAccessibleName(/Seen/);
  await page.getByRole("button", { name: "Watch history" }).click();
  await page.getByRole("button", { name: "Remove Film 1 from history" }).click();
  await page.getByRole("button", { name: "Remove", exact: true }).click();
  await expect(page.getByRole("button", { name: "Remove Film 1 from history" })).toHaveCount(0);
  await page.locator(".sources").getByRole("button", { name: "Library", exact: true }).click();
  await expect(film).toBeVisible();
  await expect(film).not.toHaveAccessibleName(/Seen/);
});
