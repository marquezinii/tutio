import { devices, expect, test, type Page } from "@playwright/test";
import { EPISODES, FILMS, MOVIE, pause, playSeries, position, saved, series, source, toCredits, upNext, watch, webVersion, type Core } from "./web";

// The player screen in the web version (e2e/web.ts), on films a real `<video>` plays.

const nextButton = (page: Page) => page.getByRole("button", { name: "Next episode", exact: true });
const places = (core: Core) => saved(core).map((p) => [p.videoId, Math.round(p.positionSecs)]);

test.describe("the next episode", () => {
  test("one that isn't out yet is not offered, looked for or started", async ({ page, context }) => {
    const core = await webVersion(context, EPISODES);
    const show = series([
      { season: 1, episode: 1, released: "2020-01-01T00:00:00.000Z" },
      { season: 1, episode: 2, released: "2099-01-01T00:00:00.000Z" },
    ]);
    await playSeries(page, core, show);
    await page.keyboard.press("6");
    await expect.poll(() => position(page)).toBeGreaterThan(48.5);
    await expect(nextButton(page)).toHaveCount(0);
    expect(core.asked.some((a) => a.cmd === "prefetch_sources")).toBe(false);
    await toCredits(page);
    await page.keyboard.press("ArrowRight");
    // The end leaves the player; "Continue watching" keeps the series, waiting for that episode.
    await expect(page).toHaveURL(/\/detail\//);
    expect(places(core)).toContainEqual(["tt5000:1:2", 0]);
  });

  test("asked for in the credits, it holds the series in Continue watching even if it never opens", async ({ page, context }) => {
    const core = await webVersion(context, { "tt5000:1:1": { secs: 80 } });
    await playSeries(page, core);
    await toCredits(page);
    await nextButton(page).click();
    await expect(page.getByRole("alert")).toBeVisible();
    const last = places(core);
    expect(last.at(-1)).toEqual(["tt5000:1:2", 0]);
    expect(last.at(-2)?.[0]).toBe("tt5000:1:1");
  });

  test("so does one picked from the episodes, at the place it was left", async ({ page, context }) => {
    const core = await webVersion(context, { "tt5000:1:1": { secs: 80 } });
    const begun = { videoId: "tt5000:1:3", metaId: "tt5000", metaType: "series", name: "Long Show", positionSecs: 30, durationSecs: 80, updatedAt: 5, stream: null };
    core.answers.progress_get = ({ videoId }: { videoId: string }) => (videoId === begun.videoId ? begun : null);
    await playSeries(page, core);
    await toCredits(page);
    await page.getByRole("button", { name: "Episodes", exact: true }).click();
    await page.getByRole("dialog", { name: "Episodes" }).getByRole("button", { name: /Part 3/ }).click();
    await expect(page.getByRole("alert")).toBeVisible();
    expect(places(core).at(-1)).toEqual(["tt5000:1:3", 30]);
  });

  test("one already finished doesn't come back to Continue watching", async ({ page, context }) => {
    const core = await webVersion(context, { "tt5000:1:1": { secs: 80 } });
    core.answers.progress_get = ({ videoId }: { videoId: string }) =>
      videoId === "tt5000:1:2" ? { videoId, metaId: "tt5000", metaType: "series", name: "Long Show", positionSecs: 79, durationSecs: 80, updatedAt: 5, stream: null } : null;
    await playSeries(page, core);
    await toCredits(page);
    await nextButton(page).click();
    await expect(page.getByRole("alert")).toBeVisible();
    expect(new Set(places(core).map(([id]) => id))).toEqual(new Set(["tt5000:1:1"]));
  });

  test("it stays in full screen", async ({ page, context }) => {
    const core = await webVersion(context, EPISODES);
    await playSeries(page, core);
    await page.getByRole("button", { name: "Full screen", exact: true }).click();
    const leave = page.getByRole("button", { name: "Exit full screen" });
    await expect(leave).toBeVisible();
    await nextButton(page).click();
    await expect(page).toHaveURL(/v=tt5000%3A1%3A2/);
    await expect(pause(page)).toBeVisible();
    await expect(leave).toBeVisible();
    await leave.click();
    await expect.poll(() => page.evaluate(() => document.fullscreenElement)).toBeNull();
  });
});

// Some add-ons (anime) number no seasons.
test("an episode of a series without seasons is called by its number alone", async ({ page, context }) => {
  const core = await webVersion(context, EPISODES);
  await playSeries(page, core, series([1, 2].map((n) => ({ season: null, episode: n, released: "2020-01-01T00:00:00.000Z" }))));
  await expect(page.getByRole("heading", { name: "Long Show" }).locator("..")).toContainText("Episode 1");
  await page.mouse.move(400, 300);
  await expect(nextButton(page)).toHaveAttribute("title", "Watch episode 2");
  await toCredits(page);
  await page.keyboard.press("ArrowRight");
  await expect(upNext(page)).toContainText("Episode 2");
  await expect(page.getByText(/S0/)).toHaveCount(0);
});

test.describe("before the first picture", () => {
  test("a click on the loading film doesn't pause it", async ({ page, context }) => {
    let answer = () => {};
    await webVersion(context, { "slow.wav": { after: new Promise<void>((r) => (answer = r)) } });
    await watch(page);
    await expect(page.getByRole("status").filter({ hasText: /Loading|Preparing/ })).toBeVisible();
    await page.waitForTimeout(500);
    await page.mouse.click(400, 300);
    answer();
    await expect(pause(page)).toBeVisible({ timeout: 8000 });
    await expect.poll(() => position(page)).toBeGreaterThan(0.3);
  });
});

test.describe("where the film was left", () => {
  const left = (positionSecs: number) => ({
    videoId: MOVIE.id,
    metaId: MOVIE.id,
    metaType: "movie",
    name: MOVIE.name,
    positionSecs,
    durationSecs: 600,
    updatedAt: 5,
    stream: JSON.stringify(source("whole.wav").stream),
  });

  test("a source that only plays from the start doesn't write over it", async ({ page, context }) => {
    const core = await webVersion(context, { "whole.wav": { whole: true } });
    core.answers.setting_get = ({ key }: { key: string }) => ({ language: "en", welcome_done: "1", player: '{"sourceMode":"manual"}' })[key] ?? null;
    core.answers.continue_watching = [left(300)];
    core.answers.progress_get = left(300);
    await page.goto("/");
    await page.getByRole("link", { name: /Long Film/ }).first().click();
    await expect(pause(page)).toBeVisible();
    await expect.poll(() => position(page)).toBeGreaterThan(1);
    expect(await position(page)).toBeLessThan(30);
    await page.keyboard.press("k");
    await expect(page.getByRole("button", { name: "Play", exact: true })).toBeVisible();
    await page.getByRole("button", { name: "Back", exact: true }).click();
    await expect(page).toHaveURL(/\/$/);
    expect(places(core)).toEqual([]);
  });

  test("a source that starts there goes on saving", async ({ page, context }) => {
    const core = await webVersion(context, { "whole.wav": {} });
    core.answers.progress_get = left(300);
    core.answers.continue_watching = [left(300)];
    await page.goto("/");
    await page.getByRole("link", { name: /Long Film/ }).first().click();
    await expect(pause(page)).toBeVisible();
    await expect.poll(() => position(page)).toBeGreaterThan(301);
    await page.keyboard.press("k");
    await expect.poll(() => places(core).at(-1)?.[1]).toBeGreaterThanOrEqual(301);
  });

  test("leaving the player saves it and sends it to the other devices", async ({ page, context }) => {
    const core = await webVersion(context, { "a.wav": {} });
    await watch(page);
    await expect(pause(page)).toBeVisible();
    await expect.poll(() => position(page)).toBeGreaterThan(2);
    const from = core.asked.length;
    await page.getByRole("button", { name: "Back", exact: true }).click();
    await expect.poll(() => core.asked.slice(from).map((a) => a.cmd).filter((c) => /^(progress_save|sync)/.test(c))).toEqual(["progress_save", "sync_background"]);
    // For whoever was watching, even if somebody else is by the time it gets there.
    expect(core.asked.findLast((a) => a.cmd === "progress_save")!.args.profile).toBe("a");
  });

  // The browser ends the worker with the tab, whatever it was still asked.
  test("closing the tab does too", async ({ page, context }) => {
    const core = await webVersion(context, { "a.wav": {} });
    await watch(page);
    await expect(pause(page)).toBeVisible();
    await expect.poll(() => position(page)).toBeGreaterThan(2);
    const from = core.asked.length;
    await page.close({ runBeforeUnload: true });
    await expect.poll(() => core.asked.slice(from).map((a) => a.cmd)).toEqual(["progress_save", "sync_now"]);
    expect(saved(core).at(-1)!.positionSecs).toBeGreaterThan(1.5);
  });
});

test("the player's address with nothing to play isn't a page Back comes to", async ({ page, context }) => {
  await webVersion(context);
  await page.goto("/discover");
  await expect(page.getByRole("link", { name: "Settings" }).first()).toBeVisible();
  await page.goto("/player?v=tt4000");
  await expect(page).toHaveURL(/\/$/);
  await page.goBack();
  await expect(page).toHaveURL(/\/discover$/);
});

test("a film with a sound mode on has its length from the first one", async ({ page, context }) => {
  const core = await webVersion(context, { "a.wav": { cors: true } });
  core.answers.setting_get = ({ key }: { key: string }) => ({ language: "en", welcome_done: "1", player: '{"soundMode":"night"}' })[key] ?? null;
  await watch(page);
  await expect(pause(page)).toBeVisible();
  await expect(page.getByRole("slider", { name: "Position" })).toHaveAttribute("aria-valuemax", "600");
  await expect.poll(() => places(core).length).toBeGreaterThan(0);
});

test("a source that breaks while a sound mode is being put on gives way at once", async ({ page, context }) => {
  const core = await webVersion(context, { "a.wav": { cors: true, body: "not a film", type: "audio/wav" }, "b.wav": { cors: true } });
  core.answers.setting_get = ({ key }: { key: string }) => ({ language: "en", welcome_done: "1", player: '{"soundMode":"night"}' })[key] ?? null;
  await watch(page);
  await expect(pause(page)).toBeVisible({ timeout: 10_000 });
  expect(await page.evaluate(() => document.querySelector("video")!.src)).toBe(`${FILMS}/b.wav`);
});

test("in picture-in-picture the tab keeps its controls", async ({ page, context }) => {
  await webVersion(context, { "a.wav": {} });
  await watch(page);
  await expect(pause(page)).toBeVisible();
  await page.evaluate(() => document.querySelector("video")!.dispatchEvent(new Event("enterpictureinpicture")));
  await page.mouse.move(410, 310);
  await page.waitForTimeout(300);
  await expect(pause(page)).toBeVisible();
  await page.getByRole("button", { name: "Back", exact: true }).click();
  await expect(page).toHaveURL(/\/detail\//);
});

test("the speeds are not covered by the button that skips the intro", async ({ page, context }) => {
  const core = await webVersion(context, { "a.wav": {} });
  core.answers.skip_segments = [{ kind: "intro", start: 0, end: 500 }];
  await watch(page);
  const skip = page.getByRole("button", { name: "Skip intro" });
  await expect(skip).toBeVisible();
  await page.getByRole("button", { name: "Speed", exact: true }).click();
  await expect(page.getByRole("menu", { name: "Speed" })).toBeVisible();
  await expect(skip).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(skip).toBeVisible();
});

test.describe("on a phone", () => {
  const { defaultBrowserType: _, ...phone } = devices["Pixel 7 landscape"];
  test.use(phone);

  const bar = (page: Page) => page.locator(".ui");
  const shown = /\bvisible\b/;
  /** A tap on the picture brings the controls. */
  async function open(page: Page) {
    await watch(page);
    const back = page.getByRole("button", { name: "Forward 10 seconds" });
    await expect(back).toBeVisible();
    await expect(bar(page)).not.toHaveClass(shown, { timeout: 6000 });
    await page.touchscreen.tap(200, 150);
    await expect(bar(page)).toHaveClass(shown);
  }

  test("the controls go away again after pausing and playing", async ({ page, context }) => {
    await webVersion(context, { "a.wav": {} });
    await open(page);
    await pause(page).tap();
    await page.waitForTimeout(3000);
    await expect(bar(page)).toHaveClass(shown);
    await page.getByRole("button", { name: "Play", exact: true }).tap();
    await expect(bar(page)).toHaveClass(shown);
    await expect(bar(page)).not.toHaveClass(shown, { timeout: 5000 });
  });

  test("and after a menu", async ({ page, context }) => {
    await webVersion(context, { "a.wav": {} });
    await open(page);
    await page.getByRole("button", { name: "Speed", exact: true }).tap();
    await page.waitForTimeout(3000);
    await page.getByRole("menuitemradio", { name: "1.25×" }).tap();
    await expect(bar(page)).toHaveClass(shown);
    await expect(bar(page)).not.toHaveClass(shown, { timeout: 5000 });
  });

  test("they stay while they are used", async ({ page, context }) => {
    await webVersion(context, { "a.wav": {} });
    await open(page);
    for (let i = 0; i < 4; i++) {
      await page.getByRole("button", { name: "Forward 10 seconds" }).tap();
      await page.waitForTimeout(1000);
      await expect(bar(page)).toHaveClass(shown);
    }
    // A finger resting on the timeline.
    const line = (await page.getByRole("slider", { name: "Position" }).boundingBox())!;
    const cdp = await context.newCDPSession(page);
    const at = (x: number) => [{ x: line.x + x, y: line.y + line.height / 2 }];
    await cdp.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: at(100) });
    await cdp.send("Input.dispatchTouchEvent", { type: "touchMove", touchPoints: at(180) });
    await page.waitForTimeout(3500);
    await expect(bar(page)).toHaveClass(shown);
    await cdp.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
    await expect(bar(page)).toHaveClass(shown);
    await expect(bar(page)).not.toHaveClass(shown, { timeout: 5000 });
  });

  // An iPhone starts a film without sound when the page wasn't touched lately, and has no volume
  // or mute among the player's touch controls.
  test("a film the browser started muted has a button to turn the sound on", async ({ page, context }) => {
    await webVersion(context, { "a.wav": {} });
    await page.addInitScript(() => {
      const play = HTMLMediaElement.prototype.play;
      HTMLMediaElement.prototype.play = function () {
        return this.muted ? play.call(this) : Promise.reject(new DOMException("no sound yet", "NotAllowedError"));
      };
    });
    await watch(page);
    const unmute = page.getByRole("button", { name: "Unmute" });
    await expect(unmute).toBeVisible();
    // In sight with the controls gone, too.
    await expect(bar(page)).not.toHaveClass(shown, { timeout: 6000 });
    await unmute.tap();
    await expect(unmute).toHaveCount(0);
    expect(await page.evaluate(() => document.querySelector("video")!.muted)).toBe(false);
    await expect(bar(page)).not.toHaveClass(shown);
  });
});

test("a title found by another id is the one in the library, with its marks and sources", async ({ page, context }) => {
  const core = await webVersion(context, { "tt4000": {} });
  // Opened by TMDB's id; the add-on's answer goes by IMDb's, and so does all that is kept of it.
  core.answers.library_list = [{ metaId: MOVIE.id, metaType: "movie", name: MOVIE.name, poster: null, addedAt: 1 }];
  core.answers.watched_for = ({ metaId }: { metaId: string }) => (metaId === MOVIE.id ? [MOVIE.id] : []);
  await page.goto("/detail/movie/tmdb:7");
  await expect(page.getByRole("heading", { name: MOVIE.name, level: 1 })).toBeVisible();
  await expect(page.getByRole("button", { name: "In library" })).toBeVisible();
  await expect(page.getByRole("button", { name: "Seen", exact: true })).toHaveAttribute("aria-pressed", "true");
});

test("watch together validates the video, pauses for a countdown and catches up late", async ({ page, context }) => {
  await webVersion(context, { film: { secs: 300 } });
  await watch(page);
  const button = page.getByRole("button", { name: "Watch together" });
  await button.click();
  const panel = page.getByRole("dialog", { name: "Watch together" });
  await panel.getByRole("button", { name: "Start here in 1 minute" }).click();
  const code = panel.getByLabel("Session code");
  await expect(code).toHaveValue(/^TUTIO1\/tt4000\/\d+\/\d+$/);
  await expect(panel.getByText(/Starting in/)).toBeVisible();
  await expect.poll(() => page.evaluate(() => document.querySelector("video")!.paused)).toBe(true);
  await panel.getByRole("button", { name: "Cancel" }).click();
  await button.click();
  const start = Math.floor(Date.now() / 1000) - 42;
  await code.fill("TUTIO1/tt4001/0/" + start);
  await panel.getByRole("button", { name: "Join or resync" }).click();
  await expect(panel.getByText(/Check the code/)).toBeVisible();
  await code.fill("TUTIO1/tt4000/0/" + start);
  await panel.getByRole("button", { name: "Join or resync" }).click();
  await expect(panel).toHaveCount(0);
  await expect.poll(() => position(page)).toBeGreaterThan(41);
  await expect.poll(() => page.evaluate(() => document.querySelector("video")!.paused)).toBe(false);
});
