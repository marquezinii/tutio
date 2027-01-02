import { devices, expect, test, type Locator, type Page } from "@playwright/test";
import type { MockControls } from "../src/lib/mockPlayer";
import { askedOf, grownUp, inApp } from "./app";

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

/** Three episodes of one season, already out. */
const episodesOf = (id: string) =>
  [1, 2, 3].map((n) => ({ id: `${id}:1:${n}`, title: `Part ${n}`, season: 1, episode: n, released: "2024-01-01T00:00:00.000Z" }));

async function fixedCinemeta(page: Page, wide = false, episodes = false) {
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
      // Two trailers: the trailer test has YouTube refuse the first.
      return json({
        meta: {
          ...found,
          videos: episodes && meta[1] === "series" ? episodesOf(found.id) : [],
          trailerStreams: [{ ytId: "firstTrail1" }, { ytId: "secondTrail" }],
          cast: ["Ann Actor", "Bo Actor"],
          director: ["Di Rector"],
        },
      });
    }
    return json({});
  });
}

interface HomeOptions {
  /** The titles have the wide artwork the home hero shows. */
  wide?: boolean;
  /** The series have episodes (`episodesOf`). */
  episodes?: boolean;
  /** Mock commands that fail (`library_add`, `setting_set:ui`…). */
  fail?: string;
  /** The profile is picked with a tap, so no mouse is left resting over the page (a phone has none). */
  touch?: boolean;
  /** No add-on gives videos, as on a first launch. */
  noSource?: boolean;
  /** The connected services hold more history than the account can still sync (R-TRK-4). */
  fullHistory?: boolean;
  /** The sources are torrents. */
  torrents?: boolean;
  /** How the source add-on has been doing: `down`, `new` or, without it, well (R-ADD-12). */
  health?: string;
}

/** Opens the app with the mock's sample data, past "Who's watching?" when it shows. */
async function openHome(
  page: Page,
  { wide = false, episodes = false, fail = "", touch = false, noSource = false, fullHistory = false, torrents = false, health = "" }: HomeOptions = {},
) {
  await fixedCinemeta(page, wide, episodes);
  const query = ["seed", fail && `fail=${fail}`, noSource && "nosource", fullHistory && "fullhistory", torrents && "torrents", health && `health=${health}`]
    .filter(Boolean)
    .join("&");
  await page.goto(`/?${query}`);
  const gate = page.getByRole("dialog", { name: "Who's watching?" });
  const card = page.locator("a.card").first();
  await expect(gate.or(card)).toBeVisible();
  if (await gate.isVisible()) {
    const felipe = gate.getByRole("button", { name: /Felipe/ });
    await (touch ? felipe.tap() : felipe.click());
  }
  await expect(card).toBeVisible();
}

test("home shows rows of titles", async ({ page }) => {
  await openHome(page);
  expect(await page.locator("a.card").count()).toBeGreaterThan(3);
  await expect(page.getByText("Film 1").first()).toBeVisible();
});

test("home builds rows below the fold only when they come near", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 300 });
  await openHome(page);
  // The mock's last row starts well below this short viewport and its 300px margin.
  await expect(page.getByRole("heading", { name: "Top 10 series" })).toHaveCount(0);
  const before = await page.locator(".shelf").count();
  const heights = () =>
    page.locator(".rows > .slot").evaluateAll((slots) => slots.map((s) => s.getBoundingClientRect().height));
  const empty = await heights();
  await page.evaluate(() => window.scrollTo(0, document.body.scrollHeight));
  await expect(page.getByRole("heading", { name: "Top 10 series" })).toBeVisible();
  expect(await page.locator(".shelf").count()).toBeGreaterThan(before);
  // The empty slot was as tall as the row in it now: the page doesn't jump as rows fill in.
  const slot = page.locator(".rows > .slot").filter({ has: page.getByRole("heading", { name: "Top 10 series" }) });
  await expect(slot.locator("a.card").first()).toBeVisible();
  const i = await slot.evaluate((s) => [...s.parentElement!.querySelectorAll(":scope > .slot")].indexOf(s));
  expect(Math.abs((await heights())[i] - empty[i])).toBeLessThan(2);
});

// The mock's followed series each got an episode yesterday that nobody has seen: their
// Continue watching cards say so, as part of the card's name.
test("a followed series with an episode out since it was watched says so on its card", async ({ page }) => {
  await openHome(page);
  await expect(page.getByRole("link", { name: /New episode.*Show 1/ }).first()).toBeVisible();
});

// A first launch brings only catalogs and subtitles: the rows fill with posters, but nothing
// would play. The home says so up front, with the two ways out.
test("a home whose add-ons give no videos says so and points to import and add-ons", async ({ page }) => {
  await openHome(page, { noSource: true });
  const hint = page.getByRole("complementary", { name: "Nothing will play yet" });
  await expect(hint).toBeVisible();
  await expect(hint.getByRole("link", { name: "Import" })).toHaveAttribute("href", "/import");
  await expect(hint.getByRole("link", { name: "Add-ons" })).toHaveAttribute("href", "/addons");
  await hint.getByRole("button", { name: "Dismiss" }).click();
  await expect(hint).toHaveCount(0);
});

test("a home with an add-on that gives videos shows no such hint", async ({ page }) => {
  await openHome(page);
  await expect(page.getByRole("complementary", { name: "Nothing will play yet" })).toHaveCount(0);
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
  await openHome(page, { wide: true });
  await expect(page.getByRole("region", { name: "Featured" })).toBeVisible();
  await expect(page.locator(".hero.placeholder")).toHaveCount(0);
});

/** Notes, from before the page's first frame, which of Home's first two rows was on top in each
 * frame and what moved by itself. */
async function watchHome(page: Page) {
  await page.addInitScript(() => {
    const seen = { tops: [] as string[], moved: [] as string[] };
    Object.assign(window, { seenOnHome: seen });
    new PerformanceObserver((list) => {
      for (const e of list.getEntries() as (PerformanceEntry & { value: number; hadRecentInput: boolean; sources: { node: Node | null }[] })[]) {
        if (e.hadRecentInput || e.value < 0.001) continue;
        const what = e.sources.map(({ node }) => (node instanceof Element ? `${node.tagName}.${node.className}` : "?"));
        seen.moved.push(`${e.value.toFixed(3)} ${what.join(", ")}`);
      }
    }).observe({ type: "layout-shift", buffered: true });
    const look = () => {
      const heading = [...document.querySelectorAll(".rows h2")].map((h) => h.textContent!.trim());
      const first = heading.find((h) => h === "Continue watching" || h.startsWith("What to watch tonight"));
      if (first && seen.tops.at(-1) !== first) seen.tops.push(first);
      requestAnimationFrame(look);
    };
    requestAnimationFrame(look);
  });
}
const seenOnHome = (page: Page) =>
  page.evaluate(() => (window as unknown as { seenOnHome: { tops: string[]; moved: string[] } }).seenOnHome);
const tonightRow = (page: Page) => page.getByRole("navigation", { name: "What to watch tonight?" });
const continueRow = (page: Page) => page.locator(".shelf", { has: page.getByRole("heading", { name: "Continue watching" }) });
const topOf = async (what: Locator) => (await what.boundingBox())!.y;

for (const [where, size] of [["a computer", { width: 1366, height: 768 }], ["a phone", { width: 375, height: 812 }]] as const) {
  test(`on ${where} Home goes on with what was started, then asks about tonight, and nothing jumps`, async ({ page }) => {
    await page.setViewportSize(size);
    await fixedCinemeta(page, true);
    await watchHome(page);
    // The highlight comes from the films: they wait until its place, empty, has been measured. The
    // series are what the mock's history is made of.
    let answer = () => {};
    const measured = new Promise<void>((r) => (answer = r));
    await page.route(/\/catalog\/movie\//, async (route) => {
      await measured;
      await route.fallback();
    });
    const history = page.waitForResponse(/\/catalog\/series\/top\.json/);
    await page.goto("/?seed");
    await history;
    await page.getByRole("dialog", { name: "Who's watching?" }).getByRole("button", { name: /Felipe/ }).click();
    await expect(page.locator(".hero.placeholder")).toBeVisible();
    await expect(tonightRow(page)).toBeVisible();
    const rowsAt = await topOf(page.locator(".rows"));
    // What moves within half a second of a click is taken for its answer.
    await page.waitForTimeout(600);
    answer();
    await expect(page.getByRole("region", { name: "Featured" })).toBeVisible();
    await expect(tonightRow(page)).toBeVisible();
    expect(await topOf(page.locator(".rows"))).toBeCloseTo(rowsAt, 0);
    const [first, second] = [(await continueRow(page).boundingBox())!, (await tonightRow(page).boundingBox())!];
    expect(second.y - (first.y + first.height)).toBeGreaterThanOrEqual(0);
    expect(second.y - (first.y + first.height)).toBeLessThan(60);
    // Neither while it opened nor on the way back did the other one show on top.
    expect(await seenOnHome(page)).toEqual({ tops: ["Continue watching"], moved: [] });
    await page.locator('.rows a.card[href*="/movie/"]').first().click();
    await expect(page).toHaveURL(/\/detail\//);
    await expect(page.getByRole("heading", { name: "Film 1", level: 1 })).toBeVisible();
    await page.evaluate("seenOnHome.moved.length = 0");
    await page.goBack();
    await expect(tonightRow(page)).toBeVisible();
    await page.waitForTimeout(700);
    expect(await seenOnHome(page)).toEqual({ tops: ["Continue watching"], moved: [] });
    // Going to the poster scrolled the page, and the way back kept that place.
    expect((await topOf(tonightRow(page))) - (await topOf(continueRow(page)))).toBeCloseTo(second.y - first.y, 0);
  });
}

// Nothing to go on with: the question comes first, and stays where it is when there is something
// after all (another device's sync), until Home is opened again.
test("what turns up to continue takes its place below tonight's question, not over it", async ({ page }) => {
  await openHome(page, { wide: true });
  await page.getByRole("button", { name: /Switch profile/ }).click();
  await page.getByRole("menuitemradio", { name: /Ana/ }).click();
  await expect(tonightRow(page)).toBeVisible();
  await expect(continueRow(page)).toHaveCount(0);
  const at = await topOf(tonightRow(page));
  await page.evaluate(`import("/src/lib/mock.ts").then(async ({ mockInvoke }) => {
    const progress = { videoId: "tt1001", metaId: "tt1001", metaType: "movie", name: "Film 2", positionSecs: 900, durationSecs: 5400, updatedAt: Math.floor(Date.now() / 1000) };
    await mockInvoke("progress_save", { progress, playback: null, profile: null, played: null, unmoved: null });
    dispatchEvent(new CustomEvent("mock:sync-changed", { detail: null }));
  })`);
  await expect(continueRow(page)).toBeVisible();
  expect(await topOf(tonightRow(page))).toBeCloseTo(at, 0);
  expect(await topOf(continueRow(page))).toBeGreaterThan(at);
  await page.getByRole("link", { name: "Library", exact: true }).first().click();
  await expect(page.getByRole("heading", { name: "Library", level: 1 })).toBeVisible();
  await page.getByRole("link", { name: "Home", exact: true }).first().click();
  await expect(continueRow(page)).toBeVisible();
  expect(await topOf(continueRow(page))).toBeLessThan(await topOf(tonightRow(page)));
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

test("enlarged in its smallest window, the Windows app keeps the window's buttons in sight", async ({ page }) => {
  // The app has this layout at any width (lib/layout.svelte.ts); a browser this narrow, the phone's.
  await page.route("**/layout.svelte.ts*", async (route) => {
    const response = await route.fetch();
    await route.fulfill({ response, body: (await response.text()).replace(/PHONE_MAX = \d+/, "PHONE_MAX = 0") });
  });
  await openHome(page);
  // 960x600 at 150% and at 200%.
  for (const [width, height] of [[640, 400], [480, 300]]) {
    await page.setViewportSize({ width, height });
    for (const name of ["Minimize", "Maximize", "Close"]) {
      await expect(page.locator("header.bar").getByRole("button", { name, exact: true })).toBeInViewport({ ratio: 1 });
    }
    // The last of the links is still there for the keyboard, which brings it into view.
    const links = page.locator("header.bar nav").getByRole("link");
    const addons = links.filter({ hasText: "Add-ons" });
    await links.first().focus();
    await addons.focus();
    await expect(addons).toBeInViewport({ ratio: 0.9 });
  }
});

test("a trailer plays over the title's page, the next one when YouTube refuses one", async ({ page }) => {
  await openHome(page);
  // A stand-in for YouTube's player: it refuses the first trailer the way YouTube does when
  // its owner switched embedding off.
  await page.route("https://www.youtube-nocookie.com/embed/**", (route) => {
    const refuse = route.request().url().includes("/embed/firstTrail1");
    const say = refuse ? `parent.postMessage(JSON.stringify({ event: "onError", info: 150 }), "*");` : "";
    return route.fulfill({ contentType: "text/html", body: `<p>player</p><script>addEventListener("message", () => { ${say} });</script>` });
  });
  await page.locator('a.card[href*="/movie/"]').first().click();
  await page.getByRole("button", { name: "Trailer" }).click();
  const box = page.getByRole("dialog", { name: /^Trailer: Film \d/ });
  await expect(box).toBeVisible();
  await expect(box.locator("iframe")).toHaveAttribute("src", /\/embed\/secondTrail\?/);
  await expect(box.getByRole("button", { name: "Open on YouTube" })).toBeVisible();
  // The window's own buttons stay above it and are the window's: a click there used to fall
  // through to the backdrop and close the trailer. The rest of the bar is covered.
  await page.getByRole("button", { name: "Maximize" }).click();
  await expect(box).toBeVisible();
  await expect(page.locator("header.bar nav")).toHaveAttribute("inert");
  await box.getByRole("button", { name: "Open on YouTube" }).focus();
  await page.keyboard.press("Escape");
  await expect(box).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Trailer" })).toBeFocused();
});

test("the player plays, and its audio and subtitles menu works without pausing", async ({ page }) => {
  await openHome(page);
  await page.locator('a.card[href*="/movie/"]').first().click();
  await page.getByRole("button", { name: "Watch", exact: true }).click();
  // The mock's stand-in player starts on its own: the controls come with the first picture.
  const pause = page.getByRole("button", { name: "Pause" });
  await expect(pause).toBeVisible();
  await page.getByRole("button", { name: "Audio & subtitles" }).click();
  const menu = page.getByRole("menu", { name: "Audio & subtitles" });
  await menu.getByRole("group", { name: "Subtitles" }).getByRole("menuitemradio", { name: "Spanish" }).click();
  await expect(menu).toBeHidden();
  await page.getByRole("button", { name: "Audio & subtitles" }).click();
  await expect(menu.getByRole("menuitemradio", { name: "Spanish" })).toHaveAttribute("aria-checked", "true");
  // A click on the picture closes the menu, and only that: the film keeps playing.
  await page.mouse.click(400, 300);
  await expect(menu).toBeHidden();
  await expect(pause).toBeVisible();
  await page.mouse.click(400, 300);
  await expect(page.getByRole("button", { name: "Play", exact: true })).toBeVisible();
});

test("a choice made from the keyboard gives the focus back to the button of its menu", async ({ page }) => {
  await openHome(page);
  await page.locator('a.card[href*="/movie/"]').first().click();
  await page.getByRole("button", { name: "Watch", exact: true }).click();
  await expect(page.getByRole("button", { name: "Pause" })).toBeVisible();
  const speed = page.getByRole("button", { name: "Speed", exact: true });
  await speed.focus();
  await page.keyboard.press("Enter");
  await expect(page.getByRole("menuitemradio", { name: "Normal" })).toBeFocused();
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  await expect(page.getByRole("menu", { name: "Speed" })).toBeHidden();
  await expect(speed).toHaveText("1.25×");
  await expect(speed).toBeFocused();
  // The keys that need no menu leave the focus alone.
  await page.getByRole("button", { name: "Audio & subtitles" }).focus();
  await page.keyboard.press(">");
  await expect(speed).toHaveText("1.5×");
  await expect(page.getByRole("button", { name: "Audio & subtitles" })).toBeFocused();
});

test("the technical panel opens from the speed menu or with I, follows the film and stays for the next episode", async ({ page, context }) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  await openHome(page, { episodes: true });
  await page.locator('a.card[href="/detail/series/tt2005"]').first().click();
  await page.getByRole("button", { name: /^Watch/ }).first().click();
  const pause = page.getByRole("button", { name: "Pause", exact: true });
  await expect(pause).toBeVisible();
  await page.getByRole("button", { name: "Speed", exact: true }).click();
  await page.getByRole("menuitemcheckbox", { name: "Playback diagnostics" }).click();
  const panel = page.getByRole("region", { name: "Playback diagnostics" });
  await expect(panel).toContainText("HEVC Main 10 · 3840×2160 · 23.976 fps · 24.3 Mbps");
  await expect(panel).toContainText("Graphics card (d3d11va)");
  await expect(panel.locator("polyline")).toHaveCount(2);

  await panel.getByRole("button", { name: "Copy as text" }).click();
  await expect(page.getByText("Copied", { exact: true })).toBeVisible();
  expect(await page.evaluate(() => navigator.clipboard.readText())).toMatch(/^Source: .+\r?\nVideo: HEVC Main 10 .+\r?\nColor: /);

  // A click on its text is one on the film behind.
  await panel.getByText("Dropped frames").click({ force: true });
  await expect(page.getByRole("button", { name: "Play", exact: true })).toBeVisible();
  await page.keyboard.press("Space");

  await page.keyboard.press("Shift+N");
  await expect(page).toHaveURL(/\/player\?v=tt2005%3A1%3A2$/);
  await expect(pause).toBeVisible();
  await expect(panel).toContainText("HEVC");
  await page.keyboard.press("i");
  await expect(panel).toBeHidden();
  await page.keyboard.press("i");
  await panel.getByRole("button", { name: "Close" }).click();
  await expect(panel).toBeHidden();
});

test("subtitles shift earlier or later from the menu and with Z / X, and the menu stays open", async ({ page }) => {
  await openHome(page);
  await page.locator('a.card[href*="/movie/"]').first().click();
  await page.getByRole("button", { name: "Watch", exact: true }).click();
  await expect(page.getByRole("button", { name: "Pause" })).toBeVisible();
  await page.getByRole("button", { name: "Audio & subtitles" }).click();
  const menu = page.getByRole("menu", { name: "Audio & subtitles" });
  await menu.getByRole("menuitemradio", { name: "Spanish" }).click();
  await page.getByRole("button", { name: "Audio & subtitles" }).click();
  const later = menu.getByRole("menuitem", { name: "Show subtitles later" });
  await later.click();
  await later.click();
  await expect(menu).toBeVisible();
  await expect(menu.getByText("+0.2 s")).toBeVisible();
  await menu.getByRole("menuitem", { name: "Show subtitles earlier" }).click();
  await expect(menu.getByText("+0.1 s")).toBeVisible();
  const subs = menu.getByRole("group", { name: "Subtitles" });
  await subs.getByRole("menuitem", { name: "Reset" }).click();
  await expect(subs.getByText("0.0 s")).toBeVisible();
  // With the menu closed, Z and X do the same and say so on the picture.
  await page.keyboard.press("Escape");
  await expect(menu).toBeHidden();
  await page.keyboard.press("z");
  await expect(page.getByRole("status").filter({ hasText: "Subtitles" })).toContainText(/[-−]0\.1 s/);
});

test("the recap and the intro can be skipped, from the button and with S", async ({ page }) => {
  await openHome(page);
  await page.locator('a.card[href*="/movie/"]').first().click();
  await page.getByRole("button", { name: "Watch", exact: true }).click();
  // The mock's file opens on a recap (0–20 s), then the opening (20–110 s).
  const recap = page.getByRole("button", { name: "Skip recap" });
  await expect(recap).toBeVisible();
  await recap.click();
  const intro = page.getByRole("button", { name: "Skip intro" });
  await expect(intro).toBeVisible();
  await expect(recap).toBeHidden();
  await page.keyboard.press("s");
  await expect(intro).toBeHidden();
  await expect(page.getByRole("button", { name: "Pause" })).toBeVisible();
  await expect(page.getByRole("button", { name: /^Skip/ })).toHaveCount(0);
});

test("the recap and the intro go by themselves for who asked for it", async ({ page }) => {
  await openHome(page);
  await page.getByRole("link", { name: "Settings" }).first().click();
  await page.getByText("Skip intros and recaps").click();
  await page.getByRole("link", { name: "Home", exact: true }).click();
  await page.locator('a.card[href*="/movie/"]').first().click();
  await page.getByRole("button", { name: "Watch", exact: true }).click();
  // Past both (0–20 s and 20–110 s) with nothing pressed.
  const position = page.getByRole("slider", { name: "Position" });
  await expect.poll(async () => Number(await position.getAttribute("aria-valuenow"))).toBeGreaterThanOrEqual(110);
  await expect(page.getByRole("button", { name: /^Skip (recap|intro)/ })).toHaveCount(0);
});

test("a link that drops mid-film is replaced, and the player says so", async ({ page }) => {
  await openHome(page);
  await page.locator('a.card[href*="/movie/"]').first().click();
  await page.getByRole("button", { name: "Watch", exact: true }).click();
  await expect(page.getByRole("button", { name: "Pause" })).toBeVisible();
  await page.evaluate(() => (window as unknown as { tutioMock: { fail: () => void } }).tutioMock.fail());
  await expect(page.getByRole("status").filter({ hasText: "New source: Preview · 720p" })).toBeVisible();
  await expect(page.getByRole("button", { name: "Pause" })).toBeVisible();
  await expect(page.getByRole("button", { name: "Choose another source: Preview · 720p" })).toBeVisible();
});

/** A film on the stand-in player (mockPlayer.ts), whose clock, waits and tracks the test drives: half
 * a minute of a dead source takes no time. */
async function playMock(page: Page, options?: HomeOptions) {
  await page.clock.install();
  await openHome(page, options);
  await page.locator('a.card[href*="/movie/"]').first().click();
  await page.getByRole("button", { name: "Watch", exact: true }).click();
  await expect(page.getByRole("button", { name: "Pause", exact: true })).toBeVisible();
  await page.clock.runFor(6000);
}
type Mock = { tutioMock: MockControls };
const film = (page: Page) => page.evaluate(() => (window as unknown as Mock).tutioMock.now());
/** The film stands still, or goes on; `rate`: how many seconds of it its source still sends a second.
 * Answers where it stands. */
const filmWaits = (page: Page, on = true, rate = 0) =>
  page.evaluate(([on, rate]) => (window as unknown as Mock).tutioMock.wait(on, rate), [on, rate] as const);
const SLOWLY = 0.4;
/** Breaks the source playing. Answers where the film was. */
const breaks = (page: Page, how: "fail" | "cutShort" = "fail") => page.evaluate((how) => (window as unknown as Mock).tutioMock[how](), how);
const mock = (page: Page, what: "dead" | "silent" | "startsOver" | "sources", ...args: (number | boolean)[]) =>
  page.evaluate(([what, args]) => (window as unknown as { tutioMock: Record<string, (...a: unknown[]) => void> }).tutioMock[what](...args), [what, args] as const);
/** As the list of sources does it (the stand-in backend lists none). */
async function pickByHand(page: Page, lines: number) {
  await page.evaluate(async (lines) => {
    const { queuePlayback } = await import("/src/lib/playback.svelte.ts" as string);
    const stream = { url: `https://example.invalid/preview-${lines}.mkv`, name: `Preview\n${lines}p`, sources: [], subtitles: [], behaviorHints: { notWebReady: false } };
    queuePlayback({ stream, addonUrl: "mock://preview", addonName: "Preview", picked: true, meta: { id: "tt1", type: "movie", name: "Film", genres: [] }, videoId: "tt1" });
    const link = document.body.appendChild(document.createElement("a"));
    link.href = "/player";
    link.click();
  }, lines);
  await expect(page.getByRole("button", { name: "Pause", exact: true })).toBeVisible();
}
const tracksAgain = (page: Page) => page.evaluate(() => (window as unknown as Mock).tutioMock.tracks());

test("the timeline under the focus tells a screen reader of the jumps, not of every second", async ({ page }) => {
  await playMock(page);
  const bar = page.getByRole("slider", { name: "Position" });
  const told = async () => Number(await bar.getAttribute("aria-valuenow"));
  await bar.focus();
  const before = await told();
  await page.clock.runFor(5000);
  expect((await film(page)).time).toBeGreaterThanOrEqual(before + 5);
  expect(await told()).toBe(before);
  await page.keyboard.press("ArrowRight");
  await expect.poll(told).toBeGreaterThanOrEqual(before + 15);
  const after = await told();
  await page.clock.runFor(3000);
  expect(await told()).toBe(after);
  // Paused, or left, it says where the film is.
  await page.keyboard.press("k");
  await expect.poll(told).toBe((await film(page)).time);
});

test("with less motion, a film that waits shows a ring that fades instead of one that stands still", async ({ page }) => {
  await playMock(page);
  await filmWaits(page);
  const ring = page.locator(".center .spinner");
  await expect(ring).toBeVisible();
  const moves = () => ring.evaluate((el) => (({ animationName, animationDuration, animationIterationCount }) => [animationName, animationDuration, animationIterationCount])(getComputedStyle(el)));
  expect((await moves())[0]).toContain("spin");
  const fades = ["breathe", "1.6s", "infinite"];
  // Asked for in the app's Settings, in the system's, and in both.
  await page.evaluate(() => document.documentElement.classList.add("reduce-motion"));
  expect(await moves()).toEqual(fades);
  await page.emulateMedia({ reducedMotion: "reduce" });
  expect(await moves()).toEqual(fades);
  await page.evaluate(() => document.documentElement.classList.remove("reduce-motion"));
  expect(await moves()).toEqual(fades);
});

/** Just into the credits of the mock's film (from 40:00; its scene is at 41:10), the controls gone again. */
async function filmsCredits(page: Page) {
  await playMock(page);
  await page.keyboard.press("9");
  for (const key of ["Shift+ArrowRight", "Shift+ArrowRight", "ArrowRight"]) await page.keyboard.press(key);
  await page.clock.runFor(4000);
  const { time } = await film(page);
  expect(time).toBeGreaterThanOrEqual(2400);
  expect(time).toBeLessThan(2406);
}
const toScene = (page: Page) => page.getByRole("button", { name: /There's a scene after the credits/ });

test("the way out of the credits is said as they start, and leaves them alone after that", async ({ page }) => {
  await filmsCredits(page);
  await expect(toScene(page)).toBeVisible();
  await page.clock.runFor(10_000);
  await expect(toScene(page)).toHaveCount(0);
  // It is back with the controls, and gone with them.
  await page.mouse.move(300, 300);
  await expect(toScene(page)).toBeVisible();
  await page.clock.runFor(4000);
  await expect(toScene(page)).toHaveCount(0);
  // S works without the button.
  await page.keyboard.press("s");
  expect((await film(page)).time).toBeGreaterThanOrEqual(2470);
});

test("controls that come up while the film waits for data don't end up under the button", async ({ page }) => {
  await filmsCredits(page);
  await filmWaits(page);
  const edges = async () => {
    const [button, bar] = [await toScene(page).boundingBox(), await page.getByRole("slider", { name: "Position" }).boundingBox()];
    return bar!.y - (button!.y + button!.height);
  };
  await expect.poll(edges).toBeGreaterThan(0);
});

// Seamless Failover (docs/seamless-failover.md).
test("a source that stops sending gives way in seconds, at the same moment of the film", async ({ page }) => {
  await playMock(page);
  const time = await filmWaits(page);
  // The bar goes on saying where the film is, never the start of the file being opened.
  const bar = await page.evaluateHandle(() => {
    const told: { at: number; of: number }[] = [];
    const tell = () => {
      // The controls come and go, and the bar with them.
      const bar = document.querySelector('[role="slider"][aria-label="Position"]');
      if (bar) told.push({ at: Number(bar.getAttribute("aria-valuenow")), of: Number(bar.getAttribute("aria-valuemax")) });
    };
    tell();
    new MutationObserver(tell).observe(document.body, { subtree: true, childList: true, attributeFilter: ["aria-valuenow", "aria-valuemax"] });
    return told;
  });
  await page.clock.runFor(7000);
  // Another one is at the ready, and the film gets its chance.
  expect(await film(page)).toMatchObject({ starts: [0], asked: ["now", "ahead"] });
  await page.clock.runFor(1500);
  await expect.poll(async () => (await film(page)).starts).toEqual([0, time]);
  // For a moment it looks like the wait it was: no message over the picture.
  await expect(page.getByRole("status", { name: "Switching sources" })).toBeVisible();
  await expect(page.locator(".notice")).toHaveCount(0);
  await page.clock.runFor(1500);
  await expect(page.getByRole("status").filter({ hasText: "New source: Preview · 720p" })).toBeVisible();
  await expect(page.getByRole("button", { name: "Pause", exact: true })).toBeVisible();
  const told = await bar.jsonValue();
  expect(told.length).toBeGreaterThan(1);
  expect(Math.min(...told.map(({ at }) => at))).toBeGreaterThanOrEqual(Math.floor(time));
  expect(Math.min(...told.map(({ of }) => of))).toBe(told[0].of);
});

test("a film about to run out has its next source chosen before the picture stops", async ({ page }) => {
  await playMock(page);
  await page.clock.runFor(20_000);
  expect((await film(page)).asked).toEqual(["now"]);
  await page.evaluate(() => (window as unknown as Mock).tutioMock.runsOut(12));
  await page.clock.runFor(8000);
  expect(await film(page)).toMatchObject({ starts: [0], asked: ["now", "ahead"] });
  await expect(page.getByRole("button", { name: "Pause", exact: true })).toBeVisible();
});

test("a source that stops again and again gives way as soon as another is ready", async ({ page }) => {
  await playMock(page);
  for (let i = 0; i < 2; i++) {
    await filmWaits(page);
    await page.clock.runFor(4000);
    await filmWaits(page, false);
    await page.clock.runFor(20_000);
  }
  expect((await film(page)).starts).toHaveLength(1);
  const time = await filmWaits(page);
  await page.clock.runFor(3000);
  await expect.poll(async () => (await film(page)).starts).toEqual([0, time]);
});

test("a network too slow for any source changes them twice, blames none and then lets the film be", async ({ page }) => {
  await playMock(page);
  await mock(page, "sources", 1080, 720, 480, 360);
  const blamed = async () => (await film(page)).reports.filter((went) => went !== "played");
  for (const opened of [2, 3, 3]) {
    await filmWaits(page, true, SLOWLY);
    await page.clock.runFor(12_000);
    await expect.poll(async () => (await film(page)).starts.length).toBe(opened);
    await filmWaits(page, false);
    await page.clock.runFor(8000);
  }
  expect(await blamed()).toEqual([]);
  // One that sends nothing at all is another matter.
  await filmWaits(page);
  await page.clock.runFor(12_000);
  await expect.poll(async () => (await film(page)).starts.length).toBe(4);
  expect(await blamed()).toEqual(["broke"]);
});

test("a film that stopped waits for enough not to stop again, says so and remembers it", async ({ page }) => {
  await playMock(page);
  const asked = async () => (await film(page)).buffers.at(-1);
  expect(await asked()).toEqual({ ahead: "normal", wait: 1 });
  const notice = page.locator(".notice").getByText("Unsteady connection");
  await filmWaits(page, true, SLOWLY);
  expect(await asked()).toEqual({ ahead: "more", wait: 4 });
  await page.clock.runFor(1500);
  await expect(notice).toHaveCount(0); // most waits are over by now
  await page.clock.runFor(2000);
  await expect(notice).toBeVisible();
  // On with what there is, before another source would take its place.
  await page.clock.runFor(3000);
  expect(await asked()).toEqual({ ahead: "more", wait: 1 });
  await filmWaits(page, false);
  await expect(notice).toHaveCount(0);
  expect(await asked()).toEqual({ ahead: "more", wait: 4 });
  expect((await film(page)).starts).toHaveLength(1);
  // The next source starts from there.
  await breaks(page);
  await expect.poll(async () => (await film(page)).starts.length).toBe(2);
  await page.clock.runFor(2500);
  expect((await film(page)).buffers.slice(-2)).toEqual([{ ahead: "more", wait: 4 }, { ahead: "more", wait: 4 }]);
});

test("a wait the person caused is not the connection's: it is short, and nothing is learned from it", async ({ page }) => {
  await playMock(page);
  const asked = async () => (await film(page)).buffers.at(-1);
  const audio = page.getByRole("group", { name: "Audio", exact: true });
  const picks = async (name: RegExp) => {
    if (!(await audio.isVisible())) await page.getByRole("button", { name: "Audio & subtitles" }).click();
    await audio.getByRole("menuitemradio", { name }).click();
  };
  await page.clock.runFor(8000);
  // Another audio track: mpv drops what it had loaded and fetches it again.
  for (const name of [/^Brazilian Portuguese/, /^English/]) {
    await picks(name);
    await filmWaits(page, true, 1.2);
    expect(await asked()).toEqual({ ahead: "normal", wait: 1 });
    await page.clock.runFor(2000);
    await filmWaits(page, false);
    await page.clock.runFor(8000);
  }
  // A stop of its own does count, and another track in the middle of it doesn't excuse the source.
  await filmWaits(page, true, 1.2);
  expect(await asked()).toEqual({ ahead: "more", wait: 4 });
  await picks(/^Brazilian Portuguese/);
  await page.clock.runFor(3000);
  await expect(page.locator(".notice").getByText("Unsteady connection")).toBeVisible();
  await filmWaits(page, false);
  await page.clock.runFor(8000);
  // From then on a jump still goes on as soon as it can.
  await page.keyboard.press("Escape");
  await page.keyboard.press("ArrowRight");
  await filmWaits(page, true, 1.2);
  expect(await asked()).toEqual({ ahead: "more", wait: 1 });
  await filmWaits(page, false);
  expect(await asked()).toEqual({ ahead: "more", wait: 4 });
});

// Decoder AutoTune (docs/decoder-autotune.md): which decoder a film gets is the player's own business
// (crates/tutio-player/src/tune.rs); the page hears of the one no decoder keeps up with.
const tooHeavy = (page: Page, lines: number) => page.evaluate((n) => (window as unknown as Mock).tutioMock.tooHeavy(n), lines);
const tooHeavySaid = (page: Page) => page.getByRole("status").filter({ hasText: "This device can't keep up with this video" });

test("a picture too heavy for this device gives way to a lighter one, at the same place", async ({ page }) => {
  await playMock(page);
  const { time } = await film(page);
  await tooHeavy(page, 1080);
  await expect.poll(async () => (await film(page)).starts).toEqual([0, time]);
  await page.clock.runFor(3000);
  await expect(page.getByRole("button", { name: "Choose another source: Preview · 720p" })).toBeVisible();
  // It isn't the add-on's fault.
  expect((await film(page)).reports.filter((went) => went !== "played")).toEqual(["too_heavy"]);
  // With nothing lighter left the film goes on as it can, and the person is told.
  await page.clock.runFor(8000);
  await tooHeavy(page, 720);
  await expect(tooHeavySaid(page)).toBeVisible();
  expect((await film(page)).starts).toHaveLength(2);
});

test("a source picked by hand stays, however heavy: the person is told", async ({ page }) => {
  await page.clock.install();
  await openHome(page);
  await pickByHand(page, 1080);
  await page.clock.runFor(8000);
  await tooHeavy(page, 1080);
  await expect(tooHeavySaid(page)).toBeVisible();
  await page.clock.runFor(5000);
  expect((await film(page)).starts).toEqual([0]);
});

/** What needs equipment or a technical eye is folded in Settings › Playback. */
const advanced = (page: Page) => page.locator("#reproducao summary").click();

test("Settings tell what plays best on this computer, and can have it tested again", async ({ page }) => {
  await openHome(page);
  await page.evaluate(async () => {
    const { api } = await import("/src/lib/api.ts" as string);
    await api.setSetting("decoder", JSON.stringify({ kinds: { "hevc 2160 60": { light: true, fits: true, sure: true }, "av1 1080 30": { cpu: true, fits: true, sure: true }, "h264 720 30": {} } }));
  });
  await page.locator('a[href="/settings"]').last().click();
  await advanced(page);
  const found = page.locator(".option", { hasText: "What works best on this computer" });
  await expect(found.locator("small")).toHaveText(["HEVC 4K 60 fps: graphics card, with a lighter picture", "AV1 1080p: processor", "H.264 720p: graphics card"]);
  await found.getByRole("button", { name: "Test again" }).click();
  await expect(found).toHaveCount(0);
  await expect(page.getByText("The next videos will be tested again.")).toBeVisible();
});

// Smart HDR (docs/smart-hdr.md): the app finds out what the film and the screen are, and turns HDR on
// (apps/desktop/src-tauri/src/hdr.rs); the page shows it, and asks once whether it may.
const TV = { name: "TV", hdr: true, on: false, nits: 800, gains: true, adapts: true };
type Told = Parameters<MockControls["hdr"]>[0];
const filmHdr = (page: Page, told: Told) => page.evaluate((t) => (window as unknown as Mock).tutioMock.hdr(t), told);
const smartHdr = (page: Page) => page.locator("label.switch", { hasText: "Automatic HDR (Smart HDR)" }).getByRole("checkbox");
const question = (page: Page) => page.getByRole("region", { name: "Smart HDR" });

test("an HDR film asks once whether Tutio may turn HDR on, and Settings keep the answer", async ({ page }) => {
  await playMock(page);
  await expect(page.getByRole("button", { name: /HDR/ })).toHaveCount(0);
  await filmHdr(page, { format: "hdr10Plus", shown: false, screen: TV, offer: true });
  await expect(page.getByRole("button", { name: "HDR10+: Adapted to this screen: HDR is off in Windows" })).toBeVisible();
  await expect(question(page)).toContainText("This video is in HDR10+, and your screen shows HDR");
  await question(page).getByRole("button", { name: "Turn on HDR" }).click();
  await expect(question(page)).toHaveCount(0);
  await expect(page.getByRole("button", { name: "HDR10+: Showing in HDR" })).toBeVisible();
  // A film without it has no badge.
  await filmHdr(page, null);
  await expect(page.getByRole("button", { name: /HDR/ })).toHaveCount(0);

  await page.getByRole("button", { name: "Back", exact: true }).click();
  await page.locator('a[href="/settings"]').last().click();
  await advanced(page);
  await expect(smartHdr(page)).toBeChecked();
  const screens = page.locator(".option", { hasText: "Your screens and HDR" });
  await expect(screens.locator("small")).toHaveText([
    "Living room TV: shows HDR, up to 800 nits",
    "Desk monitor: takes HDR, but is too dim to gain from it (248 nits)",
    "This computer's screen: no HDR",
  ]);
});

test("the question about HDR goes with Esc or by itself, and isn't asked again", async ({ page }) => {
  await playMock(page);
  const told: Told = { format: "dolbyVision", shown: false, screen: TV, offer: true };
  await filmHdr(page, told);
  await expect(question(page)).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(question(page)).toHaveCount(0);
  await expect(page.getByRole("button", { name: /^Dolby Vision: / })).toBeVisible();
  await filmHdr(page, told);
  await expect(question(page)).toHaveCount(0);
  // Not an answer: nothing was chosen for the films to come.
  await page.getByRole("button", { name: "Back", exact: true }).click();
  await page.locator('a[href="/settings"]').last().click();
  await advanced(page);
  await expect(smartHdr(page)).not.toBeChecked();
});

test("unanswered, the question about HDR leaves the picture", async ({ page }) => {
  await playMock(page);
  await filmHdr(page, { format: "hdr10", shown: false, screen: TV, offer: true });
  await expect(question(page)).toBeVisible();
  await page.clock.runFor(21_000);
  await expect(question(page)).toHaveCount(0);
});

test("the question about HDR waits for its film, and goes with it", async ({ page }) => {
  await playMock(page);
  const told: Told = { format: "hdr10", shown: false, screen: TV, offer: true };
  await filmHdr(page, told);
  await expect(question(page)).toBeVisible();
  // HDR was turned on by hand: nothing left to ask, and Esc leaves the player as ever.
  await filmHdr(page, { ...told, shown: true, offer: false });
  await expect(question(page)).toHaveCount(0);
  await page.clock.runFor(21_000);
  // It wasn't there to be read: the next film in HDR asks.
  await filmHdr(page, told);
  await expect(question(page)).toBeVisible();
});

// Frame Rate Matching (docs/frame-rate-matching.md): the app changes the screen by itself once Settings
// let it (apps/desktop/src-tauri/src/hdr.rs); the page says why the screen went dark.
test("Settings let the screen go to the film's rate, and the player says when it did", async ({ page }) => {
  await openHome(page);
  const settings = page.locator('a[href="/settings"]').last();
  await settings.click();
  await advanced(page);
  const option = page.locator("label.switch", { hasText: "Automatic screen rate (Frame Rate Matching)" });
  await expect(option.getByRole("checkbox")).not.toBeChecked();
  await option.click();
  await expect(option.getByRole("checkbox")).toBeChecked();
  await page.locator('a[href="/"]').first().click();
  await settings.click();
  await advanced(page);
  await expect(option.getByRole("checkbox")).toBeChecked();

  await playMock(page);
  await page.evaluate(() => (window as unknown as Mock).tutioMock.screenRate(23.976));
  await expect(page.getByText("Screen at 24 Hz for this video")).toBeVisible();
});

test("a source that sends again keeps the film, however often it stopped", async ({ page }) => {
  await playMock(page);
  for (let i = 0; i < 4; i++) {
    // Enough to go on after a second: what it waits for is Smart Buffer's choice.
    await filmWaits(page, true, 1.2);
    await page.clock.runFor(5000);
    await filmWaits(page, false);
    await page.clock.runFor(8000);
  }
  expect((await film(page)).starts).toHaveLength(1);
});

test("nobody takes over while nothing answers out there", async ({ page }) => {
  await playMock(page);
  await filmWaits(page);
  await mock(page, "silent", true);
  await page.clock.runFor(16_000);
  expect((await film(page)).starts).toHaveLength(1);
  // It waits as it did, and the picture stays: half a minute before it is said to be the internet.
  await expect(page.locator(".waits")).toBeVisible();
  await mock(page, "silent", false);
  await page.clock.runFor(4000);
  await expect.poll(async () => (await film(page)).starts.length).toBe(2);
});

test("after a jump the source gets its half minute: any other would have to fetch the place too", async ({ page }) => {
  await playMock(page);
  await page.keyboard.press("ArrowRight");
  await filmWaits(page);
  await page.clock.runFor(26_000);
  expect((await film(page)).starts).toHaveLength(1);
  await page.clock.runFor(6000);
  await expect.poll(async () => (await film(page)).starts.length).toBe(2);
});

test("a change that takes long says so, over the place the film is at", async ({ page }) => {
  await playMock(page);
  await mock(page, "dead");
  const time = await breaks(page);
  const notice = page.locator(".notice").getByText("Switching sources");
  await expect.poll(async () => (await film(page)).starts.length).toBe(2);
  await expect(notice).toHaveCount(0);
  await page.clock.runFor(2500);
  await expect(notice).toBeVisible();
  // Its server answered, and no picture comes: the bar is up again, only to be read.
  await page.mouse.move(300, 300);
  const position = page.getByRole("slider", { name: "Position" });
  await expect(position).toHaveAttribute("aria-valuenow", String(Math.round(time)));
  await expect(position).toHaveAttribute("aria-disabled", "true");
  await page.keyboard.press("ArrowRight");
  expect((await film(page)).time).toBe(time);
});

test("a film paused during the change opens paused, and one played again plays", async ({ page }) => {
  await playMock(page);
  const time = await breaks(page);
  await page.keyboard.press("k");
  await page.clock.runFor(3000);
  await expect(page.getByRole("button", { name: "Play", exact: true })).toBeVisible();
  const still = (await film(page)).time;
  expect(still).toBeLessThan(time + 2);
  await page.clock.runFor(3000);
  expect(await film(page)).toMatchObject({ starts: [0, time], time: still });
  await page.keyboard.press("k");
  await page.clock.runFor(3000);
  expect((await film(page)).time).toBeGreaterThan(still);
});

test("a torrent that dropped is let go of before it is opened again", async ({ page }) => {
  await playMock(page, { torrents: true });
  await page.clock.runFor(125_000);
  const { stops } = await film(page);
  await breaks(page);
  await page.clock.runFor(3000);
  await expect.poll(async () => (await film(page)).starts.length).toBe(2);
  expect((await film(page)).stops).toBe(stops + 1);
});

test("with nobody else left, the film goes back to the source that played well", async ({ page }) => {
  await playMock(page);
  await page.clock.runFor(125_000);
  // The same one again, the other one, and that one drops at once.
  for (let i = 0; i < 2; i++) {
    await breaks(page);
    await page.clock.runFor(3000);
    await expect(page.getByRole("button", { name: "Pause", exact: true })).toBeVisible();
  }
  await expect(page.getByText("Preview · 720p").first()).toBeVisible();
  const time = await breaks(page);
  await page.clock.runFor(3000);
  await expect.poll(async () => (await film(page)).starts.at(-1)).toBe(time);
  await page.mouse.move(300, 300);
  await expect(page.getByText("Preview · 1080p").first()).toBeVisible();
  await expect(page.getByRole("button", { name: "Pause", exact: true })).toBeVisible();
});

test("a source that starts the film over gives way to one that goes on from the place", async ({ page }) => {
  await playMock(page);
  await mock(page, "sources", 1080, 720, 480);
  for (let i = 0; i < 4; i++) await page.keyboard.press("Shift+ArrowRight");
  await page.clock.runFor(1000);
  await mock(page, "startsOver", 1);
  const time = await breaks(page);
  expect(time).toBeGreaterThan(120);
  await page.clock.runFor(4000);
  await expect.poll(async () => (await film(page)).starts).toEqual([0, time, time]);
  await expect.poll(async () => (await film(page)).time).toBeGreaterThanOrEqual(time);
  await page.mouse.move(300, 300);
  await expect(page.getByText("Preview · 480p").first()).toBeVisible();
});

test("with nobody to take the place, the film plays from the start and says so", async ({ page }) => {
  await playMock(page);
  for (let i = 0; i < 4; i++) await page.keyboard.press("Shift+ArrowRight");
  await page.clock.runFor(1000);
  await mock(page, "startsOver", 2);
  const time = await breaks(page);
  await page.clock.runFor(4000);
  await expect.poll(async () => (await film(page)).starts).toEqual([0, time, time]);
  await expect(page.getByRole("status").filter({ hasText: "This source only plays from the start" })).toBeVisible();
  await expect(page.getByRole("button", { name: "Pause", exact: true })).toBeVisible();
  expect((await film(page)).time).toBeLessThan(60);
});

// Before its first moment, a jump to the start looks like a source that ignored the place.
test("somebody who goes back to the start as the film opens isn't given another source", async ({ page }) => {
  await playMock(page);
  for (let i = 0; i < 4; i++) await page.keyboard.press("Shift+ArrowRight");
  await page.clock.runFor(1000);
  await page.getByRole("button", { name: "Back", exact: true }).click();
  await page.getByRole("link", { name: "Home", exact: true }).click();
  await expect(continueRow(page).getByRole("link").first()).toBeVisible();
  await page.clock.pauseAt(await page.evaluate(() => Date.now() + 1000));
  await continueRow(page).getByRole("link").first().click();
  await expect.poll(async () => (await film(page)).starts.length).toBe(2);
  // Its length is known (950 ms after it was asked for), its picture 300 ms away.
  await page.clock.runFor(1000);
  await page.keyboard.press("0");
  await page.clock.runFor(4000);
  const { starts, time } = await film(page);
  expect(starts[1]).toBeGreaterThan(120);
  expect(starts).toHaveLength(2);
  expect(time).toBeLessThan(60);
});

test("a film paused as its source broke is still paused on the next one", async ({ page }) => {
  await playMock(page);
  await page.getByRole("button", { name: "Pause", exact: true }).click();
  await breaks(page);
  await page.clock.runFor(3000);
  await expect(page.getByRole("button", { name: "Play", exact: true })).toBeVisible();
  const { time, starts } = await film(page);
  expect(starts).toHaveLength(2);
  await page.clock.runFor(5000);
  expect((await film(page)).time).toBe(time);
});

// mpv takes the end of the connection for the end of the file, and pauses itself there.
test("a film whose connection ended goes on by itself on the next source", async ({ page }) => {
  await playMock(page);
  const time = await breaks(page, "cutShort");
  await page.clock.runFor(3000);
  await expect.poll(async () => (await film(page)).starts).toEqual([0, time]);
  await expect(page.getByRole("button", { name: "Pause", exact: true })).toBeVisible();
  await page.clock.runFor(3000);
  expect((await film(page)).time).toBeGreaterThan(time + 2);
});

// A person's choice isn't left for being slow, only once it is over.
test("in automatic mode, a source picked by hand gets its half minute", async ({ page }) => {
  await page.clock.install();
  await openHome(page);
  await pickByHand(page, 720);
  await page.clock.runFor(8000);
  const time = await filmWaits(page);
  await page.clock.runFor(27_000);
  expect((await film(page)).starts).toEqual([0]);
  await page.clock.runFor(6000);
  await expect.poll(async () => (await film(page)).starts).toEqual([0, time]);
});

test("in manual mode a source is never changed by itself: the other is offered", async ({ page }) => {
  await playMock(page);
  await page.getByRole("button", { name: "Back", exact: true }).click();
  await page.evaluate(async () => {
    const { savePlayerPrefs } = await import("/src/lib/playerPrefs.svelte.ts" as string);
    await savePlayerPrefs({ sourceMode: "manual" });
  });
  await page.getByRole("link", { name: "Home", exact: true }).click();
  // The film goes on with the source it was left on, which counts as picked.
  await continueRow(page).getByRole("link").first().click();
  await expect(page.getByRole("button", { name: "Pause", exact: true })).toBeVisible();
  await page.clock.runFor(5000);
  const before = await film(page);
  const time = await filmWaits(page);
  await page.clock.runFor(60_000);
  expect(await film(page)).toMatchObject({ starts: before.starts, asked: before.asked });
  await page.getByRole("button", { name: "Find one automatically" }).click();
  await page.clock.runFor(3000);
  await expect.poll(async () => (await film(page)).starts).toEqual([...before.starts, time]);
  await expect(page.getByRole("button", { name: "Pause", exact: true })).toBeVisible();
});

test("a pause in the middle of the wait neither blames the source nor forgets it", async ({ page }) => {
  await playMock(page);
  await filmWaits(page);
  await page.getByRole("button", { name: "Pause", exact: true }).click();
  await page.clock.runFor(120_000);
  expect((await film(page)).starts).toHaveLength(1);
  await page.getByRole("button", { name: "Play", exact: true }).click();
  await page.clock.runFor(7000);
  expect((await film(page)).starts).toHaveLength(1);
  await page.clock.runFor(1500);
  await expect.poll(async () => (await film(page)).starts.length).toBe(2);
});

// The connection dropped, not the source: it is opened again before another takes its place.
test("a source that played well for a while is opened again once when it drops", async ({ page }) => {
  await playMock(page);
  await page.clock.runFor(125_000);
  const time = await breaks(page);
  await expect(page.getByRole("status", { name: "Going back to where it stopped" })).toBeVisible();
  await page.clock.runFor(3000);
  await expect.poll(async () => (await film(page)).starts).toEqual([0, time]);
  await expect(page.getByText("Preview · 1080p")).toBeVisible();
  // Once: the next time another one goes on.
  await page.clock.runFor(125_000);
  await breaks(page);
  await expect(page.getByRole("status", { name: "Switching sources" })).toBeVisible();
  await page.clock.runFor(3000);
  await expect(page.getByText("New source: Preview · 720p")).toBeVisible();
});

// Its picture had come: it broke off, though the second opening never shows one.
test("a source that dies for good while it plays is told from one that never played", async ({ page }) => {
  await playMock(page);
  await page.clock.runFor(125_000);
  await mock(page, "dead");
  await breaks(page);
  await page.clock.runFor(3000);
  await expect.poll(async () => (await film(page)).starts.length).toBe(2);
  await breaks(page);
  await expect.poll(async () => (await film(page)).reports).toEqual(["played", "broke"]);
  // The next one never showed anything.
  await page.clock.runFor(3000);
  await expect.poll(async () => (await film(page)).starts.length).toBe(3);
  await breaks(page);
  await expect.poll(async () => (await film(page)).reports).toEqual(["played", "broke", "failed"]);
});

test("without a network the film waits for it instead of trying other sources", async ({ page, context }) => {
  await playMock(page);
  await context.setOffline(true);
  await filmWaits(page);
  await page.clock.runFor(120_000);
  expect((await film(page)).starts).toHaveLength(1);
  await context.setOffline(false);
  await filmWaits(page, false);
  await page.clock.runFor(120_000);
  expect((await film(page)).starts).toHaveLength(1);
});

// The peers lost with the network sleep for minutes, longer than the player waits.
test("back on the network, the player says so and its torrent looks for its peers anew", async ({ page, context }) => {
  await playMock(page, { torrents: true });
  await context.setOffline(true);
  await filmWaits(page);
  await expect(page.getByRole("status").filter({ hasText: "You're offline" })).toBeVisible();
  expect((await film(page)).torrent).toEqual([]);
  await context.setOffline(false);
  await expect(page.getByText("You're offline")).toHaveCount(0);
  await expect.poll(async () => (await film(page)).torrent).toEqual(["resume"]);
});

test("a web source has no torrent to wake", async ({ page, context }) => {
  await playMock(page);
  await context.setOffline(true);
  await filmWaits(page);
  await expect(page.getByRole("status").filter({ hasText: "You're offline" })).toBeVisible();
  await context.setOffline(false);
  await expect(page.getByText("You're offline")).toHaveCount(0);
  expect((await film(page)).torrent).toEqual([]);
});

// mpv stays paused on the last frame: seeking back from there means "keep watching".
test("going back from the Up next card plays the film on", async ({ page }) => {
  await openHome(page, { episodes: true });
  await page.locator('a.card[href="/detail/series/tt2005"]').first().click();
  await page.getByRole("button", { name: /^Watch/ }).first().click();
  const pause = page.getByRole("button", { name: "Pause", exact: true });
  await expect(pause).toBeVisible();
  await page.keyboard.press("9");
  for (let i = 0; i < 5; i++) await page.keyboard.press("Shift+ArrowRight");
  const upNext = page.getByRole("dialog", { name: "Next episode" });
  await expect(upNext).toBeVisible();
  await page.keyboard.press("ArrowLeft");
  await expect(upNext).toHaveCount(0);
  await expect(pause).toBeVisible();
  const at = (await film(page)).time;
  await expect.poll(async () => (await film(page)).time).toBeGreaterThan(at);
});

test("credits somebody chose to watch go on without the card on another source too", async ({ page }) => {
  await openHome(page, { episodes: true });
  await page.locator('a.card[href="/detail/series/tt2005"]').first().click();
  await page.getByRole("button", { name: /^Watch/ }).first().click();
  const pause = page.getByRole("button", { name: "Pause", exact: true });
  await expect(pause).toBeVisible();
  await page.keyboard.press("9");
  for (const key of ["Shift+ArrowRight", "Shift+ArrowRight", "ArrowRight", "ArrowRight"]) await page.keyboard.press(key);
  const card = page.getByRole("region", { name: "Next episode" });
  await card.getByRole("button", { name: "Watch the credits" }).click();
  await expect(card).toHaveCount(0);
  await page.evaluate(() => (window as unknown as Mock).tutioMock.fail());
  await expect.poll(async () => (await film(page)).starts.length).toBe(2);
  // Its parts are known, and the film is in the credits again.
  await expect(page.locator('[data-part="credits"]')).toHaveCount(1);
  await expect(page.getByRole("button", { name: "Skip credits" })).toBeVisible();
  await expect(card).toHaveCount(0);
});

// Off screen, the Android player opens a source paused and says nothing of it: a deadline
// running there would blame source after source.
test.describe("in the Android app", () => {
  const { userAgent } = devices["Pixel 7"];
  test.use({ userAgent });
  const offScreen = (page: Page, off: boolean) =>
    page.evaluate((off) => {
      Object.defineProperty(document, "hidden", { configurable: true, get: () => off });
      document.dispatchEvent(new Event("visibilitychange"));
    }, off);

  test("a source still opening is not given up on while the app is off screen", async ({ page }) => {
    await page.clock.install();
    await openHome(page);
    await page.locator('a.card[href*="/movie/"]').first().click();
    await page.evaluate(() => (window as unknown as Mock).tutioMock.dead());
    await page.getByRole("button", { name: "Watch", exact: true }).click();
    await expect.poll(async () => (await film(page)).starts.length).toBe(1);
    await offScreen(page, true);
    await page.clock.runFor(120_000);
    expect((await film(page)).starts).toHaveLength(1);
    await expect(page.getByRole("alert")).toHaveCount(0);
    // Back in front, the deadline counts from there.
    await offScreen(page, false);
    await page.clock.runFor(15_000);
    expect((await film(page)).starts).toHaveLength(1);
    await page.clock.runFor(15_000);
    await expect.poll(async () => (await film(page)).starts.length).toBe(2);
  });

  test("the torrent rests while the app is off screen, and goes on when it is back", async ({ page }) => {
    await playMock(page, { torrents: true });
    await offScreen(page, true);
    await expect.poll(async () => (await film(page)).torrent).toEqual(["rest"]);
    await offScreen(page, false);
    await expect.poll(async () => (await film(page)).torrent).toEqual(["rest", "resume"]);
  });

  test("a torrent that opens while the app is off screen rests too", async ({ page }) => {
    await openHome(page, { torrents: true });
    await page.locator('a.card[href*="/movie/"]').first().click();
    await page.getByRole("button", { name: "Watch", exact: true }).click();
    await expect.poll(async () => (await film(page)).starts.length).toBe(1);
    // Leaving says so once; the source, once it opened, says it again.
    await offScreen(page, true);
    await expect.poll(async () => (await film(page)).torrent).toEqual(["rest", "rest"]);
  });
});

test("the audio picked by hand is kept, in this file and in the next source's", async ({ page }) => {
  await playMock(page);
  const menu = page.getByRole("button", { name: "Audio & subtitles" });
  const audio = page.getByRole("group", { name: "Audio", exact: true });
  await menu.click();
  // An audio is checked by ear: the list stays, for another one or for the subtitles beside it.
  await audio.getByRole("menuitemradio", { name: /^Brazilian Portuguese/ }).click();
  await audio.getByRole("menuitemradio", { name: /^English/ }).click();
  // The list coming again (subtitles arriving) puts nothing back.
  await tracksAgain(page);
  await expect(audio.getByRole("menuitemradio", { name: /^English/ })).toBeChecked();
  await page.keyboard.press("Escape");
  await filmWaits(page);
  await page.clock.runFor(35_000);
  await expect(page.getByText("Preview · 720p")).toBeVisible();
  // That file starts in Portuguese, and calls its English track something else.
  await menu.click();
  await expect(audio.getByRole("menuitemradio", { name: "English · Original" })).toBeChecked();
});

test("the volume bar stops at 100% in one drag, and goes louder with another or with the keys", async ({ page }) => {
  await playMock(page);
  await page.mouse.move(300, 300);
  const slider = page.getByRole("slider", { name: "Volume" });
  await page.getByRole("button", { name: "Mute" }).hover();
  await expect(slider).toBeVisible();
  const drag = async () => {
    const box = (await slider.boundingBox())!;
    const y = box.y + box.height / 2;
    await page.mouse.move(box.x + box.width * ((Number(await slider.inputValue()) / 130) * 0.9 + 0.05), y);
    await page.mouse.down();
    await page.mouse.move(box.x + box.width * 0.3, y, { steps: 3 });
    await page.mouse.move(box.x + box.width + 20, y, { steps: 5 });
    await page.mouse.up();
  };
  await slider.fill("60");
  await drag();
  await expect(slider).toHaveValue("100");
  await drag();
  await expect(slider).toHaveValue("130");
  // The number is said on the picture, as it is for the keys.
  await expect(page.getByText("130%")).toBeVisible();
  await slider.press("ArrowLeft");
  expect(Number(await slider.inputValue())).toBeGreaterThan(100);
});

test("the subtitle delay is the one shown, however often it changes or the tracks come", async ({ page }) => {
  await playMock(page);
  await page.getByRole("button", { name: "Audio & subtitles" }).click();
  const later = page.getByRole("menuitem", { name: "Show subtitles later" });
  const delay = page.locator(".sync").filter({ has: page.getByText("Subtitle timing") }).locator(".delay");
  await later.click();
  await later.click();
  await expect(delay).toHaveText("+0.2 s");
  await tracksAgain(page);
  await later.click();
  await expect(delay).toHaveText("+0.3 s");
});

// The player moves between episodes by address (`?v=`), in place of the one before: each gets a
// fresh player, and leaving goes back to the title, not through the episodes.
test("an episode picked in the player plays in place of the one before", async ({ page }) => {
  await openHome(page, { episodes: true });
  await page.locator('a.card[href="/detail/series/tt2005"]').first().click();
  await page.getByRole("button", { name: /^Watch/ }).first().click();
  const pause = page.getByRole("button", { name: "Pause" });
  await expect(pause).toBeVisible();
  const watching = page.getByRole("dialog", { name: "Episodes" }).locator('[aria-current="true"]');
  for (const n of [3, 2]) {
    await page.getByRole("button", { name: "Episodes", exact: true }).click();
    await page.getByRole("dialog", { name: "Episodes" }).getByRole("button", { name: `Part ${n}` }).click();
    await expect(page).toHaveURL(new RegExp(`/player\\?v=tt2005%3A1%3A${n}$`));
    await expect(pause).toBeVisible();
    await page.getByRole("button", { name: "Episodes", exact: true }).click();
    await expect(watching).toContainText(`Part ${n}`);
    await page.keyboard.press("Escape");
  }
  await page.keyboard.press("Escape");
  await expect(page).toHaveURL(/\/detail\/series\/tt2005$/);
  await expect(page.getByRole("heading", { name: "Show 6" }).first()).toBeVisible();
});

test("a link to the page already open goes to its top and keeps what it shows", async ({ page }) => {
  await openHome(page);
  // Choosing a profile left the address at "/", where Home links to.
  await expect(page).toHaveURL(/:\d+\/$/);
  const card = page.locator("a.card").first();
  await card.evaluate((el) => el.setAttribute("data-kept", ""));
  await page.evaluate(() => scrollTo(0, 400));
  const entries = await page.evaluate(() => history.length);
  await page.getByRole("navigation", { name: "Main" }).getByRole("link", { name: "Home", exact: true }).click();
  await expect.poll(() => page.evaluate(() => scrollY)).toBe(0);
  await expect(card).toHaveAttribute("data-kept", "");
  expect(await page.evaluate(() => history.length)).toBe(entries);
});

// A home row's "See all" links to Explore with its catalog: the choice stays, the address is
// dropped without moving the page, and Back leaves Explore.
test("Explore keeps a link's choice and drops it from the address", async ({ page }) => {
  await openHome(page);
  await page.locator('a.more[href*="type=series"]').first().click();
  await expect(page).toHaveURL(/\/discover$/);
  await expect(page.locator('a.card[href*="/series/"]').first()).toBeVisible();
  await page.goBack();
  await expect(page).toHaveURL(/\/(\?seed)?$/);
});

test("adding a profile from \"Who's watching?\" opens the editor and leaves the address", async ({ page }) => {
  await fixedCinemeta(page);
  await page.goto("/?seed");
  await page.getByRole("dialog", { name: "Who's watching?" }).getByRole("button", { name: "Add profile" }).click();
  // Nothing was open before it: a cold dev server still has Settings to compile.
  await expect(page).toHaveURL(/\/settings#perfis$/, { timeout: 15_000 });
  await expect(page.getByLabel("Name", { exact: true })).toBeVisible();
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

// The followed series' episodes by day, a page of the library; an episode opens its title.
test("the calendar lists the followed series' episodes by day", async ({ page }) => {
  await openHome(page);
  await page.getByRole("link", { name: "Library", exact: true }).first().click();
  await page.getByRole("link", { name: "Calendar" }).click();
  await expect(page.getByRole("heading", { name: "Calendar", level: 1 })).toBeVisible();
  await expect(page.getByRole("heading", { name: "Coming up" })).toBeVisible();
  await expect(page.getByRole("heading", { name: "Just out" })).toBeVisible();
  await page.getByRole("link", { name: /Show 1 S1 E5/ }).click();
  await expect(page).toHaveURL(/\/detail\/series\/tt2000\?video=tt2000%3A1%3A5$/);
  await expect(page.getByRole("heading", { name: "Show 1" }).first()).toBeVisible();
});

test("another device's changes come in without the calendar going away", async ({ page }) => {
  await openHome(page);
  await page.getByRole("link", { name: "Library", exact: true }).first().click();
  await page.getByRole("link", { name: "Calendar" }).click();
  const episode = page.getByRole("link", { name: /Show 1 S1 E5/ });
  await expect(episode).toBeVisible();
  const blinked = await page.evaluate(async () => {
    let gone = false;
    const watch = new MutationObserver(() => (gone ||= !!document.querySelector(".loading")));
    watch.observe(document.body, { childList: true, subtree: true });
    window.dispatchEvent(new CustomEvent("mock:sync-changed", { detail: null }));
    await new Promise((r) => setTimeout(r, 800));
    watch.disconnect();
    return gone;
  });
  expect(blinked).toBe(false);
  await expect(episode).toBeVisible();
});

test("Back finds the search as it was, also when a sync came in meanwhile", async ({ page }) => {
  await openHome(page);
  await search(page, "film 2");
  await page.locator('main a[href*="/movie/"]').first().click();
  await expect(page).toHaveURL(/\/detail\//);
  await page.evaluate(() => window.dispatchEvent(new CustomEvent("mock:sync-changed", { detail: null })));
  await page.goBack();
  await expect(page.getByRole("textbox", { name: "Search" })).toHaveValue("film 2");
  await expect(page.locator('main a[href*="/movie/"]').first()).toBeVisible();
});

// Cast and directors open a person's page; their titles open title pages.
test("a name in the cast opens the person's page, and their titles open", async ({ page }) => {
  await openHome(page);
  await page.locator('a.card[href*="/movie/"]').first().click();
  await expect(page.getByRole("link", { name: "Di Rector" })).toBeVisible();
  await page.getByRole("link", { name: "Ann Actor" }).click();
  await expect(page.getByRole("heading", { name: "Ann Actor", level: 1 })).toBeVisible();
  const titles = page.getByRole("region", { name: "Movies and series" });
  await expect(titles.locator("a.card")).not.toHaveCount(0);
  await titles.locator('a.card[href*="/series/"]').first().click();
  await expect(page).toHaveURL(/\/detail\/series\/tt200\d$/);
});

test("going back to a person's page finds it where it was left", async ({ page }) => {
  await page.setViewportSize({ width: 375, height: 600 });
  await openHome(page);
  await page.locator('a.card[href*="/movie/"]').first().click();
  await page.getByRole("link", { name: "Ann Actor" }).click();
  const titles = page.getByRole("region", { name: "Movies and series" }).locator("a.card");
  const last = titles.last();
  await last.scrollIntoViewIfNeeded();
  // Where the page was at the click: Playwright may scroll some more to reach the card.
  await page.evaluate(() => {
    addEventListener("click", () => Object.assign(window, { leftAt: scrollY }), { capture: true, once: true });
  });
  await last.click();
  // The title's page is there: Back before that is no way back from it.
  await expect(page.getByRole("button", { name: "Lists" })).toBeVisible();
  await page.goBack();
  await expect(last).toBeInViewport();
  const left = await page.evaluate(() => (window as unknown as { leftAt: number }).leftAt);
  expect(left).toBeGreaterThan(100);
  expect(await page.evaluate(() => scrollY)).toBeCloseTo(left, -1);
  // Somebody else's page is not that one.
  await page.goBack();
  await page.getByRole("link", { name: "Bo Actor" }).click();
  await expect(page.getByRole("heading", { name: "Bo Actor", level: 1 })).toBeVisible();
});

test("the profile menu doesn't stay open over the page somebody went to", async ({ page }) => {
  await openHome(page);
  await page.getByRole("button", { name: /Switch profile/ }).click();
  await expect(page.getByRole("menu")).toBeVisible();
  await page.keyboard.press("/");
  await expect(page.getByRole("textbox", { name: "Search" })).toBeFocused();
  await expect(page.getByRole("menu")).toHaveCount(0);
});

test("settings say that watching a torrent also shares it", async ({ page }) => {
  await openHome(page);
  await page.getByRole("link", { name: "Settings" }).first().click();
  await expect(page.getByLabel("Torrents")).toHaveAccessibleDescription(/also shares it.*your IP address/);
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

// What is kept is "start without them", the name it always had; what is asked is the opposite.
test("Show subtitles, turned off, is kept as starting without them", async ({ page }) => {
  await openHome(page);
  await page.getByRole("link", { name: "Settings" }).first().click();
  const show = page.getByRole("checkbox", { name: "Show subtitles" });
  await expect(show).toBeChecked();
  await page.locator("label.switch", { has: show }).click();
  await expect(page.getByRole("status").filter({ hasText: "Saved" })).toBeVisible();
  const kept = () =>
    page.evaluate(async () => {
      const { api } = await import("/src/lib/api.ts" as string);
      return (await api.playerPrefs()).subsOff;
    });
  expect(await kept()).toBe(true);
  await page.getByRole("link", { name: "Home" }).first().click();
  await page.getByRole("link", { name: "Settings" }).first().click();
  await expect(show).not.toBeChecked();
});

// PINs and kids profiles are set on the account's page: whoever looks for them here is told.
test("the profile's editor says what a PIN or a kids profile needs", async ({ page }) => {
  await openHome(page);
  await page.getByRole("link", { name: "Settings" }).first().click();
  await page.getByRole("button", { name: "Add profile" }).click();
  await expect(page.getByText("For a kids profile or a PIN, create a free account.")).toBeInViewport();
  await page.locator(".locks").getByRole("link", { name: "Account" }).click();
  await expect(page.locator("#sync").getByLabel("Email")).toBeInViewport();
});

// Off by default, switched on and kept (the browser preview stands in for the desktop app).
test("a sound mode chosen while watching stays for the next titles and shows in settings", async ({ page }) => {
  await openHome(page);
  await page.locator('a.card[href*="/movie/"]').first().click();
  await page.getByRole("button", { name: "Watch", exact: true }).click();
  await expect(page.getByRole("button", { name: "Pause" })).toBeVisible();
  await page.getByRole("button", { name: "Audio & subtitles" }).click();
  const menu = page.getByRole("menu", { name: "Audio & subtitles" });
  const modes = menu.getByRole("group", { name: "Sound" });
  await expect(modes.getByRole("menuitemradio", { name: "Original" })).toHaveAttribute("aria-checked", "true");
  // By keyboard, too: the modes follow the audio tracks in the same column.
  await modes.getByRole("menuitemradio", { name: "Original" }).focus();
  await page.keyboard.press("ArrowDown");
  await expect(modes.getByRole("menuitemradio", { name: "Clearer voices" })).toBeFocused();
  await page.keyboard.press("Enter");
  // The menu stays open: modes are compared by ear.
  await expect(modes.getByRole("menuitemradio", { name: "Clearer voices" })).toHaveAttribute("aria-checked", "true");
  await expect(menu).toBeVisible();
  // Out of the player (Esc closes the menu first), then to Settings.
  await page.keyboard.press("Escape");
  await expect(menu).toBeHidden();
  await page.getByRole("button", { name: "Back", exact: true }).click();
  await page.getByRole("link", { name: "Settings" }).first().click();
  const sound = page.getByRole("radiogroup", { name: "Sound" });
  await expect(sound.getByRole("radio", { name: /^Clearer voices Speech stands out/ })).toBeChecked();
  await sound.getByRole("radio", { name: /^Even volume/ }).click();
  await expect(sound.getByRole("radio", { name: /^Even volume/ })).toBeChecked();
  await sound.getByRole("radio", { name: /^Night Whispers/ }).click();
  await expect(sound.getByRole("radio", { checked: true })).toHaveAccessibleName(/^Night/);
  await expect(page.getByRole("slider", { name: "Starting volume" })).toHaveAttribute("max", "130");
});

test("settings switch Discord's \"Watching\" on and keep it", async ({ page }) => {
  await openHome(page);
  await page.getByRole("link", { name: "Settings" }).first().click();
  const discord = page.getByRole("checkbox", { name: "Show what I'm watching on Discord" });
  await expect(discord).not.toBeChecked();
  // The box itself is drawn by its label (a switch): the click goes there.
  await page.locator("label.switch", { has: discord }).click();
  await expect(discord).toBeChecked();
  await page.getByRole("link", { name: "Home" }).first().click();
  await page.getByRole("link", { name: "Settings" }).first().click();
  await expect(page.getByRole("checkbox", { name: "Show what I'm watching on Discord" })).toBeChecked();
});

const linkArrives = (page: Page, address: string) =>
  page.evaluate((detail) => dispatchEvent(new CustomEvent("mock:addon-link", { detail })), address);

test("settings let install links open Tutio, and keep it", async ({ page }) => {
  await openHome(page);
  await page.getByRole("link", { name: "Settings" }).first().click();
  const links = page.getByRole("checkbox", { name: "Open “Install” links with Tutio" });
  await expect(links).not.toBeChecked();
  await page.locator("#complementos label.switch", { has: links }).click();
  await expect(links).toBeChecked();
  await page.getByRole("link", { name: "Home" }).first().click();
  await page.getByRole("link", { name: "Settings" }).first().click();
  await expect(links).toBeChecked();
});

test("an install link fills in the address and waits for the person, never over a film", async ({ page }) => {
  await openHome(page);
  await page.locator('a.card[href*="/movie/"]').first().click();
  await page.getByRole("button", { name: "Watch", exact: true }).click();
  await expect(page).toHaveURL(/\/player/);
  await linkArrives(page, "https://addon.example/key=secret/manifest.json");
  await page.waitForTimeout(300);
  await expect(page).toHaveURL(/\/player/);
  await page.keyboard.press("Escape");
  await expect(page).toHaveURL(/\/addons$/);
  const address = page.getByLabel("Add-on address");
  await expect(address).toHaveValue("https://addon.example/key=secret/manifest.json");
  // Who asks is said without the key, and it says so only of that address.
  const asked = page.getByRole("status").filter({ hasText: "A page asked to install the add-on at addon.example" });
  await expect(asked).toBeVisible();
  // Enter goes nowhere: the button is not under the person's fingers. (Trying to install says
  // here that a browser can't.)
  const tried = page.getByRole("alert");
  await page.keyboard.press("Enter");
  await page.waitForTimeout(300);
  await expect(tried).toHaveCount(0);
  await address.fill("https://other.example/manifest.json");
  await expect(asked).toHaveCount(0);
  // Another one, with the page already open.
  await linkArrives(page, "https://second.example/manifest.json");
  await expect(address).toHaveValue("https://second.example/manifest.json");
  // The Enter that let the browser open Tutio may still be down: the field no longer has the focus.
  await page.keyboard.press("Enter");
  await page.waitForTimeout(300);
  await expect(tried).toHaveCount(0);
  await page.locator("form").getByRole("button", { name: "Install" }).click();
  await expect(tried).toBeVisible();
});

test("a source add-on says how it has been answering and, opened, what went wrong and when", async ({ page }) => {
  await openHome(page, { health: "down" });
  await page.getByRole("link", { name: "Add-ons" }).first().click();
  // Only the one that gives sources has a health: Cinemeta gives none.
  const line = page.locator("main li summary");
  await expect(line).toHaveText("Not answering");
  await expect(page.locator("main li", { has: page.locator("summary") })).toContainText("Preview");
  const why = page.getByText("8× couldn't be reached");
  await expect(why).toBeHidden();
  await line.press("Enter");
  await expect(why).toBeVisible();
  await expect(page.getByText("2 days ago")).toBeVisible();
  // Each day says its own when pointed at; the legend is back when the pointer leaves.
  const days = page.getByRole("slider", { name: /^Last 30 days: \d+ of \d+ requests$/ });
  const { width, height } = (await days.boundingBox())!;
  await days.hover({ position: { x: width - 2, y: height / 2 } });
  await expect(page.getByText(/: 0 of \d+ requests$/)).toBeVisible();
  await days.hover({ position: { x: 2, y: height / 2 } });
  await expect(page.getByText(/: 2 of 2 requests, [\d.]+ sec$/)).toBeVisible();
  await line.hover();
  await expect(page.getByText("failed", { exact: true })).toBeVisible();
  // By the keyboard too, from today back, and read out.
  await line.press("Tab");
  await expect(days).toBeFocused();
  await expect(days).toHaveAttribute("aria-valuetext", /: 0 of \d+ requests$/);
  await days.press("Home");
  await expect(days).toHaveAttribute("aria-valuetext", /: 2 of 2 requests, [\d.]+ sec$/);
  await expect(page.getByText(/: 2 of 2 requests, [\d.]+ sec$/)).toBeVisible();
  await days.press("ArrowLeft");
  await expect(days).toHaveAttribute("aria-valuenow", "1");
});

test("an install link waits for \"Who's watching?\" and for the first-launch guide, the last one of many", async ({ page }) => {
  await fixedCinemeta(page);
  const address = page.getByLabel("Add-on address");
  await page.goto("/?seed");
  const gate = page.getByRole("dialog", { name: "Who's watching?" });
  await expect(gate).toBeVisible();
  for (const host of ["one", "two", "three"]) await linkArrives(page, `https://${host}.example/manifest.json`);
  await page.waitForTimeout(300);
  await expect(gate).toBeVisible();
  await expect(page).toHaveURL(/\/\?seed$/);
  await gate.getByRole("button", { name: /Felipe/ }).click();
  await expect(address).toHaveValue("https://three.example/manifest.json");
  await expect(page).toHaveURL(/\/addons$/);

  const guide = await openFirstLaunch(page);
  await linkArrives(page, "https://first.example/manifest.json");
  await page.waitForTimeout(300);
  await expect(guide).toBeVisible();
  await guide.getByRole("button", { name: "Skip setup" }).click();
  await expect(address).toHaveValue("https://first.example/manifest.json");
});

test("settings connect Trakt with a code, show who is connected, and disconnect", async ({ page }) => {
  await openHome(page);
  await page.getByRole("link", { name: "Settings" }).first().click();
  const services = page.locator("section#servicos");
  await expect(services.getByRole("heading", { name: "Connected services" })).toBeVisible();
  const trakt = services.locator("li", { hasText: "Trakt" });
  await trakt.getByRole("button", { name: "Connect" }).click();
  // The code to type on Trakt's site, big, with the address and a button to open it.
  await expect(trakt.getByText("5055CC52")).toBeVisible();
  await expect(trakt.getByText("https://trakt.tv/activate")).toBeVisible();
  await expect(trakt.getByRole("button", { name: "Open Trakt" })).toBeVisible();
  // The first question fails (on a phone, the network can go while the browser is in front):
  // it says so and asks again.
  await expect(trakt.getByText("Trying again")).toBeVisible();
  // The mock approves on its second poll. The history there comes in by itself, and says when it
  // is in.
  await expect(trakt.getByText("Your history there is coming in.")).toBeVisible({ timeout: 10_000 });
  await expect(trakt.getByText("Connected as felipe-trakt")).toBeVisible();
  await expect(trakt.getByText("5055CC52")).toHaveCount(0);
  await expect(trakt.getByText("Brought in: 12 watched, 2 in progress.")).toBeVisible();
  await expect(trakt.getByText(/History brought in/)).toBeVisible();
  await trakt.getByRole("button", { name: "Import now" }).click();
  await expect(trakt.getByRole("button", { name: "Importing…" })).toBeDisabled();
  await expect(trakt.getByText("Brought in: 12 watched, 2 in progress.")).toBeVisible();
  await expect(trakt.getByText(/older items stayed on Trakt/)).toHaveCount(0);
  await trakt.getByRole("button", { name: "Disconnect" }).click();
  await expect(trakt.getByRole("button", { name: "Connect" })).toBeVisible();
  await expect(trakt.getByText("Not connected")).toBeVisible();
});

// Its yes can come as the person leaves: nothing else would ask for the history for hours.
test("a service that confirms as Settings is left brings its history in all the same", async ({ page }) => {
  await openHome(page);
  await page.getByRole("link", { name: "Settings" }).first().click();
  const trakt = page.locator("section#servicos li", { hasText: "Trakt" });
  await expect(trakt.getByRole("button", { name: "Connect" })).toBeVisible();
  await page.clock.install();
  await page.clock.pauseAt(Date.now() + 1000);
  await trakt.getByRole("button", { name: "Connect" }).click();
  await expect(trakt.getByText("5055CC52")).toBeVisible();
  // Three questions, a second apart: no answer, not yet, and the yes, still on its way.
  for (let i = 0; i < 3; i++) await page.clock.runFor(1000);
  await expect(trakt.getByText("5055CC52")).toBeVisible();
  await page.getByRole("link", { name: "Home" }).first().click();
  await page.clock.runFor(300);
  await expect(trakt).toHaveCount(0);
  await page.clock.runFor(5000);
  await page.clock.resume();
  await page.getByRole("link", { name: "Settings" }).first().click();
  await expect(trakt.getByText(/History brought in/)).toBeVisible();
});

// A build that can't reach Trakt says nothing about it.
test("only the services this version reaches are named", async ({ page }) => {
  await page.goto("/?seed&notrakt");
  await page.getByRole("dialog", { name: "Who's watching?" }).getByRole("button", { name: /Felipe/ }).click();
  await page.getByRole("link", { name: "Settings" }).first().click();
  const services = page.locator("section#servicos");
  await expect(services.getByRole("listitem")).toHaveCount(1);
  await expect(services).not.toContainText("Trakt");
});

test("an import too long for the account's sync room says how much stayed on the service", async ({ page }) => {
  await openHome(page, { fullHistory: true });
  await page.getByRole("link", { name: "Settings" }).first().click();
  const trakt = page.locator("section#servicos li", { hasText: "Trakt" });
  await trakt.getByRole("button", { name: "Connect" }).click();
  await expect(trakt.getByText(/4,?210 older items stayed on Trakt/)).toBeVisible({ timeout: 10_000 });
});

/** Errors the page didn't handle (an unhandled rejection included) while `run` ran. */
async function pageErrors(page: Page, run: () => Promise<void>) {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await run();
  return errors;
}

test("the hero's library button tells when a save fails and goes back", async ({ page }) => {
  await openHome(page, { wide: true, fail: "library_add" });
  const hero = page.getByRole("region", { name: "Featured" });
  const errors = await pageErrors(page, async () => {
    await hero.getByRole("button", { name: "Library", exact: true }).click();
    await expect(page.getByRole("status").filter({ hasText: "Couldn't update your library" })).toBeVisible();
  });
  await expect(hero.getByRole("button", { name: "Library", exact: true })).toHaveAttribute("aria-pressed", "false");
  expect(errors).toEqual([]);
});

test("removing a resume card that fails tells the person", async ({ page }) => {
  await openHome(page, { fail: "progress_remove" });
  const remove = page.getByRole("button", { name: /^Remove .+ from Continue watching$/ }).first();
  const errors = await pageErrors(page, async () => {
    await remove.click();
    await expect(page.getByRole("status").filter({ hasText: "Couldn't remove it" })).toBeVisible();
  });
  expect(errors).toEqual([]);
});

test("a language that can't be saved is told and the choice goes back", async ({ page }) => {
  await openHome(page, { fail: "language_set" });
  await page.getByRole("link", { name: "Settings" }).first().click();
  const select = page.getByLabel("Tutio's language");
  const errors = await pageErrors(page, async () => {
    await select.selectOption("pt-BR");
    await expect(page.getByRole("status").filter({ hasText: "Couldn't change the language" })).toBeVisible();
  });
  await expect(select).toHaveValue("en");
  expect(errors).toEqual([]);
});

// R-SET-6: as on Netflix, what a person chooses follows them; the device's stays for everybody.
test("each profile has its own language and playback, the device's stay", async ({ page }) => {
  await openHome(page);
  await page.getByRole("link", { name: "Settings" }).first().click();
  // Each section says whose it is.
  await expect(page.locator("#idioma")).toContainText("Only for your profile.");
  await expect(page.locator("#fontes")).toContainText("For every profile on this device.");
  await page.getByRole("radio", { name: "Save data (720p)" }).click();
  await page.getByText("Skip intros and recaps").click();
  await page.getByLabel("Tutio's language").selectOption("pt-BR");
  await expect(page.locator("#idioma")).toContainText("Só no seu perfil.");
  // Ana never chose one: hers is what this device opened in.
  await page.locator("ul.profiles li").filter({ hasText: "Ana" }).getByRole("button", { name: "Usar" }).click();
  await expect(page.getByRole("checkbox", { name: "Skip intros and recaps" })).not.toBeChecked();
  await expect(page.getByRole("radio", { name: "Save data (720p)" })).toBeChecked();
  await page.locator("ul.profiles li").filter({ hasText: "Felipe" }).getByRole("button", { name: "Use" }).click();
  await expect(page.getByRole("checkbox", { name: "Pular aberturas e resumos" })).toBeChecked();
});

test("a home switch that can't be saved is told and flips back", async ({ page }) => {
  await openHome(page, { fail: "setting_set:ui" });
  await page.getByRole("link", { name: "Settings" }).first().click();
  const box = page.getByRole("checkbox", { name: "Top 10" });
  await expect(box).toBeChecked();
  const errors = await pageErrors(page, async () => {
    await page.locator("#inicio").getByText("Top 10").click();
    await expect(page.getByRole("status").filter({ hasText: "Couldn't save that change" })).toBeVisible();
  });
  await expect(box).toBeChecked();
  expect(errors).toEqual([]);
});

// A removal that fails stops the clearing and says so. Failures were counted as cleared: the
// same list went round fifty times and "Removed 1000 titles" showed while nothing was removed.
test("clearing Continue watching that fails says so, not how many went", async ({ page }) => {
  await openHome(page, { fail: "progress_remove" });
  await page.getByRole("link", { name: "Settings" }).first().click();
  const row = page.locator(".maint").filter({ hasText: "Clear Continue watching" });
  await row.getByRole("button", { name: "Clear" }).click();
  const errors = await pageErrors(page, async () => {
    await expect(row).toContainText("Press Clear again to confirm.");
    await row.getByRole("button", { name: "Clear" }).click();
    await expect(page.getByRole("status").filter({ hasText: "Something went wrong" })).toBeVisible();
  });
  await expect(page.getByText(/Removed \d+ titles? from Continue watching/)).toHaveCount(0);
  expect(errors).toEqual([]);
});

// Someone moving through the page with the keyboard keeps the slide they reached.
test("keyboard focus in the hero holds its slide", async ({ page }) => {
  await openHome(page, { wide: true });
  await page.mouse.move(640, 715); // off the hero: a resting mouse holds it too
  const hero = page.getByRole("region", { name: "Featured" });
  const library = hero.getByRole("button", { name: "Library", exact: true });
  await expect(library).toBeEnabled();
  await expect(page.locator(".hero .dots")).not.toHaveClass(/paused/);
  await hero.getByRole("link", { name: "Watch" }).focus();
  await page.keyboard.press("Tab");
  await expect(library).toBeFocused();
  await expect(page.locator(".hero .dots")).toHaveClass(/paused/);
});

// An endless animation keeps the page drawing frames, and the app's CPU up, while nothing
// changes: the shimmer of a card past the row's edge, or of a row not fetched yet, waited there
// for good (hundreds of them on a real home), and the hero's progress bar went on out of sight.
test("an idle home draws nothing endlessly, and the hero holds once scrolled past", async ({ page }) => {
  await openHome(page, { wide: true });
  await page.mouse.move(640, 715); // off the hero
  const endless = () =>
    page.evaluate(
      () =>
        document
          .getAnimations()
          .filter((a) => a.playState === "running" && a.effect?.getTiming().iterations === Infinity).length,
    );
  await expect.poll(endless, { timeout: 10_000 }).toBe(0);
  const dots = page.locator(".hero .dots");
  await expect(dots).not.toHaveClass(/paused/);
  await page.evaluate(() => window.scrollTo(0, document.body.scrollHeight));
  await expect(dots).toHaveClass(/paused/);
  await page.evaluate(() => window.scrollTo(0, 0));
  await expect(dots).not.toHaveClass(/paused/);
});

test.describe("on a phone", () => {
  const { defaultBrowserType: _, ...phone } = devices["Pixel 7"];
  test.use(phone);

  // A tap focuses the dot and nothing ever blurs it on a phone: rotation must not stop for good.
  test("the hero keeps rotating after a tap on its dots", async ({ page }) => {
    await openHome(page, { wide: true, touch: true });
    const dots = page.locator(".hero .dots");
    await expect(dots).not.toHaveClass(/paused/);
    await dots.getByRole("button").nth(1).tap();
    await expect(dots.getByRole("button").nth(1)).toHaveAttribute("aria-current", "true");
    await expect(dots).not.toHaveClass(/paused/);
    // It moves on by itself (SLIDE_MS is 9 s).
    await expect(dots.getByRole("button").nth(2)).toHaveAttribute("aria-current", "true", { timeout: 15_000 });
  });

  test("the line that says how an add-on is doing is easy to hit with a finger", async ({ page }) => {
    await openHome(page, { touch: true });
    for (const name of ["Settings", "Add-ons"]) await page.getByRole("link", { name, exact: true }).locator("visible=true").first().tap();
    const line = page.locator("main li summary");
    await expect(line).toHaveText(/^Working well/);
    expect((await line.boundingBox())!.height).toBeGreaterThanOrEqual(40);
    await line.tap();
    await expect(page.getByText("Last 7 days")).toBeVisible();
  });
});

// Search that couldn't reach any add-on offers to try again, instead of a dead end.
test("a search that fails offers to try again", async ({ page }) => {
  await openHome(page, { fail: "search" });
  await page.getByRole("link", { name: "Search" }).first().click();
  await page.getByRole("textbox", { name: "Search" }).fill("film");
  await page.keyboard.press("Enter");
  await expect(page.getByText("Your add-ons couldn't be reached")).toBeVisible();
  await expect(page.getByRole("button", { name: "Try again" })).toBeVisible();
});

/** Opens Search and types `q`, waiting for its results. */
async function search(page: Page, q: string) {
  await page.getByRole("link", { name: "Search" }).locator("visible=true").first().click();
  await page.getByRole("textbox", { name: "Search" }).fill(q);
  await expect(page.getByRole("status").filter({ hasText: `“${q}”` })).toBeAttached();
}
const topResult = (page: Page) => page.locator("section").filter({ has: page.getByRole("heading", { name: /^Top results?$/ }) });

// The series that was typed is the top result and its row comes first, though the add-on sends
// films first (R-DESC-4).
test("search puts the title that was typed on top and its row first", async ({ page }) => {
  await openHome(page);
  await search(page, "show 3");
  await expect(topResult(page).getByRole("link")).toHaveCount(1);
  await expect(topResult(page).getByRole("link", { name: /Show 3.*Series.*2024/ })).toBeVisible();
  await expect(page.locator(".results h2")).toHaveText([/Top result/, /Series/, /Movies/]);
  // Nothing by that name: rows only.
  await search(page, "zzz");
  await expect(topResult(page)).toHaveCount(0);
  await expect(page.locator(".results h2")).toHaveText([/Movies/, /Series/]);
});

test("search shows one kind of title when asked, also while the words change", async ({ page }) => {
  await openHome(page);
  await search(page, "show 3");
  const kinds = page.getByRole("group", { name: "Type" });
  await kinds.getByRole("button", { name: "Movies" }).click();
  await expect(page.locator(".results h2")).toHaveText([/Movies/]);
  await search(page, "film 2");
  await expect(kinds.getByRole("button", { name: "Movies" })).toHaveAttribute("aria-pressed", "true");
  await expect(topResult(page).getByRole("link", { name: /^Film 2/ })).toBeVisible();
  // An emptied box starts over.
  await page.getByRole("button", { name: "Clear" }).first().click();
  await expect(page.getByRole("textbox", { name: "Search" })).toBeFocused();
  await search(page, "film 2");
  await expect(kinds.getByRole("button", { name: "All" })).toHaveAttribute("aria-pressed", "true");
});

// Back from a title the search is as it was left: words, kind, scroll, and the card that was
// opened has the focus (not the box: on a phone that would bring the keyboard up).
for (const touch of [false, true]) {
  test(`going back to a search finds it as it was left${touch ? " on a phone" : ""}`, async ({ page }) => {
    await page.setViewportSize(touch ? { width: 390, height: 500 } : { width: 1280, height: 420 });
    await openHome(page);
    await search(page, "show 3");
    await page.getByRole("group", { name: "Type" }).getByRole("button", { name: "Series" }).click();
    const card = page.locator(".list").getByRole("link", { name: /Show 8/ });
    await card.scrollIntoViewIfNeeded();
    const left = await page.evaluate(() => scrollY);
    expect(left).toBeGreaterThan(50);
    await card.click();
    await expect(page.getByRole("heading", { name: "Show 8", level: 1 })).toBeVisible();
    await page.goBack();
    await expect(page.getByRole("textbox", { name: "Search" })).toHaveValue("show 3");
    await expect(page.getByRole("button", { name: "Series", exact: true })).toHaveAttribute("aria-pressed", "true");
    await expect(card).toBeFocused();
    await expect.poll(() => page.evaluate((y) => Math.abs(scrollY - y), left)).toBeLessThan(3);
  });
}

// The same for the other pages of titles: their rows and lists are there at once, so the page is
// long enough to go back to where it was.
test("going back to Home, Explore and the Library finds the place", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 300 });
  await openHome(page);
  const openAndReturn = async (card: Locator) => {
    await card.scrollIntoViewIfNeeded();
    await expect(card).toBeVisible();
    // Where the page is as the card is pressed: the click may scroll it out from under the bar.
    await card.evaluate((el) => el.addEventListener("click", () => sessionStorage.setItem("test.left", String(scrollY)), { once: true }));
    await card.click();
    const left = Number(await page.evaluate(() => sessionStorage.getItem("test.left")));
    expect(left).toBeGreaterThan(100);
    await expect(page).toHaveURL(/\/detail\//);
    await expect(page.locator("h1").first()).toBeVisible();
    await page.goBack();
    await expect(page).not.toHaveURL(/\/detail\//);
    // At once and for good: not after the lists were asked for again.
    await expect.poll(() => page.evaluate((y) => Math.abs(scrollY - y), left)).toBeLessThan(3);
    await page.waitForTimeout(300);
    expect(await page.evaluate((y) => Math.abs(scrollY - y), left)).toBeLessThan(3);
  };
  const row = page.locator(".rows > .slot").filter({ has: page.getByRole("heading", { name: "Top 10 series" }) });
  await page.evaluate(() => window.scrollTo(0, document.body.scrollHeight));
  await openAndReturn(row.locator("a.card").first());

  await page.getByRole("link", { name: "Discover", exact: true }).first().click();
  await page.getByRole("navigation", { name: "Discover" }).getByRole("link", { name: "Explore" }).click();
  await page.getByRole("group", { name: "Type" }).getByRole("button", { name: "Series" }).click();
  await openAndReturn(page.locator(".poster-grid").getByRole("link", { name: /Show 8/ }));
  await expect(page.getByRole("group", { name: "Type" }).getByRole("button", { name: "Series" })).toHaveAttribute("aria-pressed", "true");

  // A list of the profile's own stays the one shown.
  await page.locator(".poster-grid a.card").first().click();
  await page.getByRole("button", { name: "Lists", exact: true }).click();
  await page.getByRole("textbox", { name: "New list" }).fill("Weekend");
  await page.getByRole("button", { name: "Create" }).click();
  await expect(page.getByRole("checkbox", { name: "Weekend" })).toBeChecked();
  await page.getByRole("link", { name: "Library" }).first().click();
  await page.getByRole("group", { name: "Library and lists" }).getByRole("button", { name: "Weekend" }).click();
  await page.locator(".poster-grid a.card").first().click();
  await expect(page).toHaveURL(/\/detail\//);
  await expect(page.locator("h1").first()).not.toHaveText("Weekend");
  await page.goBack();
  await expect(page.getByRole("heading", { name: "Weekend", level: 1 })).toBeVisible();
  await expect(page.locator(".poster-grid a.card")).toHaveCount(1);
});

// On a slow phone the page is still being laid out when it is scrolled back, and the browser took
// that for something growing above: about one time in three it moved a screen further down.
test("on a slow phone going back to Home doesn't slide away", async ({ page }) => {
  test.slow();
  await page.setViewportSize({ width: 1280, height: 300 });
  await openHome(page);
  await page.addStyleTag({ content: "main { padding-bottom: 700px !important }" });
  await page.evaluate(() => window.scrollTo(0, 690));
  const card = page.locator(".rows > .slot").filter({ has: page.getByRole("heading", { name: "Top 10 series" }) }).locator("a.card").first();
  await card.scrollIntoViewIfNeeded();
  const slow = await page.context().newCDPSession(page);
  await slow.send("Emulation.setCPUThrottlingRate", { rate: 4 });
  const landed: number[] = [];
  for (let i = 0; i < 10; i++) {
    await card.evaluate((el) => el.addEventListener("click", () => sessionStorage.setItem("test.left", String(scrollY)), { once: true }));
    await card.click();
    await expect(page).toHaveURL(/\/detail\//);
    await expect(page.getByRole("button", { name: "Lists", exact: true })).toBeVisible();
    await page.goBack();
    await expect(card).toBeAttached();
    await page.waitForTimeout(1000);
    const off = await page.evaluate(() => Math.abs(scrollY - Number(sessionStorage.getItem("test.left"))));
    landed.push(Math.round(off));
    if (off > 3) break;
  }
  expect(landed.filter((off) => off > 3)).toEqual([]);
});

// Pages fade into one another, and SvelteKit draws the new one after the fade has begun, also
// when the person has gone somewhere else meanwhile: the address said Home and the title's page
// stayed for good. A slow phone gives plenty of time for it.
for (const leave of ["Back", "another link"]) {
  test(`leaving a page as it fades in goes there (${leave})`, async ({ page }) => {
    await openHome(page);
    await page.evaluate((leave) => {
      const push = history.pushState;
      history.pushState = function (...to) {
        push.apply(history, to);
        history.pushState = push;
        document.body.dataset.left = "";
        if (leave === "Back") history.back();
        else document.querySelector<HTMLElement>('nav a[href="/"]')?.click();
      };
    }, leave);
    await page.locator('a.card[href*="/movie/"]').first().click();
    await expect(page.locator("body[data-left]")).toBeAttached();
    await expect(page).toHaveURL(/\/$/);
    await page.waitForTimeout(500);
    await expect(page.locator(".rows")).toBeVisible();
    await expect(page.getByRole("button", { name: "Lists", exact: true })).toHaveCount(0);
    // And the next one opens as always.
    await page.locator('a.card[href*="/movie/"]').first().click();
    await expect(page.getByRole("button", { name: "Lists", exact: true })).toBeVisible();
    await page.goBack();
    await expect(page.locator(".rows")).toBeVisible();
  });
}

test("leaving a search before its answer doesn't leave it waiting for good", async ({ page }) => {
  await openHome(page);
  await page.getByRole("link", { name: "Search" }).first().click();
  // Left with the letters just typed, before anything was asked.
  await page.getByRole("textbox", { name: "Search" }).fill("show 3");
  await page.getByRole("link", { name: "Library" }).first().click();
  await expect(page.getByRole("heading", { name: "Library", level: 1 })).toBeVisible();
  await page.goBack();
  await expect(page.getByRole("textbox", { name: "Search" })).toHaveValue("show 3");
  await expect(topResult(page)).toBeVisible();
});

test("Escape closes the lists right after opening them", async ({ page }) => {
  await openHome(page);
  await page.locator('a.card[href*="/movie/"]').first().click();
  const lists = page.getByRole("button", { name: "Lists", exact: true });
  await lists.click();
  await expect(page.getByText("No lists yet")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByText("No lists yet")).toHaveCount(0);
  await expect(lists).toBeFocused();
});

for (const locale of ["en-US", "pt-BR", "es-ES", "fr-FR", "de-DE"]) {
  test.describe(`in a narrow window, ${locale}`, () => {
    test.use({ viewport: { width: 760, height: 700 }, locale });
    test("every button of a title's page can be reached", async ({ page }) => {
      await fixedCinemeta(page, false, true);
      await page.goto("/?seed");
      await page.getByRole("button", { name: /Felipe/ }).first().click();
      await page.locator('.rows > .slot a.card[href*="/series/"]').first().click();
      await expect(page.locator(".actions .btn").first()).toBeVisible();
      const out = await page.locator(".actions .btn").evaluateAll((all) =>
        all.map((e) => ({ name: e.textContent?.trim(), right: e.getBoundingClientRect().right })).filter((b) => b.right > innerWidth),
      );
      expect(out).toEqual([]);
    });
  });
}

test("a row scrolled sideways in a search is where it was after going back", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await openHome(page);
  await search(page, "show 3");
  const row = page.locator(".results .scroll-x").first();
  await row.evaluate((el) => el.scrollTo({ left: 400, behavior: "instant" }));
  const left = await row.evaluate((el) => el.scrollLeft);
  expect(left).toBeGreaterThan(200);
  await row.getByRole("link").nth(4).click();
  await expect(page.getByRole("heading", { name: "Show 5", level: 1 })).toBeVisible();
  await page.goBack();
  await expect(row.getByRole("link").nth(4)).toBeFocused();
  await expect.poll(() => row.evaluate((el, x) => Math.abs(el.scrollLeft - x), left)).toBeLessThan(3);
});

// The results stay while the next ones are on their way: nothing blinks or jumps at each letter.
test("typing on keeps the results on screen until the next ones arrive", async ({ page }) => {
  await openHome(page);
  await search(page, "show");
  const row = page.locator(".results .shelf").first();
  const before = await row.boundingBox();
  const poster = await page.locator(".results a.card").first().elementHandle();
  // The next answer is held back until the page was looked at.
  let answer = () => {};
  const held = new Promise<void>((done) => (answer = done));
  await page.route(/\/catalog\/.*search=show%201/, async (route) => {
    await held;
    await route.fallback();
  });
  await page.getByRole("textbox", { name: "Search" }).fill("show 1");
  await expect(page.locator(".box.busy")).toBeVisible();
  expect(await row.boundingBox()).toEqual(before);
  answer();
  await expect(page.getByRole("status").filter({ hasText: "“show 1”" })).toBeAttached();
  expect(await poster!.evaluate((el) => el.isConnected)).toBe(true);
  expect(await row.boundingBox()).toEqual(before);
});

// The rows outlive the search they were built for: the next one's best titles are at their start.
test("a new search starts its rows from the beginning", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await openHome(page);
  await search(page, "show");
  const row = page.locator(".results .scroll-x").first();
  const scrolled = () => row.evaluate((el) => el.scrollLeft);
  await row.evaluate((el) => el.scrollTo({ left: 400, behavior: "instant" }));
  expect(await scrolled()).toBeGreaterThan(200);
  await page.getByRole("textbox", { name: "Search" }).fill("show 1");
  await expect(page.getByRole("status").filter({ hasText: "“show 1”" })).toBeAttached();
  await expect.poll(scrolled).toBe(0);
});

// Typing already brought the results: Enter only says the words are the ones meant.
test("Enter keeps the results that are there, offline too, and puts a phone's keyboard away", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await openHome(page);
  await search(page, "show 3");
  let asked = 0;
  await page.route(/\/catalog\/.*search=/, (route) => {
    asked++;
    return route.abort();
  });
  const box = page.getByRole("textbox", { name: "Search" });
  await expect(box).toHaveAttribute("enterkeyhint", "search");
  await box.press("Enter");
  await expect(box).not.toBeFocused();
  await expect(topResult(page)).toBeVisible();
  expect(asked).toBe(0);
  // It is kept among the recent ones.
  await page.getByRole("button", { name: "Clear" }).first().click();
  await expect(page.getByRole("button", { name: "show 3", exact: true })).toBeVisible();
  // With a mouse and a keyboard the box keeps the focus, to go on typing.
  await page.setViewportSize({ width: 1280, height: 800 });
  await box.fill("film");
  await box.press("Enter");
  await expect(page.getByText("Your add-ons couldn't be reached")).toBeVisible();
  await expect(box).toBeFocused();
});

// An Android keyboard still holds the last word when its search key is pressed: that key is meant
// all the same. One that a keyboard keeps for itself (picking a Japanese word) comes as code 229.
test("a phone's search key counts with the last word still underlined", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await openHome(page);
  await page.getByRole("link", { name: "Search" }).locator("visible=true").first().click();
  const box = page.getByRole("textbox", { name: "Search" });
  await expect(box).toBeFocused();
  const keyboard = await page.context().newCDPSession(page);
  await keyboard.send("Input.imeSetComposition", { text: "show 3", selectionStart: 6, selectionEnd: 6 });
  await expect(topResult(page)).toBeVisible();
  await keyboard.send("Input.dispatchKeyEvent", { type: "rawKeyDown", key: "Enter", code: "Enter", windowsVirtualKeyCode: 229 });
  await expect(box).toBeFocused();
  await box.press("Enter");
  await expect(box).not.toBeFocused();
  await expect(box).toHaveValue("show 3");
  await expect(topResult(page)).toBeVisible();
});

// Half of the search never answered: said under what was found, and under "nothing found".
test("a catalog that fails in a search is said, with a way to try again", async ({ page }) => {
  await openHome(page);
  let down = true;
  await page.route(/\/catalog\/(movie|series)\/.*search=/, (route) => {
    const films = route.request().url().includes("/movie/");
    if (down && !films) return route.abort();
    return down && route.request().url().includes("zzz") ? route.fulfill({ json: { metas: [] } }) : route.fallback();
  });
  await search(page, "film 2");
  const failed = page.getByText("Couldn't load this catalog from Cinemeta.");
  await expect(failed).toHaveCount(1);
  await expect(page.locator(".results h2").filter({ hasText: "Series" })).toHaveCount(0);
  // Offline by the time it is tried again: what was found stays.
  const offline = /\/catalog\/.*search=/;
  await page.route(offline, (route) => route.abort());
  await page.getByRole("button", { name: "Try again" }).click();
  await expect(page.locator(".box.busy")).toHaveCount(0);
  await expect(topResult(page).getByRole("link", { name: /^Film 2/ })).toBeVisible();
  await expect(failed).toHaveCount(1);
  await page.unroute(offline);
  const box = page.getByRole("textbox", { name: "Search" });
  await box.fill("zzz");
  await expect(page.getByText("Nothing found for “zzz”")).toBeVisible();
  await expect(failed).toHaveCount(1);
  down = false;
  await page.getByRole("button", { name: "Try again" }).click();
  await expect(page.locator(".results h2").filter({ hasText: "Series" })).toBeVisible();
  await expect(failed).toHaveCount(0);
});

// The popular titles under the empty box are a way out of Search like the results.
for (const touch of [false, true]) {
  test(`going back from a popular title finds its card${touch ? " on a phone" : ""}`, async ({ page }) => {
    await page.setViewportSize(touch ? { width: 390, height: 500 } : { width: 1280, height: 420 });
    await openHome(page);
    await page.getByRole("link", { name: "Search" }).locator("visible=true").first().click();
    const card = page.getByRole("region", { name: "Popular right now" }).getByRole("link", { name: /Film 8/ });
    await card.scrollIntoViewIfNeeded();
    // Read at the click: getting the pointer to the card may scroll the page once more.
    await page.evaluate(() => addEventListener("click", () => Object.assign(window, { leftAt: scrollY }), { capture: true, once: true }));
    await card.click();
    const left = await page.evaluate(() => (window as unknown as { leftAt: number }).leftAt);
    expect(left).toBeGreaterThan(50);
    await expect(page.getByRole("heading", { name: "Film 8", level: 1 })).toBeVisible();
    await page.goBack();
    await expect(card).toBeFocused();
    await expect.poll(() => page.evaluate((y) => Math.abs(scrollY - y), left)).toBeLessThan(3);
  });
}

// The page offers only what the backend allows: another profile can't edit the main one,
// and the family lock's switch is the main profile's alone.
test("settings offer another profile no edit of the main one", async ({ page }) => {
  await fixedCinemeta(page);
  await page.goto("/?seed");
  await page.getByRole("dialog", { name: "Who's watching?" }).getByRole("button", { name: /Ana/ }).click();
  await page.getByRole("link", { name: "Settings" }).first().click();
  const row = (name: string) => page.locator("ul.profiles li").filter({ hasText: name });
  await expect(row("Ana").getByRole("button", { name: "Edit" })).toBeVisible();
  await expect(row("Felipe").getByRole("button", { name: "Edit" })).toHaveCount(0);
  await expect(page.getByText("Only I can change add-ons")).toHaveCount(0);
});

// A device's first launch: the guide for whoever sets Tutio up for the family. `?fresh`: the
// mock starts like a new install, with only the seeded profile and nothing that gives videos.
async function openFirstLaunch(page: Page) {
  await fixedCinemeta(page);
  await page.goto("/?fresh");
  const guide = page.getByRole("dialog", { name: "Set up Tutio" });
  await expect(guide).toBeVisible();
  return guide;
}

test("the first launch guides through add-ons, profiles and the account, then lands home", async ({ page }) => {
  const guide = await openFirstLaunch(page);
  await expect(guide.getByRole("heading", { name: "Bring what you already use" })).toBeVisible();
  await expect(guide.getByText("Step 1 of 3")).toBeVisible();

  // Importing happens in place, and its button moves on to the next step.
  await guide.getByRole("button", { name: /Import from Stremio or Nuvio/ }).click();
  // A list of titles plays nothing, which is what this step is for.
  await expect(guide.getByRole("button", { name: /IMDb CSV/ })).toHaveCount(0);
  await guide.getByRole("button", { name: "Import", exact: true }).click();
  await guide.getByRole("status").getByRole("button", { name: "Next" }).click();

  // The seeded profile, named in the person's language, and one more with a portrait.
  await expect(guide.getByRole("heading", { name: "Who watches?" })).toBeFocused();
  await expect(guide.getByText("Step 2 of 3")).toBeVisible();
  await expect(guide.getByRole("button", { name: "Change Me" })).toBeVisible();
  await guide.getByRole("button", { name: "Add profile" }).click();
  await guide.getByLabel("Name").fill("Ana");
  await guide.getByRole("radio", { name: "Avatar 5", exact: true }).click();
  await guide.getByRole("button", { name: "Create profile" }).click();
  await expect(guide.getByRole("button", { name: "Change Ana" })).toBeVisible();
  // The editor's buttons are gone: focus stays in the guide, on its heading.
  await expect(guide.getByRole("heading", { name: "Who watches?" })).toBeFocused();
  await guide.getByRole("button", { name: "Next" }).click();

  // The account, by its emailed code (the mock's is 123456). The family's own choices are on the
  // site: no lock switch here.
  await expect(guide.getByRole("heading", { name: "Continue on other devices" })).toBeVisible();
  await expect(guide.getByRole("checkbox")).toHaveCount(0);
  await expect(guide.getByRole("link", { name: "Open my account" })).toHaveAttribute("href", "https://tutio.online/en/account");
  await guide.getByRole("button", { name: "Create account" }).click();
  await guide.getByLabel("Email").fill("family@example.com");
  await guide.getByLabel("Password").fill("a long password");
  await guide.getByRole("button", { name: "Create account" }).click();
  await guide.getByLabel("Code from the email").fill("123456");
  await guide.getByRole("button", { name: "Create account" }).click();
  await expect(guide.getByText("Signed in as family@example.com.")).toBeVisible();
  await guide.getByRole("button", { name: "Done" }).click();

  // Two profiles now, one account: "who's watching?" comes once, then the home.
  await expect(guide).toHaveCount(0);
  await page.getByRole("dialog", { name: "Who's watching?" }).getByRole("button", { name: /Me/ }).click();
  await expect(page.locator("a.card").first()).toBeVisible();
});

test("the first-launch guide keeps the keyboard inside and can be skipped to Add-ons", async ({ page }) => {
  const guide = await openFirstLaunch(page);
  await expect(guide.getByRole("heading", { name: "Bring what you already use" })).toBeVisible();
  // Tab never reaches the page behind; only the window's own controls stay reachable (kept on
  // purpose over every full-screen dialog, a11y.ts `data-modal-keep`).
  let inside = 0;
  for (let i = 0; i < 16; i++) {
    await page.keyboard.press("Tab");
    const at = await page.evaluate(() => {
      const el = document.activeElement;
      if (el?.closest('[role="dialog"]')) return "guide";
      return el?.closest("[data-modal-keep]") || el === document.body ? "window" : "page";
    });
    expect(at).not.toBe("page");
    if (at === "guide") inside++;
  }
  expect(inside).toBeGreaterThan(8);
  // No Esc way out on a first launch: the buttons say what happens.
  await page.keyboard.press("Escape");
  await expect(guide).toBeVisible();
  const addAddon = guide.getByRole("button", { name: /Add an add-on/ });
  await addAddon.click();
  await expect(addAddon).toHaveAttribute("aria-pressed", "true");
  await guide.getByRole("button", { name: "Skip setup" }).click();
  await expect(guide).toHaveCount(0);
  await expect(page).toHaveURL(/\/addons$/);
});

test("settings open the guide again, with what is done as confirmations", async ({ page }) => {
  await openHome(page);
  await page.getByRole("link", { name: "Settings" }).first().click();
  await page.getByRole("button", { name: "Open the setup guide" }).click();
  const guide = page.getByRole("dialog", { name: "Set up Tutio" });
  await expect(guide.getByText("Your add-ons are in, and titles can play.")).toBeVisible();
  await guide.getByRole("button", { name: "Next" }).click();
  await expect(guide.getByText("These are the profiles on this device.")).toBeVisible();
  // Reopened, Esc closes it where it was opened.
  await page.keyboard.press("Escape");
  await expect(guide).toHaveCount(0);
  await expect(page.getByRole("heading", { name: "Settings", level: 1 })).toBeVisible();
});

test.describe("first launch on a phone", () => {
  const { defaultBrowserType: _, ...phone } = devices["Pixel 7"];
  test.use(phone);

  test("the guide fits the screen and its way out leads home", async ({ page }) => {
    const guide = await openFirstLaunch(page);
    const skip = guide.getByRole("button", { name: "Skip setup" });
    await skip.scrollIntoViewIfNeeded();
    // Nuvio is read from a folder on a computer: a phone is offered Stremio alone.
    const box = await guide.getByRole("button", { name: /^Import from Stremio Your/ }).boundingBox();
    expect(box!.x).toBeGreaterThanOrEqual(0);
    expect(box!.x + box!.width).toBeLessThanOrEqual(page.viewportSize()!.width);
    await skip.tap();
    await expect(guide).toHaveCount(0);
    await expect(page.locator("a.card").first()).toBeVisible();
  });

  test("importing is from Stremio or a list, and the keyboard's Go starts it", async ({ page }) => {
    await openHome(page);
    await page.getByRole("link", { name: "Settings", exact: true }).last().tap();
    await page.getByRole("link", { name: "Backup and import", exact: true }).tap();
    await page.getByRole("link", { name: "Import from Stremio", exact: true }).tap();
    await expect(page.getByRole("heading", { name: "Sign in with your Stremio account" })).toBeVisible();
    await expect(page.getByText("Nuvio")).toHaveCount(0);
    await page.getByRole("button", { name: /IMDb CSV/ }).tap();
    await expect(page.getByLabel("Or paste a list here")).toBeVisible();
    await page.getByRole("button", { name: /^Stremio/ }).tap();
    await page.getByLabel("Email").fill("ana@example.com");
    await page.getByLabel("Password").fill("a long password");
    await page.getByLabel("Password").press("Enter");
    // In the form's place, where whoever filled it is looking.
    const done = page.getByRole("heading", { name: "Import complete" });
    await expect(done).toBeFocused();
    await expect(done).toBeInViewport();
    await expect(page.getByLabel("Password")).toHaveCount(0);
  });
});

// Tutio in the browser runs on any phone and in any window: the layout follows the screen, not
// the system. An iPhone used to get the desktop bar, with search and settings out of its reach.
test.describe("on an iPhone's browser", () => {
  const { defaultBrowserType: _, ...phone } = devices["iPhone 14"];
  test.use(phone);

  test("every section is one tap away and nothing is wider than the screen", async ({ page }) => {
    await openHome(page);
    for (const name of ["Discover", "Search", "Library", "Settings", "Home"]) {
      const link = page.getByRole("link", { name, exact: true }).last();
      await expect(link).toBeInViewport({ ratio: 1 });
      await link.tap();
      await expect(link).toHaveAttribute("aria-current", "page");
      await expect.poll(() => page.evaluate(() => document.documentElement.scrollWidth - innerWidth), name).toBeLessThanOrEqual(0);
    }
  });

  // The phone's hints are one line; this one's reason is what tells a grown-up what to do.
  test("a kids profile nothing can be shown to says why", async ({ page }) => {
    await fixedCinemeta(page);
    await page.goto("/?seed&kidsblocked");
    await page.getByRole("dialog", { name: "Who's watching?" }).getByRole("button", { name: /Bia/ }).tap();
    await expect(page.getByText("Nothing to show on this kids profile")).toBeVisible();
    await expect(page.getByText("Age ratings can't be checked right now.")).toBeVisible();
    // The history too: its titles may only be hidden.
    await page.getByRole("link", { name: "Library", exact: true }).last().tap();
    await page.getByRole("button", { name: "Watch history" }).tap();
    await expect(page.getByText("Age ratings can't be checked right now.")).toBeVisible();
    await expect(page.getByText(/Titles you play or mark/)).toHaveCount(0);
  });
});

test("a window made narrow gets the phone's bar, and the desktop's back when widened", async ({ page }) => {
  await openHome(page);
  const phoneBar = page.locator("html.mobile");
  await expect(phoneBar).toHaveCount(0);
  await page.setViewportSize({ width: 480, height: 800 });
  await expect(phoneBar).toHaveCount(1);
  await expect(page.getByRole("link", { name: "Settings", exact: true }).last()).toBeInViewport({ ratio: 1 });
  await page.setViewportSize({ width: 1280, height: 800 });
  await expect(phoneBar).toHaveCount(0);
});

// A profile with a PIN (set on the account's page; the mock's is 1234) asks it when chosen.
test("a locked profile opens only with its PIN", async ({ page }) => {
  await fixedCinemeta(page);
  await page.goto("/?seed");
  await page.getByRole("dialog", { name: "Who's watching?" }).getByRole("button", { name: /Clarissa/ }).click();
  const prompt = page.getByRole("dialog", { name: "Enter Clarissa's PIN" });
  await prompt.getByLabel("PIN").fill("0000");
  await prompt.getByRole("button", { name: "Open" }).click();
  await expect(prompt.getByText("That's not the PIN. Try again.")).toBeVisible();
  await prompt.getByLabel("PIN").fill("1234");
  await prompt.getByRole("button", { name: "Open" }).click();
  await expect(prompt).toHaveCount(0);
  await expect(page.getByRole("dialog", { name: "Who's watching?" })).toHaveCount(0);
});

test("on a phone the settings' names sit above their choices, none squeezed into a column", async ({ page }) => {
  await openHome(page);
  await page.getByRole("link", { name: "Settings" }).first().click();
  await expect(page.getByRole("heading", { name: "Settings", level: 1 })).toBeVisible();
  await page.setViewportSize({ width: 390, height: 844 });
  const columns = () =>
    page.locator(".grid").evaluateAll((all) => (all as HTMLElement[]).filter((grid) => grid.offsetWidth).map((grid) => getComputedStyle(grid).gridTemplateColumns.split(" ").length));
  for (const id of ["idioma", "legendas", "reproducao", "fontes", "aparencia"]) {
    await page.evaluate((to) => void (location.hash = to), id);
    await expect(page.locator(`#${id}`)).toBeVisible();
    expect(new Set(await columns()), id).toEqual(new Set([1]));
  }
});

// "Manage profiles" and "Add profile" open Settings as the profile last used: its PIN first.
test("who's watching never opens a locked profile without its PIN", async ({ page }) => {
  await fixedCinemeta(page);
  await page.setViewportSize({ width: 390, height: 800 });
  await page.goto("/?seed");
  const gate = page.getByRole("dialog", { name: "Who's watching?" });
  const prompt = page.getByRole("dialog", { name: "Enter Clarissa's PIN" });
  await gate.getByRole("button", { name: /Clarissa/ }).click();
  await prompt.getByLabel("PIN").fill("1234");
  await prompt.getByRole("button", { name: "Open" }).click();
  await page.getByRole("link", { name: /Switch profile/ }).click();
  for (const name of ["Manage profiles", "Add profile"]) {
    await gate.getByRole("button", { name }).click();
    await expect(prompt).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(gate).toBeVisible();
  }
  await gate.getByRole("button", { name: "Manage profiles" }).click();
  await prompt.getByLabel("PIN").fill("1234");
  await prompt.getByRole("button", { name: "Open" }).click();
  await expect(gate).toHaveCount(0);
  await expect(page).toHaveURL(/settings/);
});

test("creating a profile with a double click makes one", async ({ page }) => {
  await fixedCinemeta(page);
  await page.goto("/?seed");
  await page.getByRole("dialog", { name: "Who's watching?" }).getByRole("button", { name: "Add profile" }).click();
  await page.getByLabel("Name").fill("Twice");
  // Both clicks land before the first answer comes back.
  await page.getByRole("button", { name: "Create profile" }).evaluate((b: HTMLButtonElement) => (b.click(), b.click()));
  await expect(page.locator("ul.profiles li", { hasText: "Twice" })).toHaveCount(1);
});

// A profile somebody didn't choose is never just opened (R-PROF-4, R-PROF-9).
test("signing in from Settings asks who is watching", async ({ page }) => {
  await fixedCinemeta(page);
  await page.goto("/?fresh&family");
  await page.getByRole("button", { name: "Skip setup" }).click();
  await page.getByRole("link", { name: "Settings" }).first().click();
  await page.getByLabel("Email").fill("family@example.com");
  await page.getByLabel("Password", { exact: true }).fill("a long password");
  await page.getByRole("button", { name: "Sign in", exact: true }).click();
  const gate = page.getByRole("dialog", { name: "Who's watching?" });
  await gate.getByRole("button", { name: /Felipe/ }).click();
  await expect(page.getByRole("dialog", { name: "Enter Felipe's PIN" })).toBeVisible();
});

// The account was deleted on its page hours ago: this device may hold the last copy (R-SYNC-6).
test("signing out of an account that refuses this device can keep what is here", async ({ page }) => {
  await fixedCinemeta(page);
  await page.goto("/?seed&refused");
  await page.getByRole("dialog", { name: "Who's watching?" }).getByRole("button", { name: /Felipe/ }).click();
  await page.getByRole("link", { name: "Settings" }).first().click();
  await page.getByRole("button", { name: "Sign out", exact: true }).click();
  await page.getByRole("button", { name: "Sign out of this device" }).click();
  await expect(page.getByText("it may be the last copy")).toBeVisible();
  await expect(page.getByRole("button", { name: "Sign out anyway" })).toBeVisible();
  await page.getByRole("button", { name: "Keep everything on this device" }).click();
  await expect(page.getByText("everything on this device was kept")).toBeVisible();
  await expect(page.getByRole("button", { name: "Sign in", exact: true })).toBeVisible();
});

// The copy Tutio keeps by itself is where nobody can pick it (Android) or finds it (Windows): the
// warning doesn't promise it, and a backup the person can restore is one press away (R-SYNC-5).
test("signing out with changes that weren't sent offers a backup right there", async ({ page }) => {
  await fixedCinemeta(page);
  await page.goto("/?seed&refused");
  await page.getByRole("dialog", { name: "Who's watching?" }).getByRole("button", { name: /Felipe/ }).click();
  await page.getByRole("link", { name: "Settings" }).first().click();
  const account = page.locator("#sync");
  await account.getByRole("button", { name: "Sign out", exact: true }).click();
  await account.getByRole("button", { name: "Sign out of this device" }).click();
  await expect(account.getByRole("alert")).toContainText("If you sign out now, they are lost");
  await expect(account.getByRole("alert")).not.toContainText("Restore backup");
  await account.getByRole("button", { name: "Export backup" }).click();
  await expect(account.getByRole("status")).toHaveText("Backup saved to Documents/tutio-backup.json");
  await expect(account.getByRole("button", { name: "Sign out anyway" })).toBeEnabled();
});

// On a computer that may go to somebody else, the question also says a copy stays (R-SYNC-5).
test("signing out of the Windows app says for how long a copy stays", async ({ page }) => {
  await inApp(page);
  await fixedCinemeta(page);
  await page.goto("/?seed&refused");
  await page.getByRole("dialog", { name: "Who's watching?" }).getByRole("button", { name: /Felipe/ }).click();
  await page.getByRole("link", { name: "Settings" }).first().click();
  const account = page.locator("#sync");
  await account.getByRole("button", { name: "Sign out", exact: true }).click();
  await expect(account.getByRole("alert")).toContainText("on this computer for 30 days");
});

// The quiet installs of a version gave up (R-UPD-3): without this only Settings would say it.
test("Home on Windows offers the update that wouldn't install by itself", async ({ page }) => {
  await inApp(page);
  await fixedCinemeta(page);
  await page.goto("/?seed&update=retry");
  // The preview reads the update from the address, which the first click drops.
  await expect.poll(() => askedOf(page, "update_status"), { timeout: 15_000 }).not.toHaveLength(0);
  await page.getByRole("dialog", { name: "Who's watching?" }).getByRole("button", { name: /Felipe/ }).click();
  const notice = page.getByRole("status").filter({ has: page.getByRole("button", { name: "Restart and update" }) });
  await expect(notice).toContainText("Version 1.2.2026 of Tutio is ready to install.");
  await notice.getByRole("button", { name: "Restart and update" }).click();
  await expect.poll(() => askedOf(page, "update_apply")).toHaveLength(1);
});

test("deleting the profile in use asks who is watching", async ({ page }) => {
  await fixedCinemeta(page);
  await page.goto("/?seed");
  const gate = page.getByRole("dialog", { name: "Who's watching?" });
  await gate.getByRole("button", { name: /Ana/ }).click();
  await page.getByRole("link", { name: "Settings" }).first().click();
  const own = page.locator("ul.profiles li", { hasText: "Ana" });
  await own.getByRole("button", { name: "Edit" }).click();
  await page.getByRole("button", { name: "Delete", exact: true }).click();
  await page.getByRole("button", { name: "Erase Ana and their data" }).click();
  await expect(gate).toBeVisible();
});

// A kids profile (marked on the account's page) keeps to watching: no add-ons in the menu,
// nothing to add or change in Settings, and it is said why.
test("a kids profile has nothing to manage", async ({ page }) => {
  await fixedCinemeta(page);
  await page.goto("/?seed");
  await page.getByRole("dialog", { name: "Who's watching?" }).getByRole("button", { name: /Bia/ }).click();
  await expect(page.getByRole("dialog", { name: "Who's watching?" })).toHaveCount(0);
  await expect(page.getByRole("navigation", { name: "Main" }).getByRole("link", { name: "Add-ons" })).toHaveCount(0);
  await page.getByRole("link", { name: "Settings" }).first().click();
  await expect(page.getByText("This is a kids profile")).toBeVisible();
  await expect(page.getByRole("button", { name: "Add profile" })).toHaveCount(0);
  await expect(page.locator("ul.profiles").getByRole("button", { name: "Edit" })).toHaveCount(0);
  // The language decides which country rates its titles: not the kid's to change.
  await expect(page.getByRole("combobox", { name: "Tutio's language" })).toBeDisabled();
  // Install links are refused, and there is nothing to switch.
  await expect(page.locator("#complementos")).toHaveCount(0);
  await linkArrives(page, "https://addon.example/manifest.json");
  await expect(page.getByRole("alert").filter({ hasText: "Only the main profile can change add-ons." })).toBeVisible();
  await expect(page).toHaveURL(/\/settings/);
  // Nothing goes to Discord from a kids profile.
  await expect(page.getByRole("checkbox", { name: "Show what I'm watching on Discord" })).toHaveCount(0);
  // Nor to Trakt or SIMKL.
  await expect(page.getByRole("heading", { name: "Connected services" })).toHaveCount(0);
  // Nor when to ask who is watching.
  await expect(page.getByRole("heading", { name: "Subtitles" })).toBeVisible();
  await expect(page.getByRole("combobox", { name: "Ask who's watching after" })).toHaveCount(0);
  // What is everybody's on this device isn't a child's to change.
  for (const id of ["#conta", "#fontes", "#inicio", "#aparencia", "#dados"]) await expect(page.locator(id), id).toHaveCount(0);
  await expect(page.locator("#reproducao")).toContainText("Play the next episode");
  await expect(page.locator("#reproducao").getByRole("radio")).toHaveCount(0);
  // Nor a list of titles in or out of the library.
  await page.getByRole("link", { name: "Library", exact: true }).first().click();
  await expect(page.getByRole("button", { name: "Watch history" })).toBeVisible();
  await expect(page.getByRole("link", { name: "Import titles" })).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Share", exact: true })).toHaveCount(0);
});

// As Disney+ does: numbers written out, typed in digits. With a PIN on the main profile, it is the PIN.
test("leaving a kids profile takes a grown-up", async ({ page }) => {
  await fixedCinemeta(page);
  await page.goto("/?seed");
  const gate = page.getByRole("dialog", { name: "Who's watching?" });
  await gate.getByRole("button", { name: /Bia/ }).click();
  await page.getByRole("button", { name: /Switch profile/ }).click();
  await page.getByRole("menuitemradio", { name: /Ana/ }).click();
  const ask = page.getByRole("dialog", { name: "Ask a grown-up for help" });
  const box = ask.getByRole("textbox", { name: "The four numbers" });
  await expect(box).toBeFocused();
  // Zero is never one of them.
  await box.fill("0000");
  await page.keyboard.press("Enter");
  await expect(ask.getByRole("alert")).toContainText("That's not it.");
  await expect(box).toHaveValue("");
  await ask.getByRole("button", { name: "Cancel" }).click();
  await expect(page.getByRole("button", { name: /^Profile: Bia/ })).toBeVisible();

  await page.getByRole("link", { name: "Settings" }).first().click();
  await page.locator("ul.profiles li").filter({ hasText: "Ana" }).getByRole("button", { name: "Use" }).click();
  await grownUp(page);
  await expect(page.getByRole("button", { name: /^Profile: Ana/ })).toBeVisible();
});

// Names in the app's language are asked for as a card comes near the screen (mock.ts knows one).
async function homeAlone(page: Page, at: string) {
  await fixedCinemeta(page);
  await page.route(/\/catalog\/movie\//, (route) =>
    route.fulfill({ json: { metas: [{ id: "tt0099785", type: "movie", name: "Home Alone", genres: ["Comedy"] }] } }),
  );
  await page.goto(at);
  await page.getByRole("dialog").getByRole("button", { name: /Felipe/ }).click();
  const card = page.locator('a.card[href="/detail/movie/tt0099785"]').first();
  await expect(card).toHaveAttribute("title", "Home Alone");
  return card;
}

test("cards on screen follow the language another device chose", async ({ page }) => {
  const card = await homeAlone(page, "/?seed");
  await page.evaluate(() =>
    dispatchEvent(new CustomEvent("mock:sync-changed", { detail: [{ id: 1, lang: "pt-BR" }] })),
  );
  await expect(page.getByRole("link", { name: "Biblioteca" }).first()).toBeVisible();
  await expect(card).toHaveAttribute("title", "Esqueceram de Mim");
});

test.describe("in Portuguese", () => {
  test.use({ locale: "pt-BR" });
  test("a card shown without internet gets its name once TMDB answers", async ({ page }) => {
    await page.clock.install();
    const card = await homeAlone(page, "/?seed&kidsblocked");
    await page.clock.runFor(70_000);
    await expect(card).toHaveAttribute("title", "Home Alone");
    await page.evaluate(() => dispatchEvent(new CustomEvent("mock:tmdb", { detail: true })));
    await page.clock.runFor(70_000);
    await expect(card).toHaveAttribute("title", "Esqueceram de Mim");
  });
});

// A profile's own lists: made from a title's page, then found in the library.
test("a title goes into a new list and the library shows it", async ({ page }) => {
  await openHome(page);
  await page.locator('a.card[href*="/movie/"]').first().click();
  const title = (await page.locator("h1").first().textContent())?.trim() ?? "";
  await page.getByRole("button", { name: "Lists", exact: true }).click();
  await expect(page.getByText("No lists yet")).toBeVisible();
  await page.getByRole("textbox", { name: "New list" }).fill("Weekend");
  await page.getByRole("button", { name: "Create" }).click();
  await expect(page.getByRole("checkbox", { name: "Weekend" })).toBeChecked();
  await page.getByRole("link", { name: "Library" }).first().click();
  await page.getByRole("group", { name: "Library and lists" }).getByRole("button", { name: "Weekend" }).click();
  await expect(page.getByRole("heading", { name: "Weekend", level: 1 })).toBeVisible();
  await expect(page.locator(".poster-grid a.card")).toHaveCount(1);
  if (title) await expect(page.locator(".poster-grid")).toContainText(title);
});

// "Your library is empty" sent the person to look for titles they already had.
test("a library that can't be read says so and asks again", async ({ page }) => {
  await openHome(page, { fail: "library_list" });
  await page.getByRole("link", { name: "Library" }).first().click();
  await expect(page.getByRole("alert")).toContainText("Couldn't read these titles");
  await expect(page.getByText("Your library is empty")).toHaveCount(0);
  await page.evaluate(() => (window as unknown as { tutioMock: { works(cmd: string): void } }).tutioMock.works("library_list"));
  await page.getByRole("button", { name: "Try again" }).click();
  // The mock's library has nothing in it: now that it was read, the page may say so.
  await expect(page.getByText("Your library is empty")).toBeVisible();
  await expect(page.getByRole("alert")).toHaveCount(0);
});

test("a playback setting that isn't saved says so", async ({ page }) => {
  await openHome(page, { fail: "player_prefs_set" });
  await page.getByRole("link", { name: "Settings" }).first().click();
  const less = page.getByRole("radio", { name: "Save data (720p)" });
  await less.click();
  await expect(page.getByText("Couldn't save that change")).toBeVisible();
  await expect(less, "back to what is saved").not.toBeChecked();
});

// A family member's device signs in with a code emailed to the account (the mock's is
// 123456); the signed-in device then says how, without showing anything secret.
test("a device signs in with an emailed code and shows how to add another", async ({ page }) => {
  await page.goto("/?seed");
  await page.getByRole("dialog", { name: "Who's watching?" }).getByRole("button", { name: /Felipe/ }).click();
  await page.getByRole("link", { name: "Settings" }).first().click();
  await page.getByRole("button", { name: "Get a code by email instead" }).click();
  await page.getByLabel("Email").fill("family@example.com");
  await page.getByRole("button", { name: "Email me a code" }).click();
  await page.getByLabel("Code from the email").fill("000000");
  await page.getByRole("button", { name: "Sign in", exact: true }).click();
  await expect(page.getByText("That code is wrong or has expired")).toBeVisible();
  await page.getByLabel("Code from the email").fill("123456");
  await page.getByRole("button", { name: "Sign in", exact: true }).click();
  await expect(page.getByText("Signed in as family@example.com")).toBeVisible();
  await page.getByText("Add a family member's device").click();
  await expect(page.getByText("Choose “Get a code by email instead” and type family@example.com.")).toBeVisible();

  // The account's own matters (password, PINs, kids, the family lock, deleting it) are on its
  // web page now: the app links there and offers none of them.
  await expect(page.locator("#sync").getByRole("button", { name: "Manage on tutio.online" })).toBeVisible();
  await expect(page.getByRole("button", { name: /Delete/ })).toHaveCount(0);
  await expect(page.getByText("Anyone can change add-ons. The lock is switched on your account's page.")).toBeVisible();
  await expect(page.getByRole("checkbox", { name: /change add-ons/ })).toHaveCount(0);
});

test("Settings follows the account: the family lock, and signing in and out", async ({ page }) => {
  await page.goto("/?seed");
  await page.getByRole("dialog", { name: "Who's watching?" }).getByRole("button", { name: /Felipe/ }).click();
  await page.getByRole("link", { name: "Settings" }).first().click();
  const manage = page.locator("#sync").getByRole("button", { name: "Manage on tutio.online" });
  await page.locator("#sync").getByLabel("Email").fill("family@example.com");
  await page.locator("#sync-pass").fill("a good password");
  await expect(manage).toHaveCount(0);
  await page.locator("#sync").getByRole("button", { name: "Sign in", exact: true }).click();
  await expect(manage).toBeVisible();
  // The profile menu leads to the account's page too, from now on.
  await page.getByRole("button", { name: "Profile: Felipe. Switch profile" }).click();
  await expect(page.getByRole("menuitem", { name: "My account" })).toBeVisible();
  await page.keyboard.press("Escape");
  const open = page.getByText("Anyone can change add-ons. The lock is switched on your account's page.");
  await expect(open).toBeVisible();
  // Only the lock makes the main profile their manager (R-ADD-4).
  await expect(page.locator("#perfis").getByText(/managed by/)).toHaveCount(0);
  // Switched on the account's page, and it just synced.
  await page.evaluate(() => dispatchEvent(new CustomEvent("mock:family-lock", { detail: true })));
  await expect(open).toHaveCount(0);
  await expect(page.locator("#complementos .lockinfo")).toHaveText("Add-ons are managed by Felipe.");
  await page.locator("#sync").getByRole("button", { name: "Sign out" }).click();
  await page.locator("#sync").getByRole("button", { name: "Sign out" }).click();
  await expect(manage).toHaveCount(0);
});

// The page hides what sticks out sideways, so nothing scrolls and a button can be cut off unseen.
for (const locale of ["en-US", "pt-BR", "es-ES", "fr-FR", "de-DE"]) {
  test.describe(`on a small phone held upright, ${locale}`, () => {
    const { defaultBrowserType: _, ...phone } = devices["Pixel 7"];
    test.use({ ...phone, viewport: { width: 360, height: 800 }, locale });

    /** What sticks out of the screen's sides, as "name right-edge". */
    const cutOff = (page: Page, within: string) =>
      page.locator(within).evaluateAll((all) =>
        all.flatMap((e) => {
          const at = e.getBoundingClientRect();
          return at.width && (at.right > innerWidth + 0.5 || at.left < -0.5) ? [`${e.getAttribute("aria-label") ?? e.textContent?.trim().slice(0, 40)} ${Math.round(at.right)}`] : [];
        }),
      );

    test("Settings and the player's buttons fit the screen", async ({ page }) => {
      await fixedCinemeta(page, false, true);
      await page.goto("/?seed");
      await page.getByRole("button", { name: /Felipe/ }).first().tap();
      await page.locator('a[href="/settings"]').last().tap();
      const lines = page.locator("main nav.side a");
      await expect(lines.first()).toBeVisible();
      expect(await cutOff(page, "main nav.side *")).toEqual([]);
      // Each section opens on its own there; the add-ons' line leads to their page.
      const sections = (await lines.evaluateAll((all) => all.map((a) => a.getAttribute("href")!))).filter((href) => href.startsWith("#"));
      expect(sections.length).toBeGreaterThan(10);
      for (const href of sections) {
        await page.goto(`/settings?seed${href}`);
        await expect(page.locator(href)).toBeVisible();
        for (const more of await page.locator(href + " summary").all()) await more.tap();
        expect(await cutOff(page, "main .sections *"), href).toEqual([]);
      }

      await page.locator('a[href="/"]').last().tap();
      await page.locator('a.card[href="/detail/series/tt2001"]').first().tap();
      // Not Watch: the mock has this series half way through its last episode, with no next one.
      await page.locator("ol > li").first().locator(".ep").tap();
      await expect(page).toHaveURL(/\/player/);
      await expect(page.locator(".player .bar button").last()).toBeAttached();
      await expect(page.locator(".player .bar .pill")).toBeAttached();
      expect(await cutOff(page, ".player .ui button")).toEqual([]);
    });
  });
}

test("changing the viewer on the same profile row clears search and its history", async ({ page }) => {
  await openHome(page);
  await search(page, "film 2");
  const box = page.getByRole("textbox", { name: "Search" });
  await box.press("Enter");
  await expect.poll(() => page.evaluate(() => Object.values(localStorage).includes('["film 2"]'))).toBe(true);
  await page.evaluate(() => {
    window.dispatchEvent(new CustomEvent("mock:sync-changed", { detail: [{ id: 1, kids: true }] }));
  });
  await expect(box).toHaveValue("");
  await expect(page.locator(".recent")).toHaveCount(0);
  await page.evaluate(() => {
    window.dispatchEvent(new CustomEvent("mock:sync-changed", { detail: [{ id: 1, kids: false }] }));
  });
  await expect(page.locator(".recent .chip")).toHaveText("film 2");
});

test("a failed player setting rolls back both the mode and the slider", async ({ page }) => {
  await openHome(page, { fail: "player_prefs_set" });
  await page.getByRole("link", { name: "Settings" }).first().click();
  const manual = page.getByRole("radio", { name: /^Let me choose/ });
  const size = page.getByLabel("Subtitle size");
  const errors = await pageErrors(page, async () => {
    await manual.click();
    await expect(page.getByText(/Couldn't save that change/)).toBeVisible();
    await expect(manual).not.toBeChecked();
    await size.fill("1.5");
    await expect(size).toHaveValue("1");
    await expect(page.getByText("150%")).toHaveCount(0);
  });
  expect(errors).toEqual([]);
});

test("unavailable browser storage does not block the gate, search, library or explore", async ({ page }) => {
  await page.addInitScript(() => {
    for (const key of ["localStorage", "sessionStorage"]) {
      Object.defineProperty(window, key, { get() { throw new DOMException("Unavailable", "SecurityError"); } });
    }
  });
  const errors = await pageErrors(page, async () => {
    await openHome(page);
    await search(page, "film 2");
    await page.getByRole("textbox", { name: "Search" }).press("Enter");
    await page.getByRole("link", { name: "Library" }).first().click();
    await expect(page.getByRole("heading", { level: 1, name: "Library" })).toBeVisible();
    await page.getByRole("link", { name: "Discover", exact: true }).first().click();
    await page.getByRole("navigation", { name: "Discover" }).getByRole("link", { name: "Explore" }).click();
    await expect(page.locator(".poster-grid a.card").first()).toBeVisible();
  });
  expect(errors).toEqual([]);
});

test("a failed settings read also restores the native controls", async ({ page }) => {
  await openHome(page, { fail: "player_prefs_get" });
  await page.getByRole("link", { name: "Settings" }).first().click();
  const size = page.getByLabel("Subtitle size");
  await size.fill("1.5");
  await expect(page.getByText(/Couldn't save that change/)).toBeVisible();
  await expect(size).toHaveValue("1");
  const best = page.getByRole("radio", { name: /^Best possible/ });
  await best.click();
  await expect(best).not.toBeChecked();
  await expect(page.getByRole("radio", { name: /^Up to 1080p/ })).toBeChecked();
});

test("a list of titles goes in through the library, is reviewed first and can be shared", async ({ page }) => {
  await fixedCinemeta(page);
  await page.addInitScript(() => sessionStorage.setItem("tutio.profileChosen", "a"));
  await page.goto("/library?seed");
  await page.getByRole("link", { name: "Import titles" }).click();
  await expect(page.getByRole("button", { name: /IMDb CSV/ })).toHaveAttribute("aria-pressed", "true");
  const box = page.getByLabel("Or paste a list here");
  const review = page.getByRole("button", { name: "Review titles" });
  await box.fill("Name,Year\nNoite,1999");
  await review.click();
  await expect(page.getByRole("alert")).toHaveText(/columns Const, Title and Title Type/);
  await page.getByLabel("Choose file").setInputFiles({ name: "big.csv", mimeType: "text/csv", buffer: Buffer.alloc(2_000_001, "x") });
  await expect(page.getByRole("alert")).toHaveText(/limit is 2 MB/);
  const rows = "Const,Title,Title Type\ntt1234567,Noite,Movie";
  await box.fill(rows + "\ntt1234567,Another,Movie\nbad,Broken,Movie");
  await review.press("Enter");
  // Each step takes the keyboard along, and says only what there is to say.
  const told = page.locator("p:focus");
  await expect(told).toHaveText("1 new title · 1 repeated · 1 left out (not a movie or series with an IMDb ID)");
  await page.getByRole("button", { name: "Cancel" }).press("Enter");
  await expect(page.getByLabel("Choose file")).toBeFocused();
  await box.fill(rows);
  await review.click();
  await expect(told).toHaveText("1 new title");
  await page.getByRole("button", { name: "Import", exact: true }).press("Enter");
  await expect(told).toHaveText("1 title added to the library.");
  await page.locator("main").getByRole("link", { name: "Library", exact: true }).click();
  await expect(page.getByRole("link", { name: /Noite/ })).toBeVisible();
  await page.getByRole("button", { name: "Share", exact: true }).click();
  await expect(page.getByRole("textbox", { name: "Share", exact: true })).toHaveValue('Const,Title,Title Type\ntt1234567,"Noite",Movie');
  await expect(page.getByText("it goes in under Library › Import titles")).toBeVisible();
});

test("a long library is drawn as it is scrolled, and is as it was going back", async ({ page }) => {
  await fixedCinemeta(page);
  await page.addInitScript(() => sessionStorage.setItem("tutio.profileChosen", "a"));
  await page.goto("/import?seed&from=list");
  const titles = Array.from({ length: 300 }, (_, i) => `tt${1234567 + i},Noite ${i + 1},Movie`);
  await page.getByLabel("Or paste a list here").fill(["Const,Title,Title Type", ...titles].join("\n"));
  await page.getByRole("button", { name: "Review titles" }).click();
  await page.getByRole("button", { name: "Import", exact: true }).click();
  await page.locator("main").getByRole("link", { name: "Library", exact: true }).click();
  const cards = page.locator(".poster-grid a.card");
  await expect(cards.first()).toBeVisible();
  expect(await cards.count()).toBeLessThan(200);
  await expect(async () => {
    await page.mouse.wheel(0, 20_000);
    expect(await cards.count()).toBe(300);
  }).toPass();
  await cards.last().click();
  await expect(page.locator("h1")).not.toHaveText("Library");
  await page.goBack();
  await expect(cards.last()).toBeInViewport();
});

async function openHistory(page: Page) {
  await page.getByRole("link", { name: "Library", exact: true }).first().click();
  await page.getByRole("button", { name: "Watch history" }).click();
  await expect(page.locator(".activity")).toHaveCount(3);
}

test("removing from the history asks first and keeps the keyboard's place", async ({ page }) => {
  await openHome(page);
  await openHistory(page);
  const remove = (n: number) => page.getByRole("button", { name: `Remove Show ${n} from history` });
  const cancel = page.getByRole("button", { name: "Cancel", exact: true });
  await remove(2).focus();
  await page.keyboard.press("Enter");
  // On the way out, with what would be lost read along with it.
  await expect(cancel).toBeFocused();
  await expect(cancel).toHaveAccessibleDescription(/Erase all progress/);
  await page.keyboard.press("Enter");
  await expect(remove(2)).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(cancel).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(remove(2)).toBeFocused();
  const gone = async (n: number) => {
    await remove(n).press("Enter");
    await expect(cancel).toBeFocused();
    await page.keyboard.press("Shift+Tab");
    await page.keyboard.press("Enter");
    await expect(remove(n)).toHaveCount(0);
    await expect(page.getByRole("status").filter({ hasText: `Show ${n} left the history` })).toBeVisible();
  };
  await gone(2);
  // The one that took its place, and past the last, the one before.
  await expect(remove(3)).toBeFocused();
  await gone(3);
  await expect(remove(1)).toBeFocused();
  await gone(1);
  await expect(page.getByText(/Titles you play or mark/)).toBeVisible();
  await expect(page.getByRole("button", { name: "Watch history" })).toBeFocused();
});

test("the history opens with the latest first, whatever the library's order", async ({ page }) => {
  await openHome(page);
  await page.evaluate(() => localStorage.setItem("tutio.librarySort", "name"));
  await openHistory(page);
  const order = page.getByRole("combobox", { name: "Sort" });
  await expect(order).toHaveValue("recent");
  await order.selectOption("oldest");
  // Only the library's order is kept on the device.
  expect(await page.evaluate(() => localStorage.getItem("tutio.librarySort"))).toBe("name");
  await page.getByRole("button", { name: "Library", exact: true }).click();
  await page.getByRole("button", { name: "Watch history" }).click();
  await expect(order).toHaveValue("recent");
});

test("the history is still there going back from a title, also after a removal", async ({ page }) => {
  await openHome(page);
  await openHistory(page);
  await page.getByRole("textbox", { name: "Search history" }).fill("show");
  await page.getByRole("button", { name: "Remove Show 2 from history" }).click();
  await page.getByRole("button", { name: "Remove", exact: true }).click();
  await expect(page.locator(".activity")).toHaveCount(2);
  await page.locator(".activity").getByRole("link", { name: /Show 3/ }).click();
  await expect(page.getByRole("heading", { name: "Show 3", level: 1 })).toBeVisible();
  await page.goBack();
  await expect(page.getByRole("heading", { name: "Watch history", level: 1 })).toBeVisible();
  await expect(page.getByRole("textbox", { name: "Search history" })).toHaveValue("show");
  await expect(page.locator(".activity")).toHaveCount(2);
});

for (const { width, poster } of [
  { width: 360, poster: 150 },
  { width: 1500, poster: 116 },
])
  test(`the history's posters fill their columns at ${width} px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 700 });
    await openHome(page);
    await page.addStyleTag({ content: `html:root { --poster-w: ${poster}px !important; }` });
    await openHistory(page);
    await page.getByRole("button", { name: "Remove Show 2 from history" }).click();
    // A phone's bottom bar covers the page's end.
    const nav = await page.locator("nav").last().boundingBox();
    const cancel = await page.getByRole("button", { name: "Cancel", exact: true }).boundingBox();
    if (width < 700) expect(cancel!.y + cancel!.height).toBeLessThanOrEqual(nav!.y);
    for (const cell of await page.locator(".activity").all()) {
      const [outer, card] = [await cell.boundingBox(), await cell.locator("a.card").boundingBox()];
      expect(Math.abs(card!.width - outer!.width)).toBeLessThan(1);
    }
    expect(await page.evaluate(() => document.documentElement.scrollWidth - innerWidth)).toBeLessThanOrEqual(0);
  });

test("a search nobody answers still finds what is in the history", async ({ page }) => {
  await openHome(page, { fail: "search" });
  await page.getByRole("link", { name: "Search" }).first().click();
  await page.getByRole("textbox", { name: "Search" }).fill("show 2");
  await expect(page.getByRole("heading", { name: "Library and watch history" })).toBeVisible();
});

// Nobody touched it for a while: who is watching is asked again (R-PROF-4).
test.describe("after a while without use", () => {
  const gate = (page: Page) => page.getByRole("dialog", { name: "Who's watching?" });
  async function open(page: Page) {
    await page.clock.install();
    await openHome(page);
    await page.getByRole("link", { name: "Settings" }).first().click();
    await page.getByRole("combobox", { name: "Ask who's watching after" }).selectOption("5");
    await page.getByRole("link", { name: "Library", exact: true }).first().click();
    await page.getByRole("button", { name: "Watch history" }).click();
    await page.locator(".activity").getByRole("link", { name: /Show 2/ }).click();
    await expect(page.getByRole("heading", { name: "Show 2", level: 1 })).toBeVisible();
  }

  test("the same person goes on from the same page, another one starts at home", async ({ page }) => {
    await open(page);
    await page.clock.runFor("04:50");
    await expect(gate(page)).toHaveCount(0);
    await page.clock.runFor("00:20");
    await gate(page).getByRole("button", { name: /Felipe/ }).click();
    await expect(page.getByRole("heading", { name: "Show 2", level: 1 })).toBeVisible();
    await page.clock.runFor("05:10");
    await gate(page).getByRole("button", { name: /Ana/ }).click();
    await expect(page.getByRole("heading", { name: "Show 2", level: 1 })).toHaveCount(0);
    await expect(page).toHaveURL((url) => url.pathname === "/");
    // And with a history of their own.
    await page.getByRole("link", { name: "Library", exact: true }).first().click();
    await page.getByRole("button", { name: "Watch history" }).click();
    await expect(page.getByText(/Titles you play or mark/)).toBeVisible();
  });

  test("a menu left open isn't there afterwards", async ({ page }) => {
    await open(page);
    await page.getByRole("button", { name: /Switch profile/ }).click();
    await expect(page.getByRole("menu")).toBeVisible();
    await page.clock.runFor("05:10");
    await gate(page).getByRole("button", { name: /Ana/ }).click();
    await expect(page).toHaveURL((url) => url.pathname === "/");
    await expect(page.getByRole("button", { name: /Ana/ })).toBeVisible();
    await expect(page.getByRole("menu")).toHaveCount(0);
  });

  // The code is typed on another screen, which takes a while.
  test("a service's code waits on its page", async ({ page }) => {
    await open(page);
    await page.getByRole("link", { name: "Settings" }).first().click();
    const trakt = page.locator("section#servicos li", { hasText: "Trakt" });
    await trakt.getByRole("button", { name: "Connect" }).click();
    await expect(trakt.getByText("5055CC52")).toBeVisible();
    // Back from the browser six minutes later, before the code was answered.
    await page.clock.setFixedTime(await page.evaluate(() => Date.now() + 6 * 60_000));
    await page.evaluate(() => document.dispatchEvent(new Event("visibilitychange")));
    await expect(trakt.getByText("5055CC52")).toBeVisible();
    await expect(gate(page)).toHaveCount(0);
  });

  test("a list being imported isn't thrown away", async ({ page }) => {
    await open(page);
    await page.getByRole("link", { name: "Library", exact: true }).first().click();
    await page.getByRole("link", { name: "Import titles" }).click();
    const box = page.getByLabel("Or paste a list here");
    await box.fill("Const,Title,Title Type");
    await page.clock.runFor("20:00");
    await expect(gate(page)).toHaveCount(0);
    await expect(box).toHaveValue("Const,Title,Title Type");
    await box.fill("");
    await page.clock.runFor("05:10");
    await expect(gate(page)).toBeVisible();
  });
});

// What the profile keeps is found too (R-DESC-14): "Show 2" is in the preview's history, and here
// the series list only brings it when asked by its whole name.
async function withoutShow2(page: Page) {
  await page.route(/\/catalog\/series\/.*search=/, (route) => {
    const whole = decodeURIComponent(route.request().url()).includes("search=show 2");
    return route.fulfill({ json: { metas: titles("series").filter((m) => whole || m.name !== "Show 2") } });
  });
}
const KEPT = "Library and watch history";

test("a title of one's own that no catalog brought shows under the results, and nothing jumps", async ({ page }) => {
  await openHome(page);
  await withoutShow2(page);
  await search(page, "sho");
  await expect(page.locator(".results h2").last()).toHaveText(KEPT);
  const kept = page.locator(".results .shelf").filter({ has: page.getByRole("heading", { name: KEPT }) });
  await expect(kept.getByRole("link")).toHaveText([/Show 2/]);
  const first = page.locator(".results h2").first();
  const before = await first.boundingBox();
  let answer = () => {};
  const held = new Promise<void>((done) => (answer = done));
  await page.route(/\/catalog\/.*search=show%202/, async (route) => {
    await held;
    await route.fallback();
  });
  // While the next answer is on its way the page is still about the last one.
  await page.getByRole("textbox", { name: "Search" }).fill("show 2");
  await expect(page.locator(".box.busy")).toBeVisible();
  await expect(kept).toBeVisible();
  answer();
  await expect(topResult(page).getByRole("link", { name: /Show 2/ })).toBeVisible();
  await expect(kept).toHaveCount(0);
  expect(await first.boundingBox()).toEqual(before);
});

test("going back to a search with one's own titles finds its rows and the card opened", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await openHome(page);
  await withoutShow2(page);
  await search(page, "sho");
  const rows = page.locator(".results .scroll-x");
  await expect(rows).toHaveCount(3);
  await rows.first().evaluate((el) => el.scrollTo({ left: 400, behavior: "instant" }));
  const left = await rows.first().evaluate((el) => el.scrollLeft);
  expect(left).toBeGreaterThan(200);
  await rows.last().getByRole("link", { name: /Show 2/ }).click();
  await expect(page.getByRole("heading", { name: "Show 2", level: 1 })).toBeVisible();
  await page.goBack();
  await expect(rows.last().getByRole("link", { name: /Show 2/ })).toBeFocused();
  await expect.poll(() => rows.first().evaluate((el, x) => Math.abs(el.scrollLeft - x), left)).toBeLessThan(3);
});

// One list never answers and the other has nothing by that name.
test("a search that found only one's own titles says what didn't answer, and is there going back", async ({ page }) => {
  await openHome(page);
  await page.route(/\/catalog\/movie\/.*search=/, (route) => route.abort());
  await page.route(/\/catalog\/series\/.*search=/, (route) => route.fulfill({ json: { metas: [] } }));
  await search(page, "show 2");
  const kept = page.locator(".results").getByRole("link", { name: /Show 2/ });
  await expect(kept).toBeVisible();
  await expect(page.getByText("Couldn't load this catalog from Cinemeta.")).toBeVisible();
  await expect(page.getByText(/Nothing found/)).toHaveCount(0);
  await kept.click();
  await expect(page.getByRole("heading", { name: "Show 2", level: 1 })).toBeVisible();
  await page.route(/\/catalog\/.*search=/, () => {});
  await page.goBack();
  await expect(kept).toBeFocused();
});

test("without internet one's own titles don't wait for the catalogs", async ({ page }) => {
  await openHome(page);
  await page.getByRole("link", { name: "Search" }).first().click();
  // The catalogs are never heard from again.
  await page.route(/\/catalog\/.*search=/, () => {});
  await page.evaluate(() => window.dispatchEvent(new Event("offline")));
  await page.getByRole("textbox", { name: "Search" }).fill("show 2");
  await expect(page.locator(".results").getByRole("link", { name: /Show 2/ })).toBeVisible();
  await expect(page.locator(".waiting")).toHaveCount(0);
});

test.describe("in Portuguese", () => {
  test.use({ locale: "pt-BR" });
  // Saved by its name in the file, never on screen before: found by the name its card has.
  test("a saved title is found by its name in the app's language", async ({ page }) => {
    await fixedCinemeta(page);
    await page.addInitScript(() => sessionStorage.setItem("tutio.profileChosen", "a"));
    await page.goto("/import?seed&fail=search");
    await page.getByRole("button", { name: /IMDb CSV/ }).click();
    await page.getByLabel("Ou cole uma lista aqui").fill("Const,Title,Title Type\ntt0099785,Home Alone,Movie");
    await page.getByRole("button", { name: "Conferir títulos" }).click();
    await page.getByRole("button", { name: "Importar", exact: true }).click();
    await page.getByRole("link", { name: "Buscar" }).first().click();
    await page.getByRole("textbox", { name: "Buscar" }).fill("esqueceram");
    await expect(page.locator(".results").getByRole("link", { name: "Esqueceram de Mim" })).toBeVisible();
  });
});
