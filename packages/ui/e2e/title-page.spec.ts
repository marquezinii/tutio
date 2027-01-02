import { devices, expect, test, type BrowserContext, type Page } from "@playwright/test";
import { drop, EPISODES as FILMS, pause, series, silent, source, sourcesOf, tell, toCredits, webVersion, type Core } from "./web";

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
/** MOVIE as the core answers it. */
const FILM = { ...MOVIE, videos: [], cast: [], director: [], trailerStreams: [] };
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
/** What the page tells a screen reader it is. */
const said = (page: Page) => page.locator("p.said");
const row = (page: Page, n: number) => page.locator("ol > li").nth(n - 1);
const mark = async (page: Page, n: number) => {
  await row(page, n).hover();
  await page.getByRole("button", { name: `Mark episode ${n} as seen` }).click();
};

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

test("the name is written while the logo is on its way", async ({ page }) => {
  await home(page, { about: { logo: "https://logos.test/black.png" } });
  let answer = () => {};
  const held = new Promise<void>((r) => (answer = r));
  await page.route("https://logos.test/**", async (route) => (await held, route.fallback()));
  await open(page, MOVIE);
  const written = page.locator("h1 .written");
  await expect(written).toHaveText("Bad Day");
  await expect(written).toHaveCSS("opacity", "1");
  answer();
  await expect(page.getByRole("heading", { name: "Bad Day", level: 1 }).getByRole("img")).toHaveCSS("opacity", "1");
  await expect(written).toHaveCount(0);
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
  // Where Home's card is, with nothing marked as seen before it.
  await expect(page.getByRole("button", { name: "Resume 15:00" })).toBeVisible();
  await sources(page).getByRole("button", { name: "Pick a source myself" }).click();
  await expect(sources(page).getByRole("heading", { name: "Sources" })).toContainText("S1 E3, Three");
  await expect(sources(page)).toBeFocused();
  await sources(page).getByRole("button", { name: "Let Tutio pick" }).click();
  await expect(sources(page).getByRole("heading")).toHaveCount(0);
  await expect(sources(page).getByRole("button", { name: "Pick a source myself" })).toBeFocused();
});

test("a series left in the middle of an episode says where, and can start it over", async ({ page }) => {
  await home(page);
  // The mock has the series half way through its third episode, and the two before it unmarked.
  await open(page, SERIES);
  await expect(page.getByRole("button", { name: "Resume 15:00" })).toBeVisible();
  await expect(page.locator(".progress")).toHaveText(/S1 E3\s*30 min left/);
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
  const at = (await rows.nth(2).boundingBox())!.y;
  await page.getByRole("button", { name: "Mark episode 3 as seen" }).click();
  await expect(page.locator(".earlier")).toContainText("The episode before this one");
  // The list stays under the pointer.
  expect((await rows.nth(2).boundingBox())!.y).toBe(at);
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
  await page.getByRole("radio", { name: /^Let me choose/ }).click();
  await expect(page.getByRole("radio", { name: /^Let me choose/ })).toBeChecked();
  await page.getByRole("link", { name: "Home" }).first().click();
  // The mock has the series half way through its third episode, and the two before it unmarked.
  await open(page, SERIES);
  await expect(page.getByRole("button", { name: "Resume 15:00" })).toBeVisible();
  await expect(page.locator(".progress")).toHaveText(/S1 E3\s*30 min left/);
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

// Tutio left open, on a computer that sleeps: the day an episode comes out arrives by itself.
for (const where of ["Continue watching", "the title's page"]) {
  test(`left open, ${where} notices that an episode came out`, async ({ page, context }) => {
    await page.clock.install();
    const core = await webVersion(context);
    const show = series([
      { season: 1, episode: 1, released: iso(-7) },
      { season: 1, episode: 2, released: iso(2) },
    ]);
    core.answers.meta = show;
    core.answers.watched_for = ["tt5000:1:1"];
    core.answers.continue_watching = [
      { videoId: "tt5000:1:2", metaId: show.id, metaType: "series", name: show.name, positionSecs: 0, durationSecs: 0, updatedAt: 1 },
    ];
    const home = where === "Continue watching";
    await page.goto(home ? "/" : "/detail/series/tt5000");
    const said = home ? page.getByRole("link", { name: /Long Show/ }).first() : page.locator(".main-acts button").first();
    await expect(said).toContainText(/Coming \w+ \d+/);
    await page.clock.fastForward(3 * DAY);
    await expect(said).toContainText(home ? "Next episode" : "Watch S1 E2");
  });
}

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
  await expect(said(page)).toHaveText("Loading…");
  await page.getByRole("button", { name: "Back" }).click();
  await expect(page).not.toHaveURL(/\/detail\//);
  answer();
});

test("which title opened, or that it didn't, is said to a screen reader", async ({ page, context }) => {
  const core = await webVersion(context);
  let answer = () => {};
  const held = new Promise<void>((r) => (answer = r));
  core.answers.meta = async () => (await held, FILM);
  await page.goto(`/detail/movie/${MOVIE.id}`);
  await expect(said(page)).toHaveText("Loading…");
  answer();
  await expect(said(page)).toHaveText("Bad Day");
  core.answers.meta = () => {
    throw "request_failed: https://x: timed out";
  };
  await page.goto("/detail/movie/tt7001");
  await expect(said(page)).toHaveText("Couldn't open this title");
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

  test("the lists open as a sheet over the bottom bar, and a new one is made in it", async ({ page, context }) => {
    const core = await webVersion(context);
    let lists = [0, 1, 2, 3, 4].map((i) => ({ uid: `l${i}`, name: `List ${i}`, items: 0 }));
    let holding: string[] = [];
    let answer = () => {};
    const held = new Promise<void>((r) => (answer = r));
    core.answers.lists_list = async () => (await held, lists);
    core.answers.lists_with = () => holding;
    core.answers.list_create = ({ name }: { name: string }) => {
      const list = { uid: "new", name, items: 0 };
      lists = [...lists, list];
      return list;
    };
    core.answers.list_add = ({ uid }: { uid: string }) => void (holding = [...holding, uid]);
    await page.goto("/detail/movie/tt4000");
    const button = page.getByRole("button", { name: "Lists", exact: true });
    await button.tap();
    const sheet = page.getByRole("dialog", { name: "Save to a list" });
    await expect(sheet).toContainText("…");
    answer();
    const boxes = sheet.getByRole("checkbox");
    await expect(boxes).toHaveCount(5);
    await expect(boxes.first()).toBeInViewport({ ratio: 1 });
    // The last row can be reached: nothing of the page's is over it.
    await sheet.getByRole("button", { name: "New list" }).tap();
    const name = sheet.getByRole("textbox", { name: "New list" });
    await expect(name).toBeFocused();
    await name.fill("Sunday films");
    await sheet.getByRole("button", { name: "Create" }).tap();
    await expect(sheet.getByRole("checkbox", { name: "Sunday films" })).toBeChecked();
    // A tap on the dimmed page closes it, and the page is as it was.
    await page.touchscreen.tap(20, 20);
    await expect(sheet).toHaveCount(0);
    await expect(button).toBeFocused();
  });
});

// The saga a film is part of (R-DESC-12): the core decides the order and the next one, the page
// shows them.
test.describe("a film's saga", () => {
  const FILMS = ["The First", "The Second", "The Third", "The Fourth", "The Fifth", "The Sixth", "The Seventh", "The Eighth"].map((name, i) => ({
    ...MOVIE,
    id: `tt800${i + 1}`,
    name,
    releaseInfo: String(2001 + i),
    cast: [],
    director: [],
    videos: [],
    trailerStreams: [],
  }));
  const saga = (current: string, seen: string[], next: string | null) => ({ name: "The Long Road", parts: FILMS, current, seen, next });
  const row = (page: Page) => page.locator("section", { has: page.getByRole("heading", { name: /^The Long Road/ }) });
  const place = (page: Page, n: number) => row(page).getByRole("listitem").nth(n - 1);

  /** The page of the film in that place, with what the core says of its saga. */
  async function film(page: Page, context: BrowserContext, n: number, answer: unknown) {
    const core = await webVersion(context);
    core.answers.meta = ({ id }: { id: string }) => FILMS.find((f) => f.id === id);
    core.answers.saga = answer;
    await page.goto(`/detail/movie/${FILMS[n - 1].id}`);
    // The first page of a run: the server may still be building it.
    await expect(page.getByRole("heading", { name: FILMS[n - 1].name, level: 1 })).toBeVisible({ timeout: 20_000 });
    return core;
  }

  test("is there in order, with this film in the middle and the next one marked", async ({ page, context }) => {
    // Narrow enough for the row to have films past both edges.
    await page.setViewportSize({ width: 900, height: 700 });
    const core = await film(page, context, 5, saga("tt8005", ["tt8001"], "tt8006"));
    await expect(row(page).getByRole("heading")).toHaveText(/1\sof\s8\sseen/);
    await expect(row(page).getByRole("listitem")).toHaveCount(8);
    await expect(row(page).locator(".name")).toHaveText(FILMS.map((f) => f.name));
    expect(core.asked.filter((a) => a.cmd === "saga").map((a) => a.args)).toMatchObject([{ title: { kind: "movie", id: "tt8005" }, locale: "en" }]);

    // Seven links; this film's own poster isn't one.
    await expect(row(page).getByRole("listitem").getByRole("link")).toHaveCount(7);
    await expect(place(page, 5).getByRole("link")).toHaveCount(0);
    await expect(place(page, 5).locator('[aria-current="page"]')).toHaveCount(1);
    await expect(place(page, 5)).toContainText("This movie");
    await expect(place(page, 6)).toContainText("Next to watch");
    // What the drawing says, a screen reader hears.
    await expect(place(page, 1).getByRole("link")).toHaveAccessibleDescription("1 of 8, Seen, 2001");
    await expect(place(page, 6).getByRole("link")).toHaveAccessibleDescription("6 of 8, Next to watch");

    // The row opened on this film, and the page didn't move for it.
    expect(await page.evaluate(() => scrollY)).toBe(0);
    await place(page, 5).scrollIntoViewIfNeeded();
    const [shelf, here] = [(await row(page).boundingBox())!, (await place(page, 5).boundingBox())!];
    expect(Math.abs(here.x + here.width / 2 - (shelf.x + shelf.width / 2))).toBeLessThan(4);

    core.answers.saga = saga("tt8006", ["tt8001"], "tt8007");
    await place(page, 6).getByRole("link").click();
    await expect(page.getByRole("heading", { name: "The Sixth", level: 1 })).toBeVisible();
    await expect(place(page, 6)).toContainText("This movie");
  });

  test("moves its mark when a film is marked as seen", async ({ page, context }) => {
    const core = await film(page, context, 2, saga("tt8002", [], "tt8003"));
    await expect(row(page).getByRole("heading")).toHaveText(/8\smovies/);
    await expect(place(page, 3)).toContainText("Next to watch");
    core.answers.saga = saga("tt8002", ["tt8002", "tt8003"], "tt8004");
    await page.getByRole("button", { name: "Mark as seen" }).click();
    await expect(place(page, 4)).toContainText("Next to watch");
    await expect(place(page, 3)).not.toContainText("Next to watch");
    await expect(row(page).getByRole("heading")).toHaveText(/2\sof\s8\sseen/);
    // An answer that doesn't come leaves the row as it was.
    core.answers.saga = null;
    await page.getByRole("button", { name: "Seen", exact: true }).click();
    await expect.poll(() => core.asked.filter((a) => a.cmd === "saga").length).toBe(3);
    await expect(place(page, 4)).toContainText("Next to watch");
  });

  /** Scrolled down to "More like this", under where the saga goes; its first poster. */
  async function moreLikeThis(page: Page) {
    const poster = page.locator(".similar a.card").first();
    await page.locator(".similar").scrollIntoViewIfNeeded();
    await expect(poster).toBeVisible();
    await page.evaluate(() => scrollTo({ top: document.body.scrollHeight, behavior: "instant" }));
    await expect.poll(() => page.evaluate(() => scrollY)).toBeGreaterThan(0);
    return poster;
  }
  const others = (core: Core) => {
    core.answers.discover_catalogs = [{ transportUrl: "https://addon.example/manifest.json", addonName: "Films", type: "movie", id: "top", name: "Popular", genres: ["Action"] }];
    core.answers.catalog = [MOVIE, ...FILMS.slice(4)].map((f, i) => ({ id: i ? `tt900${i}` : f.id, type: "movie", name: `Similar ${i}` }));
  };

  test("comes in without moving the row being read under it", async ({ page, context }) => {
    let answer = () => {};
    const held = new Promise<void>((r) => (answer = r));
    const core = await webVersion(context);
    others(core);
    core.answers.meta = FILMS[2];
    core.answers.saga = async () => (await held, saga("tt8003", [], "tt8004"));
    await page.goto("/detail/movie/tt8003");
    const poster = await moreLikeThis(page);
    const at = (await poster.boundingBox())!.y;
    answer();
    await expect(row(page)).toBeAttached();
    // Its entrance is over.
    await expect(row(page).locator("..")).toHaveCSS("opacity", "1");
    expect(Math.abs((await poster.boundingBox())!.y - at)).toBeLessThan(2);
  });

  test("is there as it was when going back to the film", async ({ page, context }) => {
    const core = await webVersion(context);
    others(core);
    core.answers.meta = ({ id }: { id: string }) => FILMS.find((f) => f.id === id) ?? { ...FILMS[0], ...MOVIE };
    core.answers.saga = ({ title }: { title: { id: string } }) => (title.id === "tt8003" ? saga("tt8003", [], "tt8004") : null);
    await page.goto("/detail/movie/tt8003");
    await expect(row(page)).toBeAttached();
    const poster = await moreLikeThis(page);
    const at = (await poster.boundingBox())!.y;
    await poster.click();
    await expect(page.getByRole("heading", { name: MOVIE.name, level: 1 })).toBeVisible();
    // A film on its own doesn't get the row of the one before it.
    await expect.poll(() => core.asked.filter((a) => a.cmd === "saga").length).toBe(2);
    await expect(row(page)).toHaveCount(0);
    // Asked again, for what was seen meanwhile: the answer isn't what the page waits for.
    let answer = () => {};
    const held = new Promise<void>((r) => (answer = r));
    core.answers.saga = async () => (await held, saga("tt8003", ["tt8004"], "tt8005"));
    await page.goBack();
    await expect(place(page, 4)).toContainText("Next to watch");
    await expect.poll(async () => Math.abs((await poster.boundingBox())!.y - at)).toBeLessThan(2);
    answer();
    await expect(place(page, 5)).toContainText("Next to watch");
    expect(Math.abs((await poster.boundingBox())!.y - at)).toBeLessThan(2);
  });

  test("is not there for a film on its own, and a series never asks", async ({ page, context }) => {
    const core = await film(page, context, 1, null);
    await expect.poll(() => core.asked.filter((a) => a.cmd === "saga").length).toBe(1);
    await expect(row(page)).toHaveCount(0);
    core.asked.length = 0;
    core.answers.meta = series();
    core.answers.saga = saga("tt8001", [], "tt8002");
    await page.goto("/detail/series/tt5000");
    await expect(page.getByRole("button", { name: "Watch S1 E1" })).toBeVisible();
    await expect(row(page)).toHaveCount(0);
    expect(core.asked.filter((a) => a.cmd === "saga")).toEqual([]);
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

// Home's "Continue watching" and the title's page name the same episode (R-LIB-4, R-LIB-9).
test.describe("where the person is in a series", () => {
  const SEASONS = series([1, 2, 3].flatMap((season) => [1, 2, 3, 4].map((episode) => ({ season, episode, released: "2020-01-01T00:00:00.000Z" }))));
  const card = (videoId: string, positionSecs = 600) => ({ videoId, metaId: SEASONS.id, metaType: "series", name: SEASONS.name, positionSecs, durationSecs: 2700, updatedAt: 1 });
  const seasonOpen = (page: Page, n: number) => page.getByRole("button", { name: `Season ${n}`, exact: true });

  /** The page of a series left in `at`, with `marks` seen. */
  async function left(page: Page, context: BrowserContext, at: string | null, marks: string[] = []) {
    const core = await webVersion(context);
    core.answers.meta = SEASONS;
    core.answers.watched_for = marks;
    core.answers.continue_watching = at ? [card(at)] : [];
    core.answers.progress_get = ({ videoId }: { videoId: string }) => (videoId === at ? card(at) : null);
    await page.goto(`/detail/series/${SEASONS.id}`);
    return core;
  }

  test("is where Home has it, with nothing marked, behind the last one seen or watched again", async ({ page, context }) => {
    // Seasons 1 and 2 were seen somewhere else.
    const core = await left(page, context, "tt5000:3:2");
    await expect(page.locator(".progress")).toContainText("S3 E2");
    await expect(page.getByRole("button", { name: "Resume 10:00" })).toBeVisible();
    await expect(seasonOpen(page, 3)).toBeVisible();

    core.answers.watched_for = ["tt5000:3:3"];
    await page.reload();
    await expect(page.locator(".progress")).toContainText("S3 E2");

    core.answers.watched_for = SEASONS.videos.map((v) => v.id);
    await page.reload();
    await expect(page.locator(".progress")).toContainText("S3 E2");
    await expect(seasonOpen(page, 3)).toBeVisible();
  });

  test("moves on when that episode is marked, and back when it is unmarked", async ({ page, context }) => {
    await left(page, context, "tt5000:2:2");
    await expect(page.locator(".progress")).toContainText("S2 E2");
    // The ones around it leave Home's card where it is.
    await mark(page, 4);
    await expect(row(page, 4)).toHaveClass(/\bseen\b/);
    await expect(page.locator(".progress")).toContainText("S2 E2");
    await mark(page, 2);
    await expect(page.getByRole("button", { name: "Watch S3 E1" })).toBeVisible();
    await page.getByRole("button", { name: "Unmark episode 2 as seen" }).click();
    await expect(page.locator(".progress")).toContainText("S2 E2");
  });

  test("a mark that couldn't be saved leaves it where it was", async ({ page, context }) => {
    const core = await left(page, context, "tt5000:2:2");
    await expect(page.locator(".progress")).toContainText("S2 E2");
    core.answers.watched_set = () => {
      throw "storage_failed: disk full";
    };
    await mark(page, 2);
    await expect(page.locator(".toast")).toBeVisible();
    await expect(row(page, 2)).not.toHaveClass(/\bseen\b/);
    await expect(page.locator(".progress")).toContainText("S2 E2");
  });

  test("follows what another device watched, with the page open", async ({ page, context }) => {
    const core = await left(page, context, "tt5000:1:2", ["tt5000:1:1"]);
    await expect(page.getByRole("button", { name: "Resume 10:00" })).toBeVisible();
    // On the phone: the rest of that one, and the one after it.
    core.answers.watched_for = ["tt5000:1:1", "tt5000:1:2", "tt5000:1:3"];
    core.answers.continue_watching = [{ ...card("tt5000:1:4"), positionSecs: 0 }];
    core.answers.progress_get = null;
    await tell(page, "sync-changed");
    await expect(page.getByRole("button", { name: "Watch S1 E4" })).toBeVisible();
    await expect(page.getByRole("button", { name: /^Resume/ })).toHaveCount(0);
    await expect(row(page, 3)).toHaveClass(/\bseen\b/);
  });

  test("a season marked by a slip is taken back, without the marks that were there", async ({ page, context }) => {
    const core = await left(page, context, null, ["tt5000:1:1"]);
    await expect(row(page, 1)).toHaveClass(/\bseen\b/);
    await page.getByRole("button", { name: "Mark season as seen" }).click();
    await expect(page.locator("ol > li.seen")).toHaveCount(4);
    await expect(page.locator(".toast")).toContainText("3 episodes marked as seen");
    await page.locator(".toast").getByRole("button", { name: "Undo" }).click();
    await expect(page.locator("ol > li.seen")).toHaveCount(1);
    await expect(page.locator(".toast")).toHaveCount(0);
    const saves = core.asked.filter((a) => a.cmd === "watched_set").map((a) => [a.args.seen, (a.args.items as { itemId: string }[]).map((i) => i.itemId)]);
    expect(saves[1]).toEqual([false, ["tt5000:1:2", "tt5000:1:3", "tt5000:1:4"]]);

    // So are "the ones before", with their banner gone.
    await mark(page, 4);
    await page.getByRole("button", { name: "Mark them too" }).click();
    await expect(page.locator("ol > li.seen")).toHaveCount(4);
    await page.locator(".toast").getByRole("button", { name: "Undo" }).click();
    await expect(page.locator("ol > li.seen")).toHaveCount(2);
    await expect(page.locator(".earlier")).toHaveCount(0);
  });
});

// The list of sources, picked from by hand (R-PLAY-1).
test.describe("the list of sources", () => {
  const LONG_SEASON = series(Array.from({ length: 14 }, (_, i) => ({ season: 1, episode: i + 1, released: "2020-01-01T00:00:00.000Z" })));
  const link = (file: string, name = file) => ({ ...source(file).stream, name });
  const asked = (core: Core) => core.asked.filter((a) => a.cmd === "streams").map((a) => a.args.id);
  const pick = (page: Page, name: string | RegExp) => sources(page).getByRole("button", { name }).first();

  /** Tutio in manual mode; every video has two sources, of its own name. */
  async function manual(context: BrowserContext, show: object = series()) {
    const core = await webVersion(context, FILMS);
    core.answers.player_prefs_get = { sourceMode: "manual" };
    core.answers.meta = show;
    core.answers.streams = ({ id }: { id: string }) => [sourcesOf("Films", [link(id, "First"), link(id, "Second")])];
    return core;
  }

  test("beside the episodes, it stays in sight down a long season", async ({ page, context }) => {
    await page.setViewportSize({ width: 1280, height: 720 });
    await manual(context, LONG_SEASON);
    await page.goto(`/detail/series/${LONG_SEASON.id}`);
    await row(page, 12).scrollIntoViewIfNeeded();
    const at = await page.evaluate(() => scrollY);
    await row(page, 12).locator(".ep").click();
    await expect(pick(page, /^First/)).toBeInViewport();
    await expect(sources(page).getByRole("heading", { name: "Sources" })).toContainText("S1 E12");
    expect(await page.evaluate(() => scrollY)).toBe(at);
  });

  test("asked for in the address, it is what the page opens on", async ({ page, context }) => {
    await page.setViewportSize({ width: 1280, height: 720 });
    await manual(context, LONG_SEASON);
    await page.goto(`/detail/series/${LONG_SEASON.id}?video=tt5000%3A1%3A2&pick=1`);
    await expect(pick(page, /^First/)).toBeInViewport();
    await expect(sources(page)).toBeFocused();
  });

  test("is as it was on coming back from a source, and other tries don't pile up pages", async ({ page, context }) => {
    const core = await manual(context);
    await page.goto("/");
    core.answers.catalog = [{ id: "tt5000", type: "series", name: "Long Show" }];
    await page.reload();
    await page.getByRole("link", { name: /Long Show/ }).first().click();
    await row(page, 2).locator(".ep").click();
    await pick(page, /^First/).click();
    await expect(pause(page)).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page).toHaveURL(/\/detail\/series\/tt5000$/);
    await expect(sources(page).getByRole("heading", { name: "Sources" })).toContainText("S1 E2");
    await expect(pick(page, /^Second/)).toBeVisible();
    expect(asked(core)).toEqual(["tt5000:1:2"]);

    for (const name of [/^Second/, /^First/]) {
      await pick(page, name).click();
      await expect(pause(page)).toBeVisible();
      // Pressed twice, it still goes back only once.
      await page.getByRole("button", { name: "Choose another source" }).dblclick();
      await expect(pick(page, name)).toBeInViewport();
      await expect(sources(page)).toBeFocused();
    }
    expect(asked(core)).toEqual(["tt5000:1:2"]);
    await page.goBack();
    await expect(page).toHaveURL(/\/$/);
  });

  test("the next episode opens on the same page; one finished isn't the one to watch", async ({ page, context }) => {
    const core = await manual(context);
    await page.goto("/detail/series/tt5000");
    await row(page, 1).locator(".ep").click();
    await pick(page, /^First/).click();
    await expect(pause(page)).toBeVisible();
    await toCredits(page);
    await page.keyboard.press("Shift+N");
    await expect(sources(page).getByRole("heading", { name: "Sources" })).toContainText("S1 E2");
    await expect(page).toHaveURL(/\/detail\/series\/tt5000$/);
    expect(asked(core)).toEqual(["tt5000:1:1", "tt5000:1:2"]);

    await pick(page, /^First/).click();
    await expect(pause(page)).toBeVisible();
    core.answers.watched_for = ["tt5000:1:1", "tt5000:1:2"];
    await page.keyboard.press("Escape");
    await expect(page.getByRole("button", { name: "Watch S1 E3" })).toBeVisible();
    await expect(sources(page)).toContainText("Choose an episode");
  });

  // What automatic mode learns from (docs/autopick.md, "What it learns").
  test("a source picked by hand is told as such, and how it went on once it is left", async ({ page, context }) => {
    const core = await webVersion(context, { "a.mp4": {}, "b.mp4": {} });
    core.answers.meta = FILM;
    core.answers.player_prefs_get = { sourceMode: "manual" };
    core.answers.streams = [sourcesOf("Films", [link("a.mp4", "First"), link("b.mp4", "Second")])];
    const told = (cmd: string) => core.asked.filter((a) => a.cmd === cmd).map((a) => a.args);
    await page.goto(`/detail/movie/${MOVIE.id}`);
    await pick(page, /^Second/).click();
    await expect(pause(page)).toBeVisible();
    await expect.poll(() => told("source_report")).toHaveLength(1);
    expect(told("source_report")[0]).toMatchObject({
      source: { stream: { name: "Second" } },
      went: "played",
      pickedFor: { kind: "movie", id: MOVIE.id },
    });
    await page.waitForTimeout(1500);
    expect(told("source_ran")).toEqual([]);
    await page.keyboard.press("Escape");
    await expect.poll(() => told("source_ran")).toHaveLength(1);
    expect(told("source_ran")[0]).toMatchObject({
      source: { stream: { name: "Second" } },
      watched: { episode: false, waits: 0, waited: 0 },
    });
    const { secs, length } = told("source_ran")[0].watched as { secs: number; length: number };
    expect(secs).toBeGreaterThan(0.5);
    expect(length).toBeGreaterThan(60);
  });

  test("a source picked by hand that comes back with the internet is still one pick", async ({ page, context }) => {
    const core = await webVersion(context, { "a.mp4": {}, "b.mp4": {} });
    core.answers.meta = FILM;
    core.answers.player_prefs_get = { sourceMode: "manual" };
    core.answers.streams = [sourcesOf("Films", [link("a.mp4", "First"), link("b.mp4", "Second")])];
    const picks = () => core.asked.filter((a) => a.cmd === "source_report").map((a) => !!a.args.pickedFor);
    await page.goto(`/detail/movie/${MOVIE.id}`);
    await pick(page, /^Second/).click();
    await expect(pause(page)).toBeVisible();
    await expect.poll(picks).toEqual([true]);
    await context.setOffline(true);
    await drop(page);
    await expect(page.getByRole("alert")).toContainText("internet");
    await context.setOffline(false);
    await expect(pause(page)).toBeVisible();
    await expect.poll(picks).toEqual([true, false]);
  });

  test("add-ons that didn't answer are asked again, by the person or when the internet is back", async ({ page, context }) => {
    const core = await manual(context, FILM);
    core.answers.streams = [silent("Films"), silent("Others")];
    await page.goto(`/detail/movie/${MOVIE.id}`);
    const again = sources(page).getByRole("button", { name: "Try again" });
    await expect(sources(page)).toContainText("None of your add-ons answered");
    core.answers.streams = [silent("Films"), sourcesOf("Others", [link("a.mp4", "One")])];
    await again.click();
    await expect(pick(page, /^One/)).toBeVisible();
    // One of them is still missing: only the person asks again.
    await expect(again).toBeVisible();
    await page.evaluate(() => dispatchEvent(new Event("online")));
    core.answers.streams = [silent("Films"), silent("Others")];
    await again.click();
    await expect(sources(page)).toContainText("None of your add-ons answered");
    expect(asked(core)).toHaveLength(3);
    core.answers.streams = [sourcesOf("Films", [link("a.mp4", "One")])];
    await page.evaluate(() => dispatchEvent(new Event("online")));
    await expect(pick(page, /^One/)).toBeVisible();
    await expect(again).toHaveCount(0);
  });

  test("in a browser, says when the sources play only in the apps", async ({ page, context }) => {
    const core = await manual(context, FILM);
    core.answers.streams = [sourcesOf("Films", [], 24)];
    await page.goto(`/detail/movie/${MOVIE.id}`);
    await expect(sources(page)).toContainText("can't play torrents or some video formats");
    await expect(sources(page).getByRole("link", { name: "Get the app" })).toHaveAttribute("href", "https://tutio.online/");
    await expect(sources(page)).not.toContainText("None of your installed add-ons");
    await expect(sources(page).getByRole("link", { name: "Manage add-ons" })).toHaveCount(0);
    // Beside the ones that play here, too.
    core.answers.streams = [sourcesOf("Films", [link("a.mp4", "One")], 24)];
    await page.reload();
    await expect(pick(page, /^One/)).toBeVisible();
    await expect(sources(page)).toContainText("can't play torrents or some video formats");
  });

  test("another site's page opens outside, and what nothing opens isn't there", async ({ page, context }) => {
    const core = await manual(context, FILM);
    core.answers.streams = [sourcesOf("Services", [{ externalUrl: "https://service.example/1", name: "Service", behaviorHints: {} }, { ytId: "abc", name: "Clip", behaviorHints: {} }])];
    await page.goto(`/detail/movie/${MOVIE.id}`);
    const row = sources(page).getByRole("button", { name: "Service Opens outside Tutio" });
    const [other] = await Promise.all([context.waitForEvent("page"), row.click()]);
    await other.close();
    await expect(page).toHaveURL(/\/detail\/movie\//);
    await expect(sources(page).getByRole("button", { name: /Clip/ })).toHaveCount(0);
  });

  test("a long release name wraps instead of losing its end", async ({ page, context }) => {
    await page.setViewportSize({ width: 1280, height: 720 });
    const core = await manual(context);
    const name = "The.Long.Show.S01E01.2160p.MAX.WEB.DL.DDP5.1.Atmos.DV.HDR.H.265.GROUP";
    core.answers.streams = [sourcesOf("Films", [{ ...link("a.mp4", `Films.${name}`), description: name }])];
    await page.goto("/detail/series/tt5000?video=tt5000%3A1%3A1&pick=1");
    await expect(sources(page).locator(".s-info")).toBeVisible();
    for (const part of [".s-info", ".s-name", ".sources-inner"]) {
      const cut = await page.locator(part).evaluate((e) => e.scrollWidth - e.clientWidth);
      expect(cut, part).toBeLessThanOrEqual(1);
    }
    expect((await sources(page).locator(".s-info").boundingBox())!.width).toBeGreaterThan(90);
  });

  test.describe("on a phone", () => {
    const { defaultBrowserType: _, ...phone } = devices["Pixel 7"];
    test.use(phone);

    test("choosing an episode goes down to its sources", async ({ page, context }) => {
      await manual(context, LONG_SEASON);
      await page.goto(`/detail/series/${LONG_SEASON.id}`);
      await row(page, 2).locator(".ep").tap();
      await expect(pick(page, /^First/)).toBeInViewport();
      await expect(sources(page)).toBeFocused();
    });

    test("a title of one long word fits the screen", async ({ page, context }) => {
      await page.setViewportSize({ width: 360, height: 780 });
      await manual(context, { ...FILM, name: "Superinteligência" });
      await page.goto(`/detail/movie/${MOVIE.id}`);
      const title = page.getByRole("heading", { level: 1 });
      await expect(title).toBeVisible();
      expect(await title.evaluate((e) => e.scrollWidth - e.clientWidth)).toBeLessThanOrEqual(0);
      // On one line, not broken (the heading itself keeps the room of a logo).
      const words = await title.evaluate((e) => {
        const all = document.createRange();
        all.selectNodeContents(e);
        return all.getBoundingClientRect().height;
      });
      expect(words).toBeLessThan(60);
    });
  });
});

// Nothing can play before an add-on that gives videos is there (R-ADD-6).
test("with no add-on that gives videos, the page says so and Watch leads there", async ({ page, context }) => {
  const core = await webVersion(context);
  const films = core.answers.addons_list;
  core.answers.addons_list = [];
  core.answers.meta = series();
  await page.goto("/detail/series/tt5000");
  const notice = page.getByRole("region", { name: "Nothing will play yet" });
  await expect(notice.getByRole("link", { name: "Import" })).toHaveAttribute("href", "/import");
  await expect(page.getByText("Tutio picks the best source")).toHaveCount(0);
  await page.getByRole("button", { name: "Watch S1 E1" }).click();
  await expect(notice).toBeFocused();
  await row(page, 2).locator(".ep").click();
  await expect(notice).toBeInViewport();
  await expect(page).toHaveURL(/\/detail\//);
  // One arrives.
  core.answers.addons_list = films;
  await tell(page, "addons-changed");
  await expect(notice).toHaveCount(0);
  await expect(page.getByText("Tutio picks the best source")).toBeVisible();
});
