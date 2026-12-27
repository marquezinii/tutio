import { devices, expect, test, type Page } from "@playwright/test";
import { androidBack, inApp, askedOf, setTo, tell } from "./app";

// What the installed apps' player does that a browser's doesn't: the phone's screen (brightness,
// staying lit), its gestures and small window, and the system's own controls over the film.

const SHOW = { id: "tt4001", type: "series", name: "Long Show", poster: "https://images.example/show.jpg" };
const videos = [1, 2, 3].map((episode) => ({
  id: `${SHOW.id}:1:${episode}`,
  title: `Part ${episode}`,
  season: 1,
  episode,
  released: "2020-01-01T00:00:00.000Z",
}));

/** Opens the series and plays its first episode. */
async function playSeries(page: Page) {
  await page.route(/^https?:\/\/(?!127\.0\.0\.1|localhost)/, (route) => {
    const url = new URL(route.request().url());
    if (url.hostname !== "v3-cinemeta.strem.io") return route.abort();
    const catalogs = [{ type: "series", id: "top", name: "Popular" }];
    if (url.pathname.endsWith("/manifest.json"))
      return route.fulfill({ json: { id: "com.linvo.cinemeta", version: "3.0.0", name: "Cinemeta", resources: ["catalog", "meta"], types: ["series"], catalogs } });
    if (url.pathname.includes("/meta/")) return route.fulfill({ json: { meta: { ...SHOW, videos } } });
    return route.fulfill({ json: { metas: [SHOW] } });
  });
  await page.goto("/?seed");
  await page.getByRole("dialog", { name: "Who's watching?" }).getByRole("button", { name: /Felipe/ }).click();
  await page.locator(`a.card[href="/detail/series/${SHOW.id}"]`).first().click();
  // Not Watch: the mock has its first series half way through the third episode.
  await page.locator("ol > li").first().locator(".ep").click();
  // These run first: the player page may still be compiling on a busy machine.
  await expect(pause(page)).toBeVisible({ timeout: 15_000 });
}

const pause = (page: Page) => page.getByRole("button", { name: "Pause", exact: true });
const play = (page: Page) => page.getByRole("button", { name: "Play", exact: true });
const nextEpisode = (page: Page) => page.getByRole("button", { name: "Next episode", exact: true });

test.describe("in the Android app", () => {
  const { defaultBrowserType: _, ...phone } = devices["Pixel 7 landscape"];
  test.use(phone);
  test.beforeEach(({ page }) => inApp(page));

  /** One finger from `from` to `to`, as a phone reports it. */
  async function drag(page: Page, from: [number, number], to: [number, number]) {
    const cdp = await page.context().newCDPSession(page);
    const at = ([x, y]: [number, number]) => ({ touchPoints: [{ x, y }] });
    await cdp.send("Input.dispatchTouchEvent", { type: "touchStart", ...at(from) });
    for (let i = 1; i <= 5; i++)
      await cdp.send("Input.dispatchTouchEvent", { type: "touchMove", ...at([from[0] + ((to[0] - from[0]) * i) / 5, from[1] + ((to[1] - from[1]) * i) / 5]) });
    await cdp.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
  }

  test("pulling the system's bars in from an edge changes neither brightness nor volume", async ({ page }) => {
    await playSeries(page);
    const { width, height } = page.viewportSize()!;
    const [left, right] = [width * 0.25, width * 0.75];
    const controls = page.locator(".ui");
    await expect(controls).not.toHaveClass(/\bvisible\b/, { timeout: 6000 });
    for (const x of [left, right]) {
      await drag(page, [x, 6], [x, 150]);
      await drag(page, [x, height - 6], [x, height - 150]);
    }
    // Nor is it a tap: the controls stay away.
    await page.waitForTimeout(400);
    await expect(controls).not.toHaveClass(/\bvisible\b/);
    expect(await setTo(page, "brightness")).toEqual([]);
    expect(await setTo(page, "volume")).toEqual([]);
    // From a little further in, both halves work.
    await drag(page, [left, 120], [left, 220]);
    await drag(page, [right, 120], [right, 220]);
    expect((await setTo(page, "brightness")).length).toBeGreaterThan(0);
    expect((await setTo(page, "volume")).length).toBeGreaterThan(0);
  });

  test("the brightness set by hand stays for the next episode, and goes with the player", async ({ page }) => {
    await playSeries(page);
    const { width } = page.viewportSize()!;
    await drag(page, [width * 0.25, 120], [width * 0.25, 220]);
    const dimmed = await setTo(page, "brightness");
    expect(dimmed.length).toBeGreaterThan(0);
    await page.touchscreen.tap(width / 2, 60);
    await nextEpisode(page).tap();
    await expect(page).toHaveURL(/v=tt4001%3A1%3A2/);
    await expect(pause(page)).toBeVisible();
    // The app goes back to the system's brightness as it leaves full screen (PlayerPlugin.kt).
    expect(await setTo(page, "brightness")).toEqual(dimmed);
    expect(await setTo(page, "fullscreen")).toEqual(["yes", "yes"]);
    await page.getByRole("button", { name: "Back", exact: true }).tap();
    await expect(page).toHaveURL(/\/detail\//);
    expect(await setTo(page, "fullscreen")).toEqual(["yes", "yes", "no"]);
  });

  test("the screen is held while a source is looked for, and let go once one opened", async ({ page }) => {
    await playSeries(page);
    expect(await setTo(page, "keep-awake")).toEqual(["yes", "no"]);
    await nextEpisode(page).tap();
    await expect(page).toHaveURL(/v=tt4001%3A1%3A2/);
    await expect.poll(() => setTo(page, "keep-awake")).toEqual(["yes", "no", "yes", "no"]);
    // Left while it was still looking: nobody else would let go of it.
    await page.evaluate(() => (window as unknown as { tutioMock: { dead(): void } }).tutioMock.dead());
    await nextEpisode(page).tap();
    await expect.poll(async () => (await setTo(page, "keep-awake")).length).toBe(5);
    await page.goBack();
    await expect.poll(async () => (await setTo(page, "keep-awake")).at(-1)).toBe("no");
  });

  test("the audio and subtitles are a sheet of the screen's height, and everything in it is in reach", async ({ page }) => {
    await playSeries(page);
    await page.getByRole("button", { name: "Audio & subtitles" }).tap();
    const sheet = page.getByRole("dialog", { name: "Audio & subtitles" });
    const menu = sheet.getByRole("menu", { name: "Audio & subtitles" });
    const last = menu.getByRole("menuitemradio", { name: "Night" });
    for (const size of [page.viewportSize()!, { width: 360, height: 740 }]) {
      await page.setViewportSize(size);
      const box = (await sheet.boundingBox())!;
      expect([box.y, box.height, box.x + box.width]).toEqual([0, size.height, size.width]);
      // Each column goes down by itself: the other one, and the page, stay.
      await last.scrollIntoViewIfNeeded();
      await expect(last).toBeInViewport({ ratio: 1 });
      await expect(menu.getByRole("menuitemradio", { name: "Off" })).toBeInViewport({ ratio: 1 });
      const later = menu.getByRole("menuitem", { name: "Show subtitles later" });
      await later.tap();
      await expect(menu.getByText("+0.1 s")).toBeVisible();
      const reset = menu.getByRole("menuitem", { name: "Reset" });
      // The four on one line, all inside the screen.
      expect((await reset.boundingBox())!.y).toBe((await later.boundingBox())!.y);
      await expect(reset).toBeInViewport({ ratio: 1 });
      await reset.tap();
      await expect(menu.getByText("0.0 s")).toBeVisible();
    }
    // A keyboard, or a remote: the arrows go from one column to the other, not through the film.
    await menu.getByRole("menuitemradio", { name: "Original" }).focus();
    await page.keyboard.press("ArrowRight");
    await expect(menu.getByRole("menuitemradio", { name: "Portuguese" }).last()).toBeFocused();
    await page.keyboard.press("ArrowLeft");
    await expect(menu.getByRole("menuitemradio", { name: /^English/ }).first()).toBeFocused();
    await androidBack(page);
    await expect(sheet).toHaveCount(0);
    await expect(pause(page)).toBeVisible();
  });

  test("the small window's buttons and the system get their names", async ({ page }) => {
    await playSeries(page);
    expect(await setTo(page, "pip-labels")).toEqual([JSON.stringify({ play: "Play", pause: "Pause", back: "Back 10 seconds", forward: "Forward 10 seconds", step: 10 })]);
    expect((await setTo(page, "now-playing")).at(-1)).toBe(JSON.stringify({ title: "S1 E1 · Part 1", show: "Long Show" }));
  });
});

test.describe("in the Windows app", () => {
  test.beforeEach(({ page }) => inApp(page));

  const panel = async (page: Page) => (await askedOf(page, "media_controls")).at(-1)?.now;

  test("Windows' media panel shows the episode and works on it", async ({ page }) => {
    await playSeries(page);
    const episode = { title: "S1 E1 · Part 1", show: "Long Show", poster: SHOW.poster, next: true, paused: false };
    await expect.poll(() => panel(page)).toEqual(episode);
    await tell(page, "media-control", "pause");
    await expect(play(page)).toBeVisible();
    await expect.poll(() => panel(page)).toEqual({ ...episode, paused: true });
    // Pressed twice (or late), it doesn't start the film again.
    await tell(page, "media-control", "pause");
    await expect(play(page)).toBeVisible();
    await tell(page, "media-control", "play");
    await expect(pause(page)).toBeVisible();
    await tell(page, "media-control", "nexttrack");
    await expect(page).toHaveURL(/v=tt4001%3A1%3A2/);
    await expect.poll(() => panel(page)).toEqual({ ...episode, title: "S1 E2 · Part 2" });
    // Nothing stays once the player is left.
    await page.keyboard.press("Escape");
    await expect(page).toHaveURL(/\/detail\//);
    await expect.poll(() => panel(page)).toBeNull();
  });

  test("turning the volume up brings back the sound of a muted film, turning it down doesn't", async ({ page }) => {
    await playSeries(page);
    const speaker = page.locator(".vol button");
    const mutes = async () => (await askedOf(page, "player_command")).filter((a) => (a.args as string[]).join(" ") === "cycle mute").length;
    await page.keyboard.press("m");
    await expect(speaker).toHaveAccessibleName("Unmute");
    await page.keyboard.press("ArrowDown");
    await expect(speaker).toHaveAccessibleName("Unmute");
    await expect(page.locator(".hint")).toHaveText("95%");
    expect(await mutes()).toBe(1);
    // Notches that come faster than the player answers don't mute it again.
    await page.mouse.move(600, 300);
    for (let i = 0; i < 3; i++) await page.mouse.wheel(0, -100);
    await expect(speaker).toHaveAccessibleName("Mute");
    await expect(page.locator(".hint")).toHaveText("110%");
    expect(await mutes()).toBe(2);
  });

  test("in full screen too, Esc calls off the next episode", async ({ page }) => {
    await page.clock.install();
    await playSeries(page);
    await page.keyboard.press("f");
    await expect(page.getByRole("button", { name: "Exit full screen" })).toBeVisible();
    await page.keyboard.press("9");
    for (let i = 0; i < 5; i++) await page.keyboard.press("Shift+ArrowRight");
    const card = page.getByRole("dialog", { name: "Next episode" });
    await expect(card).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(card).toHaveCount(0);
    await page.clock.runFor(10_000);
    await expect(page).toHaveURL(/\/player$/);
  });

  test("with no source that works, the media keys are another app's again", async ({ page }) => {
    await playSeries(page);
    // Each source drops in its turn.
    await expect(async () => {
      await page.evaluate(() => (window as unknown as { tutioMock: { fail(): void } }).tutioMock.fail());
      await expect(page.getByRole("alert")).toBeVisible({ timeout: 300 });
    }).toPass();
    await expect.poll(() => panel(page)).toBeNull();
  });

  // The connection dropped: the file is the same, and so is what its subtitles were out by.
  test("a film opened again after a drop keeps its sync, another source starts in sync", async ({ page }) => {
    await page.clock.install();
    await playSeries(page);
    await page.clock.runFor(125_000);
    for (const key of ["x", "x", "x"]) await page.keyboard.press(key);
    const drop = async (says: string) => {
      await page.evaluate(() => (window as unknown as { tutioMock: { fail(): void } }).tutioMock.fail());
      await expect(page.getByRole("status").filter({ hasText: says })).toBeVisible();
      await page.clock.runFor(3000);
      await expect(pause(page)).toBeVisible();
      return Number((await setTo(page, "sub-delay")).at(-1));
    };
    expect(await drop("Going back to where it stopped")).toBeCloseTo(0.3);
    expect(await drop("Trying another")).toBe(0);
  });
});
