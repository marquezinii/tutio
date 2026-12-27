import { devices, expect, test, type Page } from "@playwright/test";
import { androidBack, askedOf, inApp } from "./app";
import { MOVIE, pause, watch, webVersion } from "./web";

// Who is watching, their PINs and what the account's page changed meanwhile (R-PROF-4, R-PROF-9,
// R-PROF-10, R-PROF-11), over the preview's own family: Felipe (the main profile), Ana, Clarissa
// (whose PIN is 1234), Nilson and Bia (a child).
const titles = (type: string) =>
  Array.from({ length: 8 }, (_, i) => ({ id: `tt${type === "movie" ? 100 : 200}${i}`, type, name: `${type === "movie" ? "Film" : "Show"} ${i + 1}`, genres: ["Drama", "Family"] }));

async function catalogs(page: Page) {
  await page.route(/^https?:\/\/(?!127\.0\.0\.1|localhost)/, async (route) => {
    const url = new URL(route.request().url());
    if (url.hostname !== "v3-cinemeta.strem.io") return route.abort();
    const path = decodeURIComponent(url.pathname);
    const extra = [{ name: "search" }, { name: "genre", options: ["Drama"] }];
    if (path.endsWith("/manifest.json"))
      return route.fulfill({
        json: {
          id: "com.linvo.cinemeta", version: "3.0.0", name: "Cinemeta", resources: ["catalog", "meta"], types: ["movie", "series"], idPrefixes: ["tt"],
          catalogs: ["movie", "series"].map((type) => ({ type, id: "top", name: "Popular", extra })),
        },
      });
    const catalog = path.match(/\/catalog\/(movie|series)\//);
    if (catalog) return route.fulfill({ json: { metas: titles(catalog[1]) } });
    const meta = path.match(/\/meta\/(movie|series)\/([^/]+)\.json$/);
    return route.fulfill({ json: meta ? { meta: { ...titles(meta[1]).find((m) => m.id === meta[2]), videos: [] } } : {} });
  });
}

const gate = (page: Page) => page.getByRole("dialog", { name: "Who's watching?" });
const who = (page: Page, name: RegExp) => gate(page).getByRole("button", { name });
const card = (page: Page) => page.locator("a.card").first();
const avatar = (page: Page) => page.getByRole("link", { name: /Switch profile/ });
async function library(page: Page) {
  await page.getByRole("link", { name: "Library", exact: true }).first().click();
  await expect(page).toHaveURL(/\/library$/);
}
/** What the account's page changed, arriving with a sync. */
const accountSays = (page: Page, detail: object[]) => page.evaluate((detail) => window.dispatchEvent(new CustomEvent("mock:sync-changed", { detail })), detail);

/** All the way down the home, once its rows are in: until then each has a height of its own, and one without titles goes. */
async function toTheEnd(page: Page) {
  await expect(async () => {
    // A row asks for its titles only when it comes near the screen.
    await page.evaluate(() => document.querySelector(".rows > .slot:not(.mounted)")?.scrollIntoView());
    // Not the posters' own (`.art`): those load, or don't, in the room they have.
    await expect(page.locator(".rows > .slot:not(.mounted), .skeleton:not(.art)")).toHaveCount(0, { timeout: 500 });
  }).toPass();
  return page.evaluate(() => (scrollTo(0, document.documentElement.scrollHeight), Math.round(scrollY)));
}

async function open(page: Page, name = /Felipe/, query = "seed") {
  await catalogs(page);
  await page.goto(`/?${query}`);
  await who(page, name).click();
  if (query !== "seed" || !/Clarissa/.test(name.source)) await expect(card(page)).toBeVisible();
}

test.describe("on a phone", () => {
  const { defaultBrowserType: _, ...phone } = devices["Pixel 7"];
  test.use(phone);

  test("a profile is edited where it is in the list, with Save in reach", async ({ page }) => {
    await open(page);
    await page.goto("/settings?seed#perfis");
    const row = (name: string) => page.locator("ul.profiles > li", { hasText: name }).first();
    const edit = row("Ana").getByRole("button", { name: "Edit" });
    await edit.click();
    const editor = page.getByRole("group", { name: "Change Ana" });
    await expect(editor).toBeFocused();
    await expect(edit).toHaveAttribute("aria-expanded", "true");
    await expect(row("Ana")).toBeInViewport({ ratio: 1 });
    // Not only on screen: under a finger, over the bar at the foot.
    await editor.getByRole("button", { name: "Save" }).click({ trial: true });
    const box = await editor.getByRole("button", { name: "Save" }).boundingBox();
    expect(box!.y + box!.height).toBeLessThan(await page.locator("nav.bottom").evaluate((n) => n.getBoundingClientRect().top));
    await editor.getByRole("button", { name: "Cancel" }).click();
    await expect(edit).toBeFocused();
    await expect(edit).toHaveAttribute("aria-expanded", "false");
    // A new one's is where its button was.
    await page.getByRole("button", { name: "Add profile" }).click();
    await expect(page.getByRole("group", { name: "Add profile" })).toBeInViewport();
    await page.getByRole("group", { name: "Add profile" }).getByRole("button", { name: "Cancel" }).click();
    await expect(page.getByRole("button", { name: "Add profile" })).toBeFocused();
  });

  test("who's watching opened by mistake goes back to the page as it was left", async ({ page }) => {
    // Short, so the home scrolls whichever rows this preview has.
    await page.setViewportSize({ width: phone.viewport.width, height: 600 });
    await open(page);
    // All the way down, where a page that got any shorter meanwhile would show it.
    const at = await toTheEnd(page);
    expect(at).toBeGreaterThan(100);
    await avatar(page).evaluate((a: HTMLElement) => a.click());
    await expect(gate(page)).toBeVisible();
    await expect(card(page)).toBeHidden();
    await gate(page).getByRole("button", { name: "Cancel" }).click();
    await expect(gate(page)).toHaveCount(0);
    await expect(card(page)).toBeAttached();
    expect(await page.evaluate(() => Math.round(scrollY))).toBe(at);
    // Choosing oneself is the same; somebody else starts at home.
    await library(page);
    await avatar(page).click();
    await who(page, /Felipe/).click();
    await expect(page).toHaveURL(/\/library$/);
    await avatar(page).click();
    await who(page, /Ana/).click();
    await expect(page).toHaveURL((url) => url.pathname === "/");
  });

  test("nobody goes back to a profile that another device deleted", async ({ page }) => {
    await open(page, /Ana/);
    await avatar(page).click();
    await expect(gate(page).getByRole("button", { name: "Cancel" })).toBeVisible();
    // What a deletion does to the list: the backend goes on as another one.
    await accountSays(page, [{ id: 2, uid: "somebody-else" }]);
    await expect(gate(page).getByRole("button", { name: "Cancel" })).toHaveCount(0);
    await expect(gate(page)).toBeVisible();
  });
});

test.describe("in the Android app", () => {
  const { defaultBrowserType: _, ...phone } = devices["Pixel 7"];
  test.use(phone);
  test.beforeEach(({ page }) => inApp(page));

  test("Back leaves who's watching, not the page under it", async ({ page }) => {
    await open(page);
    await library(page);
    await avatar(page).tap();
    await expect(gate(page)).toBeVisible();
    await androidBack(page);
    await expect(gate(page)).toHaveCount(0);
    await expect(page).toHaveURL(/\/library$/);
  });
});

test("five wrong PINs: the pause is said once, the field keeps the focus, and the account's page ends it", async ({ page }) => {
  await open(page, /Clarissa/);
  const prompt = page.getByRole("dialog", { name: "Enter Clarissa's PIN" });
  const field = prompt.getByLabel("PIN");
  await expect(prompt.getByText("Forgot it?")).toHaveCount(0);
  for (let i = 0; i < 4; i++) {
    await field.fill("0000");
    await prompt.getByRole("button", { name: "Open" }).click();
    await expect(field).toHaveValue("");
    await expect(field).toBeFocused();
  }
  await expect(prompt.getByRole("alert")).toHaveText("That's not the PIN. Try again.");
  await expect(prompt.getByRole("button", { name: "My account" })).toBeVisible();
  // Nothing under the prompt answers the keyboard, wherever in it the focus is.
  await prompt.getByRole("button", { name: "Cancel" }).focus();
  await page.keyboard.press("/");
  await expect(page).toHaveURL((url) => url.pathname === "/");
  await field.fill("0000");
  await prompt.getByRole("button", { name: "Open" }).click();
  const said = prompt.getByRole("alert").locator("span").first();
  await expect(said).toHaveText("Too many tries. Wait 30 s.");
  await expect(prompt.getByText(/Wait 2\d s\./)).toBeVisible();
  await expect(said).toHaveText("Too many tries. Wait 30 s.");
  await expect(field).toBeFocused();
  await expect(field).not.toBeEditable();
  // Another PIN was set on the account's page: it can be typed at once.
  await accountSays(page, [{ id: 3, locked: true }]);
  await expect(field).toBeEditable();
  await field.fill("1234");
  await page.keyboard.press("Enter");
  await expect(prompt).toHaveCount(0);
  await expect(gate(page)).toHaveCount(0);
});

test("a profile whose PIN was taken away while it was asked opens", async ({ page }) => {
  await open(page, /Clarissa/);
  await expect(page.getByRole("dialog", { name: "Enter Clarissa's PIN" })).toBeVisible();
  await accountSays(page, [{ id: 3, locked: false }]);
  await expect(gate(page)).toHaveCount(0);
  await expect(page.getByRole("button", { name: /Profile: Clarissa/ })).toBeVisible();
});

test("leaving a kids profile says whose PIN it takes", async ({ page }) => {
  await open(page, /Bia/);
  await accountSays(page, [{ id: 1, locked: true }]);
  await page.getByRole("button", { name: /Switch profile/ }).click();
  const menu = page.getByRole("menu");
  // The menu says who is a child and who has a PIN.
  await expect(menu.getByRole("menuitemradio", { name: /Bia/ }).getByText("Kids")).toBeVisible();
  await expect(menu.getByRole("menuitemradio", { name: /Clarissa/ }).getByRole("img", { name: "Locked with a PIN" })).toBeVisible();
  await menu.getByRole("menuitemradio", { name: /Ana/ }).click();
  const prompt = page.getByRole("dialog", { name: "Ask Felipe to enter their PIN" });
  await prompt.getByLabel("PIN").fill("0000");
  await prompt.getByRole("button", { name: "Open" }).click();
  // A child is told, and not taken there.
  await expect(prompt.getByText("Forgot it?")).toBeVisible();
  await expect(prompt.getByRole("button", { name: "My account" })).toHaveCount(0);
});

test("asked again after a while, the same person finds the page where they left it", async ({ page }) => {
  await page.clock.install();
  await open(page);
  await page.getByRole("link", { name: "Settings" }).first().click();
  const after = page.getByRole("combobox", { name: "Ask again after" });
  await after.selectOption("5");
  await after.focus();
  const row = page.getByRole("heading", { name: "Player shortcuts" });
  await row.evaluate((el) => el.scrollIntoView({ block: "start" }));
  const at = await page.evaluate(() => Math.round(scrollY));
  expect(at).toBeGreaterThan(500);
  await page.clock.runFor("05:10");
  await expect(gate(page).getByRole("button", { name: "Cancel" })).toHaveCount(0);
  await who(page, /Felipe/).hover();
  await page.mouse.wheel(0, 400);
  await who(page, /Felipe/).click();
  await expect(row).toBeVisible();
  await expect(after).toBeFocused();
  expect(await page.evaluate(() => Math.round(scrollY))).toBe(at);
});

// The password changed somewhere else, or somebody signed this device out (E-4).
test("a device the account no longer takes says so on Home and in the profile menu, until it signs in", async ({ page }) => {
  const notice = page.getByRole("status").filter({ hasText: "This device stopped syncing with your account." });
  await open(page, /Bia/, "seed&refused");
  // A child manages no account.
  await page.getByRole("button", { name: /Switch profile/ }).click();
  await expect(page.getByRole("menuitem", { name: "Sign in again" })).toHaveCount(0);
  await expect(notice).toHaveCount(0);
  await page.getByRole("menuitemradio", { name: /Felipe/ }).click();
  await expect(notice).toBeVisible();
  await notice.getByRole("button", { name: "Later" }).click();
  await expect(notice).toHaveCount(0);
  await page.goto("/?seed&refused");
  await expect(card(page)).toBeVisible();
  await expect(notice).toHaveCount(0);
  await page.getByRole("button", { name: /Switch profile/ }).click();
  await page.getByRole("menuitem", { name: "Sign in again" }).click();
  await expect(page).toHaveURL(/settings#conta$/);
  await page.getByLabel("Password", { exact: true }).fill("a long password");
  await page.getByRole("button", { name: "Sign in again" }).click();
  await page.getByRole("button", { name: /Switch profile/ }).click();
  await expect(page.getByRole("menuitem", { name: "My account" })).toBeVisible();
  await expect(page.getByRole("menuitem", { name: "Sign in again" })).toHaveCount(0);
});

// Android ended Tutio while the email was read (R-SYNC-2): the code in hand is still good, and asking
// for another would end it.
test("a code that came by email is typed in after Tutio opens again", async ({ page }) => {
  await open(page);
  await page.goto("/settings?seed#conta");
  const have = page.getByRole("button", { name: "I already have a code" });
  await page.getByRole("button", { name: "Forgot your password?" }).click();
  await expect(have).toBeDisabled();
  await page.getByLabel("Email").fill("ana@example.com");
  await have.click();
  await expect(page.getByLabel("Code from the email")).toBeFocused();
  await page.getByRole("button", { name: "Back to sign in" }).click();
  await page.getByRole("button", { name: "Get a code by email instead" }).click();
  await have.click();
  await expect(page.getByRole("textbox", { name: /code/i })).toBeFocused();
  await page.getByRole("button", { name: "Back to sign in" }).click();
  // A new account: its password goes along with the code.
  await page.getByRole("button", { name: /Create an account/ }).click();
  await expect(have).toBeDisabled();
  await page.getByLabel("Password", { exact: true }).fill("a long password");
  await have.click();
  await page.getByRole("textbox", { name: /code/i }).fill("123456");
  await page.keyboard.press("Enter");
  await expect(page.getByText("Signed in as ana@example.com")).toBeVisible();
});

// Typed on the service's site while Settings was closed (R-TRK-1).
test("a service's code goes on waiting when Settings is opened again", async ({ page }) => {
  await open(page);
  await page.goto("/settings?seed#servicos");
  const simkl = page.locator("section#servicos li", { hasText: "SIMKL" });
  await simkl.getByRole("button", { name: "Connect" }).click();
  await expect(simkl.getByText("ABCDE")).toBeVisible();
  await library(page);
  await page.goBack();
  await expect(simkl.getByText("ABCDE")).toBeVisible();
  await expect(simkl.getByText(/^Connected as/)).toBeVisible();
});

test.describe("Add-ons", () => {
  const addon = (name: string) => ({
    transportUrl: `https://${name.toLowerCase()}.example/manifest.json`,
    enabled: true,
    manifest: { id: name, name, version: "1.0.0", types: ["movie"], resources: [], catalogs: [], behaviorHints: {} },
  });

  test("an add-on installed after a film found nothing to play is said, and one press goes back to the film", async ({ page, context }) => {
    const core = await webVersion(context);
    let list = [addon("Films")];
    core.answers.addons_list = () => list;
    core.answers.addons_access = { editable: true, mainName: "Felipe" };
    core.answers.addon_install = ({ url }: { url: string }) => {
      if (!url.includes("more")) throw "request_failed: nobody there";
      list = [addon("Films"), addon("More")];
      return list[1];
    };
    core.answers.addon_remove = () => void (list = [list[0]]);
    await watch(page);
    // No add-on here gives sources: the film's own page says so, and leads there.
    await page.getByRole("region", { name: "Nothing will play yet" }).getByRole("link", { name: "Add-ons" }).click();
    const address = page.getByLabel("Add-on address");
    const said = page.getByRole("status").filter({ hasText: "More installed." });
    await address.fill("more.example/manifest.json");
    await page.keyboard.press("Enter");
    await expect(said).toBeVisible();
    // What it said goes with the next try, and with the add-on.
    await address.fill("nobody.example/manifest.json");
    await page.keyboard.press("Enter");
    await expect(page.getByRole("alert")).toHaveText(/Couldn't connect/);
    await expect(said).toHaveCount(0);
    await address.fill("more.example/manifest.json");
    await page.keyboard.press("Enter");
    await expect(said).toBeVisible();
    await page.getByRole("button", { name: "Remove More" }).click();
    await page.getByRole("button", { name: "Press again to remove More" }).click();
    await expect(said).toHaveCount(0);
    await page.getByRole("button", { name: "Back", exact: true }).click();
    await expect(page.getByRole("heading", { name: MOVIE.name, level: 1 })).toBeVisible();
    // From anywhere else there is nothing to go back to.
    await page.getByRole("link", { name: "Add-ons", exact: true }).first().click();
    await page.getByRole("link", { name: "Library", exact: true }).first().click();
    await page.getByRole("link", { name: "Add-ons", exact: true }).first().click();
    await expect(address).toBeVisible();
    await expect(page.getByRole("button", { name: "Back", exact: true })).toHaveCount(0);
  });

  test("an add-on goes down the list and up again with the keyboard alone", async ({ page, context }) => {
    const core = await webVersion(context);
    let list = ["One", "Two", "Three"].map(addon);
    core.answers.addons_list = () => list;
    core.answers.addons_access = { editable: true, mainName: "Felipe" };
    core.answers.addons_reorder = ({ transportUrls }: { transportUrls: string[] }) =>
      void (list = transportUrls.map((u) => list.find((a) => a.transportUrl === u)!));
    await page.goto("/addons");
    await page.getByRole("button", { name: "Move One down" }).focus();
    await page.keyboard.press("Enter");
    await expect(page.getByRole("status").filter({ hasText: "One: 2 of 3" })).toHaveCount(1);
    await expect(page.getByRole("button", { name: "Move One down" })).toBeFocused();
    await page.keyboard.press("Enter");
    await expect(page.getByRole("status").filter({ hasText: "One: 3 of 3" })).toHaveCount(1);
    // It can go no further: the way up is next to it.
    await expect(page.getByRole("button", { name: "Move One up" })).toBeFocused();
    await page.keyboard.press("Enter");
    await expect(page.locator("li .name")).toHaveText([/Two/, /One/, /Three/]);
    await expect(page.getByRole("button", { name: "Move One up" })).toBeFocused();
  });
});

test.describe("in an iPhone's browser", () => {
  const { defaultBrowserType: _, ...iphone } = devices["iPhone 15"];
  test.use(iphone);

  // There the volume is the phone's buttons': a page that sets it changes nothing (R-PLAY-15).
  test("nothing offers a volume that would not change", async ({ page, context }) => {
    await page.addInitScript(() => Object.defineProperty(HTMLMediaElement.prototype, "volume", { get: () => 1, set: () => {} }));
    const core = await webVersion(context, { film: {} });
    core.answers.player_prefs_get = {};
    await page.goto("/settings#reproducao");
    await expect(page.getByText("Prefers sources dubbed in this language.")).toBeVisible();
    await page.goto("/settings#video");
    await expect(page.getByLabel("Skip buttons and arrow keys")).toBeVisible();
    await expect(page.getByLabel("Starting volume")).toHaveCount(0);
    await watch(page);
    await expect(pause(page)).toBeVisible();
    const { width, height } = page.viewportSize()!;
    const at = (y: number) => [width * 0.8, height * y] as const;
    expect(await page.evaluate(([x, y]) => document.elementFromPoint(x, y)?.className, at(0.35))).toContain("gestures");
    await page.mouse.move(...at(0.35));
    await page.mouse.down();
    await page.mouse.move(...at(0.2), { steps: 8 });
    // Now: a number shows for less than a second.
    expect(await page.getByText(/^\d+%$/).count()).toBe(0);
    await page.mouse.up();
  });
});

test.describe("the Windows app", () => {
  test.beforeEach(({ page }) => inApp(page));

  // The browser in front of the window hides nothing: only the focus tells the person is back.
  test("looks for what the account's page changed as the person comes back from it", async ({ page }) => {
    await open(page, /Clarissa/);
    const syncs = async () => (await askedOf(page, "sync_now")).length;
    const back = () => page.evaluate(() => window.dispatchEvent(new Event("focus")));
    const prompt = page.getByRole("dialog", { name: "Enter Clarissa's PIN" });
    await prompt.getByLabel("PIN").fill("0000");
    await prompt.getByRole("button", { name: "Open" }).click();
    await back();
    expect(await syncs()).toBe(0);
    await prompt.getByRole("button", { name: "My account" }).click();
    expect(await askedOf(page, "open_link")).toEqual([{ url: "https://tutio.online/en/account" }]);
    await back();
    await back();
    expect(await syncs()).toBe(2);
  });

  test("sends a new profile to the account at once", async ({ page }) => {
    await open(page);
    await page.getByRole("link", { name: "Settings" }).first().click();
    await page.getByRole("button", { name: "Add profile" }).click();
    await page.getByLabel("Name").fill("Lia");
    await page.getByRole("button", { name: "Create profile" }).click();
    await expect(page.locator("ul.profiles li", { hasText: "Lia" })).toBeVisible();
    expect(await askedOf(page, "sync_now")).toHaveLength(1);
  });
});
