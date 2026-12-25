import { devices, expect, test, type Page } from "@playwright/test";
import { series, webVersion } from "./web";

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

/** A weekly season: the first and third are out, the second is dated next week. */
const WEEKLY = [
  { id: "tt7100:1:1", title: "One", season: 1, episode: 1, released: iso(-14) },
  { id: "tt7100:1:2", title: "Two", season: 1, episode: 2, released: iso(7) },
  { id: "tt7100:1:3", title: "Three", season: 1, episode: 3, released: iso(-1) },
  { id: "tt7100:1:4", title: "Three and a half", season: 1, episode: 4 },
  { id: "tt7100:2:1", title: "Four", season: 2, episode: 1, released: iso(30) },
];

test("marking a season as seen leaves out what hasn't come out", async ({ page }) => {
  await home(page, { about: { videos: WEEKLY } });
  await open(page, SERIES);
  const rows = page.locator("ol > li");
  // Nor does "the ones before" offer it.
  await rows.nth(2).hover();
  await page.getByRole("button", { name: "Mark episode 3 as seen" }).click();
  await expect(page.locator(".earlier")).toContainText("The episode before this one");
  await page.getByRole("button", { name: "Mark season as seen" }).click();
  await expect(rows.nth(0)).toHaveClass(/\bseen\b/);
  await expect(rows.nth(1)).not.toHaveClass(/\bseen\b/);
  // One with no date after the one still to come isn't out either.
  await expect(rows.nth(3)).not.toHaveClass(/\bseen\b/);
  await expect(page.getByRole("button", { name: "Unmark season" })).toBeVisible();
  // A season with nothing out has nothing to mark; a mark already there can still be taken off.
  await page.getByRole("button", { name: "Season 1", exact: true }).click();
  await page.getByRole("menuitemradio", { name: /^Season 2,/ }).click();
  await expect(rows).toHaveCount(1);
  await expect(page.getByRole("button", { name: /season( as seen)?$/i })).toHaveCount(0);
  await rows.first().hover();
  await page.getByRole("button", { name: "Mark episode 1 as seen" }).click();
  await page.getByRole("button", { name: "Unmark season" }).click();
  await expect(rows.first()).not.toHaveClass(/\bseen\b/);
});

test("picking sources by hand, Watch still means the episode to watch next", async ({ page }) => {
  await home(page);
  await page.getByRole("link", { name: "Settings" }).first().click();
  await page.getByRole("radio", { name: /^Manual/ }).click();
  await expect(page.getByRole("radio", { name: /^Manual/ })).toBeChecked();
  await page.getByRole("link", { name: "Home" }).first().click();
  // The mock has the series half way through its third episode; the two before it are seen.
  await open(page, SERIES);
  for (const n of [1, 2]) {
    await page.locator("ol > li").nth(n - 1).hover();
    await page.getByRole("button", { name: `Mark episode ${n} as seen` }).click();
  }
  await expect(page.getByRole("button", { name: "Resume 15:00" })).toBeVisible();
  await expect(page.locator(".progress")).toHaveText(/S1 E3\s*30:00 left/);
  await page.getByRole("button", { name: "Watch S1 E3" }).click();
  await expect(sources(page).getByRole("heading", { name: "Sources" })).toContainText("S1 E3, Three");
});

test("caught up with a series still coming out, Watch says when and starts nothing", async ({ page }) => {
  await home(page);
  await open(page, SERIES);
  for (const n of [1, 2, 3]) {
    await page.locator("ol > li").nth(n - 1).hover();
    await page.getByRole("button", { name: `Mark episode ${n} as seen` }).click();
  }
  await expect(page.locator(".main-acts").getByRole("button", { name: /^Coming \w+ \d+, \d{4}$/ })).toBeDisabled();
  await expect(page.getByRole("button", { name: "Watch S2 E1" })).toHaveCount(0);
});

test("a queued episode that isn't out opens the title's page, not the player", async ({ page, context }) => {
  const core = await webVersion(context);
  const show = series([
    { season: 1, episode: 1, released: iso(-7) },
    { season: 1, episode: 2, released: iso(7) },
  ]);
  core.answers.meta = show;
  core.answers.watched_for = ["tt5000:1:1"];
  core.answers.continue_watching = [
    { videoId: "tt5000:1:2", metaId: show.id, metaType: "series", name: show.name, positionSecs: 0, durationSecs: 0, updatedAt: 1 },
  ];
  await page.goto("/");
  const card = page.getByRole("link", { name: /Long Show/ }).first();
  await expect(card).toContainText(/Coming \w+ \d+, \d{4}/);
  await card.click();
  await expect(page).toHaveURL(/\/detail\/series\/tt5000\?video=/);
  await expect(page.locator(".main-acts").getByRole("button", { name: /^Coming / })).toBeDisabled();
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

  test("the lists panel doesn't grow under the bottom bar when the lists arrive", async ({ page, context }) => {
    const core = await webVersion(context);
    let answer = () => {};
    const held = new Promise<void>((r) => (answer = r));
    core.answers.lists_list = async () => {
      await held;
      return [0, 1, 2, 3, 4].map((i) => ({ uid: `l${i}`, name: `List ${i}`, items: 0 }));
    };
    await page.goto("/detail/movie/tt4000");
    const button = page.getByRole("button", { name: "Lists", exact: true });
    const bar = page.locator("nav.bottom");
    await expect(button).toBeVisible();
    // Room below the button for the panel while it loads, not for the panel with its lists.
    const at = (await button.boundingBox())!;
    const height = page.viewportSize()!.height - (await bar.boundingBox())!.y;
    await page.setViewportSize({ width: page.viewportSize()!.width, height: Math.round(at.y + at.height + 190 + height) });
    await button.tap();
    const panel = page.locator("#list-picker");
    await expect(panel).toContainText("…");
    answer();
    await expect(panel.getByRole("checkbox")).toHaveCount(5);
    await expect
      .poll(async () => {
        const [p, b] = [(await panel.boundingBox())!, (await bar.boundingBox())!];
        return p.y + p.height <= b.y;
      })
      .toBe(true);
  });
});

// The add-ons are asked as the page opens, so that Watch finds the sources there (R-PLAY-2).
test("a title's page asks for the sources of what Watch would play", async ({ page, context }) => {
  const core = await webVersion(context);
  const asked = () => core.asked.filter((a) => a.cmd === "prefetch_sources").map((a) => a.args);
  const show = series();
  core.answers.meta = show;
  core.answers.watched_for = ["tt5000:1:1"];
  await page.goto(`/detail/series/${show.id}`);
  await expect(page.getByRole("button", { name: "Watch S1 E2" })).toBeVisible();
  await expect.poll(asked).toEqual([{ kind: "series", id: "tt5000:1:2" }]);
  // Someone only passing by asks nothing.
  await page.goto("/");
  core.asked.length = 0;
  await page.goto(`/detail/series/${show.id}`);
  await expect(page.getByRole("button", { name: "Watch S1 E2" })).toBeVisible();
  await page.goBack();
  await page.waitForTimeout(1200);
  expect(asked()).toEqual([]);
});

test("a page with nothing to play yet, or whose sources are picked by hand, asks for none ahead", async ({ page, context }) => {
  const core = await webVersion(context);
  const asked = () => core.asked.filter((a) => a.cmd === "prefetch_sources");
  core.answers.meta = series([{ season: 1, episode: 1, released: iso(7) }]);
  await page.goto("/detail/series/tt5000");
  await expect(page.locator(".main-acts").getByRole("button", { name: /^Coming/ })).toBeDisabled();
  await page.waitForTimeout(1200);
  expect(asked()).toEqual([]);
  core.answers.meta = series();
  await page.goto("/detail/series/tt5000?pick=1");
  await expect.poll(() => core.asked.some((a) => a.cmd === "watched_for")).toBe(true);
  await page.waitForTimeout(1200);
  expect(asked()).toEqual([]);
});
