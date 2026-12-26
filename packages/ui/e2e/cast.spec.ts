import { devices, expect, test, type Locator, type Page } from "@playwright/test";

// Who is in a title: the faces on its page and the cast's panel in the player. One movie and one
// series, served by the tests themselves (as in smoke.spec.ts); the people are the mock's
// (`mockCast`): the add-on's names first, then invented ones.
const MOVIE = { id: "tt4000", type: "movie", name: "Long Film" };
const SERIES = { id: "tt4001", type: "series", name: "Long Show" };
const SYNOPSIS = "A retired mapmaker returns to the island where the sea moved the coast overnight, and nobody else remembers it. ".repeat(3).trim();

const episodes = [1, 2].flatMap((season) =>
  [1, 2, 3].map((episode) => ({
    id: `${SERIES.id}:${season}:${episode}`,
    title: `Part ${season}.${episode}`,
    season,
    episode,
    released: "2020-01-01T00:00:00.000Z",
  })),
);

interface Options {
  /** Added to the first address: mock flags. */
  flags?: string;
  who?: RegExp;
  touch?: boolean;
  /** Awaited before the answer about the cast. */
  hold?: Promise<void>;
}

async function openTitle(page: Page, title: { id: string; type: string; name: string }, { flags = "", who = /Felipe/, touch = false, hold }: Options = {}) {
  let asked = 0;
  await page.route(/^https?:\/\/(?!127\.0\.0\.1|localhost)/, async (route) => {
    const url = new URL(route.request().url());
    if (url.hostname !== "v3-cinemeta.strem.io") return route.abort();
    // `Animation`: what the mock's kids profile may see.
    const about = (m: typeof title) => ({ ...m, releaseInfo: "2020", genres: ["Animation"], description: SYNOPSIS });
    if (url.pathname.endsWith("/manifest.json"))
      return route.fulfill({
        json: {
          id: "com.linvo.cinemeta",
          version: "3.0.0",
          name: "Cinemeta",
          resources: ["catalog", "meta"],
          types: ["movie", "series"],
          catalogs: [
            { type: "movie", id: "top", name: "Popular" },
            { type: "series", id: "top", name: "Popular" },
          ],
        },
      });
    const found = [MOVIE, SERIES].find((m) => url.pathname.endsWith(`/meta/${m.type}/${m.id}.json`));
    if (found) {
      // The page asks for the title first; the mock reads it again for its cast.
      if (++asked > 1) await hold;
      const videos = found === SERIES ? episodes : [];
      return route.fulfill({ json: { meta: { ...about(found), videos, cast: ["Ann Actor", "Bo Actor"], director: ["Di Rector"] } } });
    }
    return route.fulfill({ json: { metas: [MOVIE, SERIES].filter((m) => url.pathname.includes(`/catalog/${m.type}/`)).map(about) } });
  });
  await page.goto(`/?seed${flags}`);
  const profile = page.getByRole("dialog", { name: "Who's watching?" }).getByRole("button", { name: who });
  await (touch ? profile.tap() : profile.click());
  const card = page.locator(`a.card[href="/detail/${title.type}/${title.id}"]`).first();
  await (touch ? card.tap() : card.click());
  await expect(page.getByRole("heading", { name: title.name, level: 1 })).toBeVisible();
}

const faces = (page: Page) => page.getByRole("list", { name: "Cast" });
const watch = (page: Page) => page.getByRole("button", { name: /^Watch/ }).first();
const castButton = (page: Page) => page.getByRole("button", { name: "Cast", exact: true });
const panel = (page: Page) => page.getByRole("dialog", { name: "Cast" });

async function play(page: Page, touch = false) {
  await (touch ? watch(page).tap() : watch(page).click());
  await expect(page.getByRole("button", { name: "Pause" })).toBeVisible();
}

const top = async (what: Locator) => (await what.boundingBox())!.y;

test("a title's page shows who is in it, with characters, and nothing moves when they arrive", async ({ page }) => {
  await page.setViewportSize({ width: 1360, height: 820 });
  let answer = () => {};
  await openTitle(page, MOVIE, { hold: new Promise((r) => (answer = r)) });
  // Without an answer yet, the add-on's names stand in after a moment.
  await expect(page.getByRole("link", { name: "Ann Actor" })).toBeVisible();
  await expect(faces(page)).toHaveCount(0);
  const director = page.getByRole("link", { name: "Di Rector" });
  const synopsis = page.locator("p.desc");
  const before = [await top(watch(page)), await top(synopsis), await top(director)];
  answer();
  await expect(faces(page).getByRole("link")).toHaveCount(4);
  await expect(faces(page).getByRole("link", { name: "Ann Actor, Alex Moreau" })).toBeVisible();
  expect([await top(watch(page)), await top(synopsis), await top(director)]).toEqual(before);
  await expect(watch(page)).toBeInViewport({ ratio: 1 });
  await expect(synopsis).toBeInViewport({ ratio: 1 });
  // Without a photo, the initial.
  await expect(faces(page).getByRole("link", { name: /^Maximiliana/ })).toContainText("M");
  await faces(page).getByRole("link", { name: /^Bo Actor/ }).click();
  await expect(page).toHaveURL(/\/person\?.*person=9001/);
  await expect(page.getByRole("heading", { name: "Bo Actor", level: 1 })).toBeVisible();
});

test("without TMDB's cast the title keeps the add-on's names and the player has no button", async ({ page }) => {
  await openTitle(page, MOVIE, { flags: "&nocast" });
  await expect(page.getByRole("link", { name: "Ann Actor" })).toBeVisible();
  await expect(page.getByRole("link", { name: "Bo Actor" })).toBeVisible();
  await play(page);
  // The answer comes with the picture: give it time to be wrong.
  await page.waitForTimeout(800);
  await expect(castButton(page)).toHaveCount(0);
});

test("with the switch off nobody is asked about, and the names are plain text", async ({ page }) => {
  await openTitle(page, MOVIE);
  await expect(faces(page)).toBeVisible();
  await page.getByRole("link", { name: "Settings" }).first().click();
  const art = page.getByRole("checkbox", { name: "Titles and posters in your language" });
  await page.locator("label.switch", { has: art }).click();
  await expect(art).not.toBeChecked();
  await page.goBack();
  await expect(page.getByText("Ann Actor, Bo Actor")).toBeVisible();
  await expect(faces(page)).toHaveCount(0);
  await expect(page.getByRole("link", { name: "Ann Actor" })).toHaveCount(0);
  await play(page);
  await page.waitForTimeout(800);
  await expect(castButton(page)).toHaveCount(0);
});

test("the player's cast opens a card and comes back with the mouse, and the film goes on", async ({ page }) => {
  await openTitle(page, SERIES);
  await play(page);
  await castButton(page).click();
  const guests = panel(page).getByRole("list", { name: "Guests in this episode" });
  await expect(guests.getByRole("button")).toHaveCount(3);
  await expect(panel(page).getByRole("list", { name: "Season cast" }).getByRole("button").first()).toHaveAccessibleName("Ann Actor, Alex Moreau");
  await expect(panel(page)).toContainText("Data from TMDB");

  await guests.getByRole("button", { name: /^Pavel/ }).click();
  await expect(panel(page).getByRole("heading", { name: "Pavel Novotný" })).toBeVisible();
  await expect(panel(page)).toContainText("Sergeant Dvořák");
  await expect(panel(page)).toContainText("Pavel Novotný is an actor and director.");
  await expect(panel(page).getByRole("heading", { name: "Known for" })).toBeVisible();
  // What they are known for is there to read: no way out of the film.
  await expect(panel(page).getByRole("link")).toHaveCount(0);
  await panel(page).getByRole("button", { name: "Read more" }).click();
  await expect(panel(page).getByRole("button", { name: "Show less" })).toBeVisible();
  await panel(page).getByRole("button", { name: "Back to the cast" }).click();
  await expect(guests.getByRole("button", { name: /^Pavel/ })).toBeFocused();

  await panel(page).getByRole("button", { name: "Close" }).click();
  await expect(panel(page)).toHaveCount(0);
  await expect(castButton(page)).toBeFocused();
  await expect(page).toHaveURL(/\/player/);
  await expect(page.getByRole("button", { name: "Pause" })).toBeVisible();
  // A click on the picture only closes it.
  await castButton(page).click();
  await page.mouse.click(200, 300);
  await expect(panel(page)).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Pause" })).toBeVisible();
});

test("the player's cast works from the keyboard, and Esc goes back one step at a time", async ({ page }) => {
  await openTitle(page, SERIES);
  await play(page);
  await castButton(page).focus();
  await page.keyboard.press("Enter");
  const people = panel(page).locator("button.row");
  await expect(people.first()).toBeFocused();
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("ArrowDown");
  await expect(people.nth(3)).toBeFocused();
  // Left and Right don't seek behind it.
  await page.keyboard.press("ArrowRight");
  await expect(page.locator(".hint")).toHaveCount(0);
  await page.keyboard.press("Enter");
  await expect(panel(page).getByRole("button", { name: "Back to the cast" })).toBeFocused();
  await expect(panel(page).getByRole("heading", { name: "Known for" })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(people.nth(3)).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(panel(page)).toHaveCount(0);
  await expect(castButton(page)).toBeFocused();
  await expect(page).toHaveURL(/\/player/);
  await page.keyboard.press("Escape");
  await expect(page).toHaveURL(/\/detail\/series\/tt4001$/);
});

test("a movie's cast has no headings of its own", async ({ page }) => {
  await openTitle(page, MOVIE);
  await play(page);
  await castButton(page).click();
  await expect(panel(page).getByRole("list", { name: "Cast" }).getByRole("button")).toHaveCount(13);
  await expect(panel(page).getByRole("heading")).toHaveCount(1);
});

test("a kids profile reads the cast in the player and opens nobody", async ({ page }) => {
  await openTitle(page, SERIES, { who: /Bia/ });
  // On the title's page, people open as they did before (their titles are filtered).
  await expect(faces(page).getByRole("link", { name: /^Ann Actor/ })).toBeVisible();
  await play(page);
  await castButton(page).focus();
  await page.keyboard.press("Enter");
  await expect(panel(page)).toContainText("Pavel Novotný");
  await expect(panel(page)).toContainText("Sergeant Dvořák");
  await expect(panel(page).getByRole("button")).toHaveCount(1);
  await expect(panel(page).getByRole("button", { name: "Close" })).toBeVisible();
  // The arrows scroll what can't be walked through.
  await expect(panel(page).getByText("Data from TMDB")).not.toBeInViewport();
  for (let i = 0; i < 12; i++) await page.keyboard.press("ArrowDown");
  await expect(panel(page).getByText("Data from TMDB")).toBeInViewport();
  await page.keyboard.press("Escape");
  await expect(panel(page)).toHaveCount(0);
  await expect(castButton(page)).toBeFocused();
});

test.describe("on a phone held sideways", () => {
  const { defaultBrowserType: _, ...phone } = devices["Pixel 7 landscape"];
  test.use({ ...phone, viewport: { width: 844, height: 390 } });

  test("the button sits opposite Back, and the panel is a sheet a thumb can use", async ({ page }) => {
    await openTitle(page, SERIES, { touch: true });
    await play(page, true);
    const at = (await castButton(page).boundingBox())!;
    const back = (await page.getByRole("button", { name: "Back", exact: true }).boundingBox())!;
    expect(at.width).toBeGreaterThanOrEqual(44);
    expect(at.height).toBeGreaterThanOrEqual(44);
    expect(Math.abs(at.y - back.y)).toBeLessThan(2);
    // The bar below keeps to one line, inside the screen.
    const bar = page.locator(".bottom .bar");
    expect(await bar.evaluate((el) => el.scrollWidth <= el.clientWidth)).toBe(true);
    await castButton(page).tap();
    const sheet = (await panel(page).boundingBox())!;
    expect(sheet.height).toBe(390);
    expect(sheet.x + sheet.width).toBe(844);
    const row = panel(page).locator("button.row").first();
    expect(Math.round((await row.boundingBox())!.height)).toBeGreaterThanOrEqual(44);
    await row.tap();
    await panel(page).getByRole("button", { name: "Back to the cast" }).tap();
    await expect(row).toBeVisible();
    // A tap on the film closes the sheet, and does nothing else.
    await page.touchscreen.tap(120, 200);
    await expect(panel(page)).toHaveCount(0);
    await expect(page.getByRole("button", { name: "Pause" })).toBeVisible();
  });
});

// The Android app as far as the page can tell: its user agent, and a Tauri whose commands the
// preview's own backend answers. `androidBack` is the phone's Back button.
test.describe("in the Android app", () => {
  const { defaultBrowserType: _, ...phone } = devices["Pixel 7 landscape"];
  test.use(phone);

  test.beforeEach(async ({ page }) => {
    await page.addInitScript(() => {
      type Callback = (message: unknown) => void;
      const w = window as unknown as Record<string, unknown> & { __tutioPlayer?: Callback };
      const callbacks = new Map<number, Callback>();
      const listeners: { id: number; sent: number }[] = [];
      let ids = 0;
      const mock = import(`${location.origin}/src/lib/mock.ts`).then((m) => {
        m.mockListen("player", (e: { payload: unknown }) => w.__tutioPlayer?.(e.payload));
        m.seedPreview();
        return m;
      });
      w.__TAURI_INTERNALS__ = {
        metadata: { currentWindow: { label: "main" }, currentWebview: { label: "main", windowLabel: "main" } },
        transformCallback: (cb: Callback) => (callbacks.set(++ids, cb), ids),
        unregisterCallback: (id: number) => callbacks.delete(id),
        invoke: async (cmd: string, args: Record<string, unknown>) => {
          if (cmd === "plugin:app|register_listener") listeners.push({ id: (args.handler as { id: number }).id, sent: 0 });
          if (cmd === "plugin:app|remove_listener") listeners.splice(listeners.findIndex((l) => l.id === args.channelId), 1);
          return cmd.startsWith("plugin:") ? 1 : (await mock).mockInvoke(cmd, args);
        },
      };
      w.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: () => {} };
      w.androidBack = () => {
        for (const l of [...listeners]) callbacks.get(l.id)?.({ index: l.sent++, message: { canGoBack: true } });
        return listeners.length;
      };
    });
  });

  const androidBack = async (page: Page) =>
    expect(await page.evaluate(() => (window as unknown as { androidBack: () => number }).androidBack())).toBe(1);

  test("Back closes a person's card, then the cast, then the player", async ({ page }) => {
    await openTitle(page, SERIES, { touch: true });
    await play(page, true);
    await castButton(page).tap();
    const person = panel(page).getByRole("button", { name: /^Pavel/ });
    await person.tap();
    await expect(panel(page).getByRole("heading", { name: "Pavel Novotný" })).toBeVisible();
    await androidBack(page);
    await expect(person).toBeVisible();
    await expect(page).toHaveURL(/\/player/);
    await androidBack(page);
    await expect(panel(page)).toHaveCount(0);
    await expect(page).toHaveURL(/\/player/);
    await androidBack(page);
    await expect(page).toHaveURL(/\/detail\/series\/tt4001$/);
  });

  test("Back closes the list of seasons before the episodes", async ({ page }) => {
    await openTitle(page, SERIES, { touch: true });
    await play(page, true);
    await page.getByRole("button", { name: "Episodes", exact: true }).tap();
    const episodesPanel = page.getByRole("dialog", { name: "Episodes" });
    await episodesPanel.getByRole("button", { name: "Season 1", exact: true }).tap();
    const seasons = page.getByRole("menu", { name: "Seasons" });
    await expect(seasons).toBeVisible();
    await androidBack(page);
    await expect(seasons).toHaveCount(0);
    await expect(episodesPanel.getByRole("button", { name: /Part 1\.2/ })).toBeVisible();
    await androidBack(page);
    await expect(episodesPanel).toHaveCount(0);
    await expect(page).toHaveURL(/\/player/);
    await androidBack(page);
    await expect(page).toHaveURL(/\/detail\/series\/tt4001$/);
  });

  // The mock's film is 42 minutes long, the last two its credits.
  const seekTo = (page: Page, secs: number) =>
    page.evaluate(
      (at) => (window as unknown as { __TAURI_INTERNALS__: { invoke: (cmd: string, args: unknown) => Promise<unknown> } }).__TAURI_INTERNALS__.invoke("player_command", { args: ["seek", String(at), "absolute"] }),
      secs,
    );

  // The Windows app's case (Android's player reads no chapters), on the same page.
  test("the file's chapters don't wait for the community's times, nor go with a late answer", async ({ page }) => {
    await openTitle(page, SERIES, { touch: true });
    await page.evaluate(() => {
      type Invoke = (cmd: string, args: { videoId?: string }) => Promise<unknown>;
      const tauri = (window as unknown as { __TAURI_INTERNALS__: { invoke: Invoke } }).__TAURI_INTERNALS__;
      const real = tauri.invoke;
      let asked = 0;
      // The first question about the title is answered 6 s later, with nothing.
      tauri.invoke = (cmd, args) => (cmd === "skip_segments" && args.videoId && !asked++ ? new Promise((r) => setTimeout(r, 6000, [])) : real(cmd, args));
    });
    await play(page, true);
    const parts = page.locator("[data-part]");
    await expect(parts).toHaveCount(3, { timeout: 3000 });
    // One more chapter arrives: a second question, answered before the first.
    const chapters = [["Recap", 0], ["Opening", 20], ["Part A", 110], ["Part B", 900], ["Credits", 2400]].map(([title, time]) => ({ title, time }));
    await page.evaluate(
      (value) => (window as unknown as { __tutioPlayer: (e: unknown) => void }).__tutioPlayer({ type: "property", name: "chapter-list", value }),
      chapters,
    );
    await page.waitForTimeout(6500);
    await expect(parts).toHaveCount(3);
  });

  test("Back puts away the next episode's card over the credits, then leaves the player", async ({ page }) => {
    await openTitle(page, SERIES, { touch: true });
    await play(page, true);
    await seekTo(page, 2405);
    const card = page.getByRole("region", { name: "Next episode" });
    await expect(card).toBeVisible();
    await androidBack(page);
    await expect(card).toHaveCount(0);
    await expect(page).toHaveURL(/\/player/);
    await androidBack(page);
    await expect(page).toHaveURL(/\/detail\/series\/tt4001$/);
  });

  test("Back from the countdown at the end leaves the film alone", async ({ page }) => {
    await openTitle(page, SERIES, { touch: true });
    await play(page, true);
    await seekTo(page, 2520);
    const countdown = page.getByRole("dialog", { name: "Next episode" });
    await expect(countdown).toBeVisible();
    await androidBack(page);
    await expect(countdown).toHaveCount(0);
    // The end is in the credits: their card doesn't come in its place.
    await expect(page.getByRole("region", { name: "Next episode" })).toHaveCount(0);
    await expect(page).toHaveURL(/\/player/);
    await androidBack(page);
    await expect(page).toHaveURL(/\/detail\/series\/tt4001$/);
  });

  test("the small window has neither the button nor the panel", async ({ page }) => {
    await openTitle(page, SERIES, { touch: true });
    await play(page, true);
    await castButton(page).tap();
    await expect(panel(page)).toBeVisible();
    const pip = (on: boolean) =>
      page.evaluate((value) => (window as unknown as { __tutioPlayer: (e: unknown) => void }).__tutioPlayer({ type: "property", name: "pip", value }), on);
    await pip(true);
    await expect(panel(page)).toHaveCount(0);
    await expect(castButton(page)).toBeHidden();
    await pip(false);
    await expect(castButton(page)).toBeVisible();
    await expect(panel(page)).toHaveCount(0);
  });
});
