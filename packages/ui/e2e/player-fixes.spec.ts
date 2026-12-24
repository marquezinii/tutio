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

// The app's stand-in player (mockPlayer.ts): timers, tracks and positions can be driven exactly,
// without a codec or a real network. This is the same page as the web player's, not the real Media3.
type MockPlayer = {
  stall: () => void;
  resume: () => void;
  tracks: () => void;
  snapshot: () => { prepare: number; time: number; resumes: (number | null)[] };
};

async function mockFilm(page: Page) {
  await page.clock.install({ time: new Date("2026-12-23T12:00:00Z") });
  await page.route(/^https?:\/\/(?!127\.0\.0\.1|localhost)/, (route) => {
    const url = new URL(route.request().url());
    if (url.hostname !== "v3-cinemeta.strem.io") return route.abort();
    const path = decodeURIComponent(url.pathname);
    if (path.endsWith("/manifest.json")) {
      return route.fulfill({
        json: {
          id: "com.linvo.cinemeta", version: "3.0.0", name: "Cinemeta",
          resources: ["catalog", "meta"], types: ["movie", "series"], idPrefixes: ["tt"],
          catalogs: [
            { type: "movie", id: "top", name: "Popular", extra: [{ name: "search" }] },
            { type: "series", id: "top", name: "Popular", extra: [{ name: "search" }] },
          ],
        },
      });
    }
    const movie = { id: "tt4000", type: "movie", name: "Mock Film", releaseInfo: "2026", genres: [], cast: [], director: [], videos: [], trailerStreams: [] };
    const show = { ...movie, id: "tt4001", type: "series", name: "Mock Show" };
    if (path.includes("/catalog/")) return route.fulfill({ json: { metas: [movie, show] } });
    return route.fulfill({ json: { meta: movie } });
  });
  await page.goto("/?seed");
  await page.getByRole("dialog", { name: "Who's watching?" }).getByRole("button", { name: /Felipe/ }).click();
  await page.locator('a.card[href="/detail/movie/tt4000"]').first().click();
  await page.getByRole("button", { name: "Watch", exact: true }).click();
  await expect(page.getByRole("button", { name: "Pause", exact: true })).toBeVisible();
}

const mockSnapshot = (page: Page) => page.evaluate(() => (window as unknown as { tutioMock: MockPlayer }).tutioMock.snapshot());
const mockStall = (page: Page) => page.evaluate(() => (window as unknown as { tutioMock: MockPlayer }).tutioMock.stall());
const mockTracks = (page: Page) => page.evaluate(() => (window as unknown as { tutioMock: MockPlayer }).tutioMock.tracks());

test("a stalled source gives way at 30 seconds, not 29.9, and resumes at the last good position", async ({ page }) => {
  await mockFilm(page);
  await page.clock.runFor(6000);
  const before = await mockSnapshot(page);
  await mockStall(page);
  const frozen = await mockSnapshot(page);
  await page.clock.runFor(29_900);
  expect((await mockSnapshot(page)).prepare).toBe(before.prepare);
  await page.clock.runFor(200);
  await expect(page.getByText("Preview · 720p")).toBeVisible();
  const after = await mockSnapshot(page);
  expect(after.prepare).toBe(before.prepare + 1);
  expect(after.resumes.at(-1)).toBe(frozen.time);
  expect(after.time).toBeGreaterThanOrEqual(frozen.time);
});

test("a paused film never falls back when its source is buffering", async ({ page }) => {
  await mockFilm(page);
  await page.clock.runFor(6000);
  await page.getByRole("button", { name: "Pause", exact: true }).click();
  const before = await mockSnapshot(page);
  await mockStall(page);
  await page.clock.runFor(60_000);
  expect((await mockSnapshot(page)).prepare).toBe(before.prepare);
  await expect(page.getByRole("button", { name: "Play", exact: true })).toBeVisible();
});

test("manual English survives late tracks, and the next source keeps it without resetting time", async ({ page }) => {
  await mockFilm(page);
  await page.clock.runFor(6000);
  await page.getByRole("button", { name: "Audio & subtitles" }).click();
  const audio = page.getByRole("group", { name: "Audio", exact: true });
  await audio.getByRole("menuitemradio", { name: /Brazilian Portuguese/ }).click();
  await page.getByRole("button", { name: "Audio & subtitles" }).click();
  await audio.getByRole("menuitemradio", { name: /^English/ }).click();
  await mockTracks(page);
  const before = await mockSnapshot(page);
  await page.getByRole("button", { name: "Audio & subtitles" }).click();
  await expect(audio.getByRole("menuitemradio", { name: /^English/ })).toHaveAttribute("aria-checked", "true");
  await page.keyboard.press("Escape");
  await mockStall(page);
  const frozen = await mockSnapshot(page);
  await page.clock.runFor(30_100);
  await expect(page.getByText("Preview · 720p")).toBeVisible();
  await mockTracks(page);
  await page.getByRole("button", { name: "Audio & subtitles" }).click();
  await expect(audio.getByRole("menuitemradio", { name: /^English/ })).toHaveAttribute("aria-checked", "true");
  const after = await mockSnapshot(page);
  expect(after.prepare).toBe(before.prepare + 1);
  expect(after.resumes.at(-1)).toBe(frozen.time);
  expect(after.time).toBeGreaterThanOrEqual(frozen.time);
});

test("subtitle delay doesn't accumulate when tracks arrive or the value is changed again", async ({ page }) => {
  await mockFilm(page);
  await page.getByRole("button", { name: "Audio & subtitles" }).click();
  const later = page.getByRole("menuitem", { name: "Show subtitles later" });
  const delay = page.locator(".sync").filter({ has: page.getByText("Subtitle timing") }).locator(".delay");
  await later.click();
  await later.click();
  await expect(delay).toHaveText("+0.2 s");
  await mockTracks(page);
  await later.click();
  await expect(delay).toHaveText("+0.3 s");
  await expect(delay).not.toHaveText("+0.7 s");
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
