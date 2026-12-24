import { devices, expect, test, type Page } from "@playwright/test";

// The page of a movie or series: what it shows of the title, and the way to its sources.
// The titles come from a small fixed Cinemeta (`about` changes what it says of one).

const DAY = 86_400_000;
const iso = (days: number) => new Date(Date.now() + days * DAY).toISOString();
const MOVIE = { id: "tt7000", type: "movie", name: "Bad Day", releaseInfo: "2026", runtime: "103 min", genres: ["Action", "Comedy"], imdbRating: "6.4", description: "A mother keeps a promise." };
const SERIES = { id: "tt7100", type: "series", name: "Long Run", releaseInfo: "2020-2024", runtime: "49 min", genres: ["Drama"], description: "Five friends run." };
const EPISODES = [
  { id: "tt7100:0:1", title: "Making of", season: 0, episode: 1, released: iso(-900) },
  { id: "tt7100:1:1", title: "One", season: 1, episode: 1, released: iso(-800) },
  { id: "tt7100:1:2", title: "Two", season: 1, episode: 2, released: iso(-790) },
  { id: "tt7100:1:3", title: "Three", season: 1, episode: 3, released: iso(-780) },
  { id: "tt7100:2:1", title: "Four", season: 2, episode: 1, released: iso(20) },
];
const LONG = "One promise, one city and one very long day. ".repeat(30).trim();

/** Black letters with a wide transparent margin on the left, drawn where the test runs. */
const blackLogo = (page: Page) =>
  page.evaluate(() => {
    const c = document.createElement("canvas");
    [c.width, c.height] = [400, 100];
    c.getContext("2d")!.fillRect(200, 20, 200, 60);
    return c.toDataURL("image/png").split(",")[1];
  });

interface Options {
  about?: Record<string, unknown>;
  /** The title's page waits for this before its answer. */
  hold?: Promise<void>;
  /** The logo's site lets only another site read it (Playwright adds the header itself when it is missing). */
  noCors?: boolean;
}

/** The home, with one movie and one series in it. */
async function home(page: Page, { about = {}, hold, noCors }: Options = {}) {
  let logo = "";
  await page.route(/^https?:\/\/(?!127\.0\.0\.1|localhost)/, async (route) => {
    const url = new URL(route.request().url());
    if (url.hostname === "logos.test")
      return route.fulfill({ contentType: "image/png", body: Buffer.from(logo, "base64"), headers: { "access-control-allow-origin": noCors ? "https://elsewhere.test" : "*" } });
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
          catalogs: ["movie", "series"].map((type) => ({ type, id: "top", name: "Popular", extra: [] })),
        },
      });
    if (path.includes("/meta/")) {
      await hold;
      const title = path.includes("/meta/movie/") ? MOVIE : SERIES;
      return route.fulfill({ json: { meta: { ...title, videos: title === SERIES ? EPISODES : [], cast: [], director: [], trailerStreams: [{ ytId: "firstTrail1" }], ...about } } });
    }
    return route.fulfill({ json: { metas: [MOVIE, SERIES].filter((m) => path.includes(`/catalog/${m.type}/`)) } });
  });
  await page.goto("/?seed");
  logo = await blackLogo(page);
  await page.getByRole("dialog", { name: "Who's watching?" }).getByRole("button", { name: /Felipe/ }).click();
}

const open = (page: Page, title: { type: string; id: string }) => page.locator(`a.card[href="/detail/${title.type}/${title.id}"]`).first().click();
const sources = (page: Page) => page.getByRole("region", { name: "Sources" });

test("a black logo is turned light and lines up with the text under it", async ({ page }) => {
  await home(page, { about: { logo: "https://logos.test/black.png" } });
  await open(page, MOVIE);
  const logo = page.getByRole("heading", { name: "Bad Day", level: 1 }).getByRole("img");
  await expect(logo).toHaveCSS("opacity", "1");
  await expect(logo).toHaveCSS("filter", /invert\(1\)/);
  // The empty left half and the margins above and below are gone: what is drawn is 200×60.
  const box = (await logo.boundingBox())!;
  expect(box.width / box.height).toBeCloseTo(200 / 60, 1);
});

test("a logo whose site doesn't let it be read still shows, as it is", async ({ page }) => {
  await home(page, { about: { logo: "https://logos.test/black.png" }, noCors: true });
  await open(page, MOVIE);
  const logo = page.getByRole("heading", { name: "Bad Day", level: 1 }).getByRole("img");
  await expect(logo).toHaveCSS("opacity", "1");
  await expect(logo).not.toHaveCSS("filter", /invert/);
});

test("the facts read as a person would say them", async ({ page }) => {
  await home(page);
  await open(page, MOVIE);
  await expect(page.locator(".facts")).toHaveText(/6\.4\s*2026\s*1h 43m\s*Movie\s*Action, Comedy/);
  await page.goBack();
  await open(page, SERIES);
  // Extras aren't a season.
  await expect(page.locator(".facts")).toHaveText(/2020–2024\s*2 seasons\s*49 min\s*Drama/);
});

test("a long synopsis is cut and leaves Watch in sight", async ({ page }) => {
  await page.setViewportSize({ width: 1024, height: 680 });
  await home(page, { about: { description: LONG } });
  await open(page, MOVIE);
  const watch = page.getByRole("button", { name: "Watch", exact: true });
  await expect(watch).toBeInViewport({ ratio: 1 });
  const synopsis = page.locator("p.desc");
  const cut = (await synopsis.boundingBox())!.height;
  await page.getByRole("button", { name: "Read more" }).click();
  expect((await synopsis.boundingBox())!.height).toBeGreaterThan(cut * 2);
  await page.getByRole("button", { name: "Show less" }).click();
  expect((await synopsis.boundingBox())!.height).toBe(cut);
});

test("a short synopsis offers nothing to open", async ({ page }) => {
  await home(page);
  await open(page, MOVIE);
  await expect(page.locator("p.desc")).toBeVisible();
  await expect(page.getByRole("button", { name: "Read more" })).toHaveCount(0);
});

test("the round buttons say their name under the mouse and to the keyboard", async ({ page }) => {
  await home(page);
  await open(page, MOVIE);
  const seen = page.getByRole("button", { name: "Mark as seen" });
  const name = seen.locator("span");
  await expect(name).toHaveCSS("opacity", "0");
  await seen.hover();
  await expect(name).toHaveCSS("opacity", "1");
  await seen.click();
  await expect(page.getByRole("button", { name: "Seen", exact: true })).toHaveAttribute("aria-pressed", "true");
  await page.mouse.move(0, 0);
  await page.getByRole("button", { name: "Watch", exact: true }).focus();
  await page.keyboard.press("Tab");
  const library = page.getByRole("button", { name: "Library", exact: true });
  await expect(library).toBeFocused();
  await expect(library.locator("span")).toHaveCSS("opacity", "1");
});

test("the sources of the episode to watch open by hand, and Tutio takes over again", async ({ page }) => {
  await home(page);
  await open(page, SERIES);
  await expect(page.getByRole("button", { name: "Watch S1 E1" })).toBeVisible();
  await sources(page).getByRole("button", { name: "Pick a source myself" }).click();
  await expect(sources(page).getByRole("heading", { name: "Sources" })).toContainText("S1 E1, One");
  await expect(sources(page)).toBeFocused();
  await sources(page).getByRole("button", { name: "Let Tutio pick" }).click();
  await expect(sources(page).getByRole("heading")).toHaveCount(0);
  await expect(sources(page).getByRole("button", { name: "Pick a source myself" })).toBeFocused();
});

test("a series left in the middle of an episode says where, and can start it over", async ({ page }) => {
  await home(page);
  // The mock has the series half way through its third episode; the two before it are seen.
  await open(page, SERIES);
  for (const n of [1, 2]) {
    await page.locator("ol > li").nth(n - 1).hover();
    await page.getByRole("button", { name: `Mark episode ${n} as seen` }).click();
  }
  await expect(page.getByRole("button", { name: "Resume 15:00" })).toBeVisible();
  await expect(page.locator(".progress")).toHaveText(/S1 E3\s*30:00 left/);
  await page.getByRole("button", { name: "Watch from the start" }).click();
  await expect(page).toHaveURL(/\/player/);
});

test("an episode still to come says when", async ({ page }) => {
  await home(page);
  await open(page, SERIES);
  await page.getByRole("button", { name: "Season 1", exact: true }).click();
  await page.getByRole("menuitemradio", { name: /^Season 2,/ }).click();
  await expect(page.locator("ol > li").first()).toContainText(/Coming \w+ \d+, \d{4}/);
});

test("a title that takes long to answer can be left", async ({ page }) => {
  let answer = () => {};
  await home(page, { hold: new Promise((r) => (answer = r)) });
  await open(page, MOVIE);
  await expect(page.getByRole("status", { name: "Loading…" })).toBeVisible();
  await page.getByRole("button", { name: "Back" }).click();
  await expect(page).not.toHaveURL(/\/detail\//);
  answer();
});

test.describe("on a phone", () => {
  const { defaultBrowserType: _, ...phone } = devices["Pixel 7"];
  test.use(phone);

  test("the buttons keep their names in sight, icons in one line", async ({ page }) => {
    await home(page);
    await page.locator(`a.card[href="/detail/movie/${MOVIE.id}"]`).first().tap();
    const seen = page.getByRole("button", { name: "Mark as seen" });
    await expect(seen.locator("span")).toHaveCSS("opacity", "1");
    const tops = await page.locator(".more-acts svg").evaluateAll((all) => all.map((e) => Math.round(e.getBoundingClientRect().top)));
    expect(new Set(tops).size).toBe(1);
  });
});
