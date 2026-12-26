import { devices, expect, test, type Page } from "@playwright/test";

// "Tonight" (R-DESC-16) over the mock's stand-in (src/lib/mockForYou.ts) and a small fixed Cinemeta
// whose titles say how long they are. The rules themselves are the core's (`taste/tonight.rs`).
const KINDS: Record<string, { name: string; genres: string[]; minutes: number }[]> = {
  movie: [
    { name: "Crime", genres: ["Crime", "Mystery"], minutes: 110 },
    { name: "Comedy", genres: ["Comedy"], minutes: 88 },
    { name: "Animation", genres: ["Animation", "Family"], minutes: 80 },
  ],
  series: [
    { name: "Crime", genres: ["Crime", "Mystery"], minutes: 55 },
    { name: "Comedy", genres: ["Comedy"], minutes: 22 },
    { name: "Animation", genres: ["Animation", "Family"], minutes: 20 },
  ],
};
const titles = (type: string) =>
  KINDS[type].flatMap(({ name, genres, minutes }, kind) =>
    Array.from({ length: 5 }, (_, i) => ({
      id: `tt${type === "movie" ? 3 : 4}${kind}0${i}`,
      type,
      name: `${name} ${type === "movie" ? "Film" : "Show"} ${i + 1}`,
      releaseInfo: "2015",
      runtime: `${minutes} min`,
      imdbRating: "7.5",
      description: "A title served by the smoke test.",
      genres,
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
            extra: [{ name: "search" }, { name: "genre", options: ["Crime", "Comedy", "Animation"] }],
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
/** Through "For you", where its button is. */
async function tonight(page: Page) {
  await discover(page).click();
  await page.getByRole("link", { name: "Tonight", exact: true }).click();
  await expect(page).toHaveURL(/\/tonight$/);
}
const cards = (page: Page) => page.locator("[data-tonight]");
const card = (page: Page, id: string) => page.locator(`[data-tonight="${id}"]`);
const time = (page: Page) => page.getByRole("group", { name: "Time" });
const mood = (page: Page) => page.getByRole("group", { name: "In the mood for" });
const idsOf = (page: Page) => cards(page).evaluateAll((all) => all.map((c) => (c as HTMLElement).dataset.tonight!));

test("three titles that fit, each for a reason of its own", async ({ page }) => {
  await open(page);
  await tonight(page);
  await expect(page.getByRole("heading", { name: "Tonight", level: 1 })).toBeVisible();
  await expect(discover(page)).toHaveAttribute("aria-current", "page");
  await expect(page.locator(".cards h2")).toHaveText(["The safe bet", "Already started", "Something different"]);
  await expect(cards(page).nth(0)).toContainText("Because you finished Dark");
  await expect(cards(page).nth(1)).toContainText(/You stopped with \d+ min to go/);
  await expect(cards(page).nth(2)).toContainText("Nothing like Dark or Narcos");
  for (const i of [0, 1, 2]) await expect(cards(page).nth(i)).toContainText(/ends at \d+:\d\d/);
});

test("the time and the mood change the cards, and are there next time", async ({ page }) => {
  await open(page);
  await tonight(page);
  await expect(time(page).getByRole("button", { name: "No limit" })).toHaveAttribute("aria-pressed", "true");
  await time(page).getByRole("button", { name: /^1h 30m/ }).click();
  await mood(page).getByRole("button", { name: "A laugh" }).click();
  const comedies = /^tt(31|41)0/;
  await expect.poll(async () => (await idsOf(page)).every((id) => comedies.test(id))).toBe(true);
  await expect(cards(page)).toHaveCount(3);

  // Less time: the films, 88 minutes long, are out.
  await time(page).getByRole("button", { name: /^45 min/ }).click();
  await expect.poll(async () => (await idsOf(page)).every((id) => /^tt410/.test(id))).toBe(true);
  await expect(cards(page).first()).toContainText("22 min an episode");

  await page.getByRole("link", { name: "Home", exact: true }).first().click();
  await tonight(page);
  await expect(time(page).getByRole("button", { name: /^45 min/ })).toHaveAttribute("aria-pressed", "true");
  await expect(mood(page).getByRole("button", { name: "A laugh" })).toHaveAttribute("aria-pressed", "true");
});

test("Home asks for the time, and Settings can take the question away", async ({ page }) => {
  await open(page);
  const home = page.getByRole("navigation", { name: "What to watch tonight?" });
  await home.getByRole("link", { name: "1h 30m" }).click();
  // The time came with the link; the address doesn't keep it.
  await expect(page).toHaveURL(/\/tonight$/);
  await expect(time(page).getByRole("button", { name: /^1h 30m/ })).toHaveAttribute("aria-pressed", "true");
  await expect(cards(page).first()).toBeVisible();

  await page.getByRole("link", { name: "Settings" }).first().click();
  const shown = page.getByRole("checkbox", { name: /^Show “What to watch tonight\?”/ });
  await page.locator("label.switch", { has: shown }).click();
  await expect(shown).not.toBeChecked();
  await page.getByRole("link", { name: "Home", exact: true }).first().click();
  await expect(page.getByRole("heading", { name: "Continue watching" })).toBeVisible();
  await expect(home).toHaveCount(0);
});

test("turning one down changes that card only, and undo brings it back", async ({ page }) => {
  await open(page);
  await tonight(page);
  await expect(cards(page)).toHaveCount(3);
  const [first, ...others] = await idsOf(page);

  // From the keyboard: the focus stays on the same button, now the next title's.
  await card(page, first).getByRole("button", { name: /^Not this one/ }).focus();
  await page.keyboard.press("Enter");
  await expect(card(page, first)).toHaveCount(0);
  const [second, ...same] = await idsOf(page);
  expect(same).toEqual(others);
  await expect(card(page, second).getByRole("button", { name: /^Not this one/ })).toBeFocused();

  await card(page, second).getByRole("button", { name: /^Not interested in / }).click();
  await expect(card(page, second)).toHaveCount(0);
  await expect(page.getByRole("status").filter({ hasText: "won't be suggested again" })).toBeVisible();
  await page.getByRole("button", { name: "Undo" }).click();
  await expect(card(page, second).getByRole("link", { name: /^(Watch|See episodes)/ })).toBeFocused();
  expect((await idsOf(page)).slice(1)).toEqual(others);
});

test("surprise me stops on one with its reason, and plays nothing by itself", async ({ page }) => {
  await open(page);
  await tonight(page);
  await expect(cards(page)).toHaveCount(3);
  await page.getByRole("button", { name: "Surprise me" }).click();
  const stage = page.getByRole("region", { name: "Surprise me" });
  await expect(stage.locator(".reel")).toBeVisible();
  await expect(stage.getByText("Tonight, this one", { exact: true })).toBeVisible();
  const first = await stage.locator("[data-tonight]").getAttribute("data-tonight");
  await stage.getByRole("button", { name: "Another one" }).click();
  await expect(stage.locator("[data-tonight]")).toHaveCount(1);
  await expect(stage.locator("[data-tonight]")).not.toHaveAttribute("data-tonight", first!);
  await expect(page).toHaveURL(/\/tonight$/);

  await page.keyboard.press("Escape");
  await expect(stage).toHaveCount(0);
  await expect(cards(page)).toHaveCount(3);
  await expect(page.getByRole("button", { name: "Surprise me" })).toBeFocused();
});

test("with less motion the surprise is just there", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  await open(page);
  await tonight(page);
  await expect(cards(page)).toHaveCount(3);
  // Anything that ran would be seen by this.
  await page.evaluate(() => {
    const seen = window as unknown as { ran: boolean };
    seen.ran = false;
    new MutationObserver(() => (seen.ran ||= !!document.querySelector(".reel"))).observe(document.body, { childList: true, subtree: true });
  });
  await page.getByRole("button", { name: "Surprise me" }).click();
  await expect(page.getByText("Tonight, this one", { exact: true })).toBeVisible();
  expect(await page.evaluate(() => (window as unknown as { ran: boolean }).ran)).toBe(false);
});

test("a film plays at once, a series opens on its episodes", async ({ page }) => {
  await open(page);
  await tonight(page);
  await mood(page).getByRole("button", { name: "A laugh" }).click();
  await time(page).getByRole("button", { name: /^45 min/ }).click();
  await page.getByRole("link", { name: "See episodes: Comedy Show 1" }).click();
  await expect(page).toHaveURL(/\/detail\/series\/tt4100$/);
  await page.goBack();
  await time(page).getByRole("button", { name: /^1h 30m/ }).click();
  await page.getByRole("link", { name: "Watch: Comedy Film 1" }).click();
  await expect(page).toHaveURL(/\/player/);
});

test("with no add-on to play it from, a film opens its page", async ({ page }) => {
  await open(page, { at: "/?seed&nosource" });
  await discover(page).click();
  await page.getByRole("link", { name: "Tonight", exact: true }).click();
  await mood(page).getByRole("button", { name: "A laugh" }).click();
  await page.getByRole("link", { name: "Watch: Comedy Film 1" }).click();
  await expect(page).toHaveURL(/\/detail\/movie\/tt3100/);
});

test("nothing fits: one of the two is loosened from there", async ({ page }) => {
  await open(page);
  await tonight(page);
  await time(page).getByRole("button", { name: /^45 min/ }).click();
  await mood(page).getByRole("button", { name: "Learning something" }).click();
  await expect(page.getByRole("heading", { name: "Nothing fits that right now" })).toBeVisible();
  await page.getByRole("button", { name: "No time limit" }).click();
  await expect(time(page).getByRole("button", { name: "No limit" })).toHaveAttribute("aria-pressed", "true");
  await page.getByRole("button", { name: "Any mood" }).click();
  await expect(cards(page)).toHaveCount(3);
});

test("turning everything down ends, and starts over", async ({ page }) => {
  await open(page);
  await tonight(page);
  await time(page).getByRole("button", { name: /^45 min/ }).click();
  await mood(page).getByRole("button", { name: "A laugh" }).click();
  const no = page.getByRole("button", { name: /^Not this one/ });
  await expect(no.first()).toBeVisible();
  const end = page.getByRole("heading", { name: "That was the last one" });
  for (let i = 0; i < 20 && !(await end.isVisible()); i++) await no.first().click();
  await expect(end).toBeVisible();
  await page.getByRole("button", { name: "Start over" }).click();
  await expect(cards(page).first()).toBeVisible();
});

test("offline says so, and trying again works", async ({ page }) => {
  const net = await open(page, { who: "Ana" });
  net.down = true;
  await tonight(page);
  // "For you" says the same words: be sure of the page they are on.
  await expect(page.getByRole("heading", { name: "Tonight", level: 1 })).toBeVisible();
  await expect(page.getByRole("heading", { name: "Couldn't look for suggestions" })).toBeVisible();
  net.down = false;
  await page.getByRole("button", { name: "Try again" }).click();
  await expect(cards(page)).toHaveCount(3);
});

test("a new profile is told these are popular, not its taste", async ({ page }) => {
  // Ana has watched nothing: "For you" asks for three picks first, "Tonight" doesn't.
  await open(page, { who: "Ana" });
  await tonight(page);
  await expect(cards(page)).toHaveCount(3);
  for (const i of [0, 1, 2]) await expect(cards(page).nth(i)).toContainText("Popular, not picked by your taste");
  await expect(page.getByText("Tutio doesn't know your taste yet")).toBeVisible();
  await page.getByRole("link", { name: "Pick titles you like" }).click();
  await expect(page.locator(".picks")).toBeVisible();
});

/** To an address nothing on screen leads to. */
const goTo = (page: Page, href: string) =>
  page.evaluate((to) => {
    const link = Object.assign(document.createElement("a"), { href: to });
    document.body.append(link);
    link.click();
    link.remove();
  }, href);

/** Another device put the kids mark on Bia (id 5), or took it off, and it just synced. */
const markKids = (page: Page, kids: boolean) =>
  page.evaluate((on) => dispatchEvent(new CustomEvent("mock:sync-changed", { detail: [{ id: 5, kids: on }] })), kids);

test("a kids profile gets kids' titles, and isn't offered a scare", async ({ page }) => {
  await open(page, { who: "Bia" });
  await tonight(page);
  await expect(cards(page)).toHaveCount(3);
  for (const id of await idsOf(page)) expect(id).toMatch(/^tt[34]20/);
  await expect(mood(page).getByRole("button", { name: "A laugh" })).toBeVisible();
  await expect(mood(page).getByRole("button", { name: /A scare|Suspense/ })).toHaveCount(0);

  // The mark comes off and back on: nothing of the adult's evening stays.
  await markKids(page, false);
  await mood(page).getByRole("button", { name: "Suspense" }).click();
  await expect(page.locator(".cards").getByText(/Crime/).first()).toBeAttached();
  await markKids(page, true);
  await expect(mood(page).getByRole("button", { name: /A scare|Suspense/ })).toHaveCount(0);
  await expect(page.getByText(/^Crime (Film|Show)/)).toHaveCount(0);
  await expect(cards(page)).toHaveCount(3);
  for (const id of await idsOf(page)) expect(id).toMatch(/^tt[34]20/);
});

test("a kids profile nothing can be shown to is told why, and Home doesn't ask", async ({ page }) => {
  await open(page, { who: "Bia", at: "/?seed&kidsblocked" });
  // Whoever is chosen as a kids profile lands on Home first.
  await expect(page.getByText("Nothing to show on this kids profile")).toBeVisible();
  await goTo(page, "/tonight");
  await expect(page.getByRole("heading", { name: "Nothing to show on this kids profile" })).toBeVisible();
  await expect(time(page)).toHaveCount(0);
  await expect(cards(page)).toHaveCount(0);
  await page.getByRole("link", { name: "Home", exact: true }).first().click();
  await expect(page.getByRole("navigation", { name: "What to watch tonight?" })).toHaveCount(0);
});

test.describe("on a phone", () => {
  const { defaultBrowserType: _, ...phone } = devices["Pixel 7"];
  test.use(phone);

  test("one card at a time, everything in reach of a thumb", async ({ page }) => {
    await open(page, { touch: true });
    await page.getByRole("navigation", { name: "What to watch tonight?" }).getByRole("link", { name: "No limit" }).tap();
    await expect(cards(page)).toHaveCount(3);
    expect(await page.evaluate(() => document.documentElement.scrollWidth - innerWidth)).toBeLessThanOrEqual(0);
    const targets = page.locator(".chips [aria-pressed], .surprise, [data-tonight] .actions > *");
    for (const box of await targets.evaluateAll((all) => all.map((e) => e.getBoundingClientRect().toJSON()))) {
      expect(box.height).toBeGreaterThanOrEqual(44);
      expect(box.width).toBeGreaterThanOrEqual(44);
    }

    // Turning one down leaves the thumb over the next one's buttons, with nothing on top of them.
    const [first] = await idsOf(page);
    await card(page, first).getByRole("button", { name: /^Not interested in / }).tap();
    await expect(page.getByRole("button", { name: "Undo" })).toBeVisible();
    await expect(card(page, first)).toHaveCount(0);
    const now = cards(page).first();
    await expect(now).toBeInViewport({ ratio: 0.9 });
    await now.getByRole("button", { name: /^Not interested in / }).tap({ trial: true });
  });

  test("the last choice is in sight, however far along its row", async ({ page }) => {
    await open(page, { touch: true });
    await page.getByRole("navigation", { name: "What to watch tonight?" }).getByRole("link", { name: "No limit" }).tap();
    const last = mood(page).getByRole("button", { name: "Learning something" });
    await last.tap();
    await expect(last).toHaveAttribute("aria-pressed", "true");
    // The app starts again: the moods aren't known until it answers.
    await page.goto("/tonight?seed");
    await expect(last).toHaveAttribute("aria-pressed", "true");
    await expect(last).toBeInViewport({ ratio: 1 });
  });
});
