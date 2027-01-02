import { devices, expect, test, type Page } from "@playwright/test";
import { drop, EPISODES, FILMS, MOVIE, pause, playSeries, position, saved, series, source, toCredits, upNext, watch, webVersion, type Core } from "./web";

// The player screen in the web version (e2e/web.ts), on films a real `<video>` plays.

const nextButton = (page: Page) => page.getByRole("button", { name: "Next episode", exact: true });
const places = (core: Core) => saved(core).map((p) => [p.videoId, Math.round(p.positionSecs)]);
/** What was saved since the next episode was last queued, if it is not still the one that waits: this
 * episode saved again, still finished, is fine (the core keeps the date such a row already has, so
 * the next one stays the title's latest). */
const overTheNext = (core: Core, finished: number) => {
  const rows = places(core);
  const queued = rows.findLastIndex(([id, secs]) => id === "tt5000:1:2" && secs === 0);
  return queued < 0 ? "never queued" : rows.slice(queued + 1).filter(([id, secs]) => id !== "tt5000:1:1" || Number(secs) < finished);
};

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
    expect(core.asked.some((a) => a.cmd === "prefetch_sources" && a.args.id === "tt5000:1:2")).toBe(false);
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

  // An episode long enough for its credits to go on for a while: nothing ends by itself here.
  const LONG = { "tt5000:1:1": { secs: 600 } };
  const seekTo = (page: Page, secs: number) => page.evaluate((s) => (document.querySelector("video")!.currentTime = s), secs);

  // Closing the app or the tab during the credits runs nothing that could queue it later.
  test("it waits in Continue watching as soon as the credits start, closed there or not", async ({ page, context }) => {
    const core = await webVersion(context, LONG);
    await playSeries(page, core);
    await seekTo(page, 560);
    await expect.poll(() => places(core).some(([id]) => id === "tt5000:1:2")).toBe(true);
    const from = core.asked.length;
    await page.close({ runBeforeUnload: true });
    await expect.poll(() => core.asked.slice(from).some((a) => a.cmd === "sync_now")).toBe(true);
    expect(overTheNext(core, 0.92 * 600)).toEqual([]);
  });

  test("left paused in the credits, it isn't queued again over what another device watched since", async ({ page, context }) => {
    const core = await webVersion(context, LONG);
    await playSeries(page, core);
    await seekTo(page, 560);
    await expect.poll(() => places(core).at(-1)).toEqual(["tt5000:1:2", 0]);
    await page.keyboard.press("k");
    await expect(page.getByRole("button", { name: "Play", exact: true })).toBeVisible();
    await page.waitForTimeout(300);
    const from = core.asked.length;
    await page.getByRole("button", { name: "Back", exact: true }).click();
    await expect.poll(() => core.asked.slice(from).some((a) => a.cmd === "sync_background")).toBe(true);
    await page.waitForTimeout(500);
    expect(core.asked.slice(from).filter((a) => a.cmd === "progress_save")).toEqual([]);
  });

  test("gone back from the credits and into them again, it is queued again", async ({ page, context }) => {
    const core = await webVersion(context, LONG);
    await playSeries(page, core);
    await seekTo(page, 560);
    await expect.poll(() => places(core).at(-1)).toEqual(["tt5000:1:2", 0]);
    await seekTo(page, 300);
    // The pause saves this episode under the credits: it is the title's latest again.
    await page.keyboard.press("k");
    await expect.poll(() => places(core).at(-1)).toEqual(["tt5000:1:1", 300]);
    await page.keyboard.press("k");
    await expect(pause(page)).toBeVisible();
    await seekTo(page, 565);
    await expect.poll(() => places(core).at(-1)).toEqual(["tt5000:1:2", 0]);
  });

  test("the card at the end is announced, and Esc calls it off without leaving the film", async ({ page, context }) => {
    const core = await webVersion(context, EPISODES);
    await playSeries(page, core);
    await toCredits(page);
    const told = page.getByRole("status").filter({ hasText: "Next episode: S1 E2 Part 2." });
    await expect(told).toHaveCount(0);
    await page.keyboard.press("ArrowRight");
    await expect(upNext(page)).toBeVisible();
    await expect(told).toHaveCount(1);
    await page.keyboard.press("Escape");
    await expect(upNext(page)).toHaveCount(0);
    await expect(page).toHaveURL(/\/player/);
    await page.keyboard.press("Escape");
    await expect(page).toHaveURL(/\/detail\//);
    await expect.poll(() => overTheNext(core, 0.92 * 80)).toEqual([]);
  });

  test("rewound from the Up next card, finished again and cancelled, it still waits", async ({ page, context }) => {
    const core = await webVersion(context, EPISODES);
    await playSeries(page, core);
    await toCredits(page);
    await page.keyboard.press("ArrowRight");
    await expect(upNext(page)).toBeVisible();
    await page.keyboard.press("5");
    await expect(upNext(page)).toHaveCount(0);
    await expect(pause(page)).toBeVisible();
    await toCredits(page);
    await page.keyboard.press("ArrowRight");
    await expect(upNext(page)).toBeVisible();
    await upNext(page).getByRole("button", { name: "Stop here" }).click();
    await expect(page).toHaveURL(/\/detail\//);
    await expect.poll(() => overTheNext(core, 0.92 * 80)).toEqual([]);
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

  test("the end waits for the open list of episodes: closed, the card comes; one picked there plays", async ({ page, context }) => {
    const core = await webVersion(context, EPISODES);
    const list = page.getByRole("dialog", { name: "Episodes" });
    const endBehindTheList = async () => {
      await toCredits(page);
      await page.getByRole("button", { name: "Episodes", exact: true }).click();
      await seekTo(page, 79.9);
      await expect.poll(() => page.evaluate(() => document.querySelector("video")!.ended)).toBe(true);
      await page.waitForTimeout(500);
      await expect(list).toBeVisible();
      await expect(upNext(page)).toHaveCount(0);
    };
    await playSeries(page, core);
    await endBehindTheList();
    await list.getByRole("button", { name: "Close" }).click();
    await expect(upNext(page)).toBeVisible();
    await page.keyboard.press("5");
    await expect(upNext(page)).toHaveCount(0);
    await endBehindTheList();
    await list.getByRole("button", { name: /Part 3/ }).click();
    await expect(page).toHaveURL(/v=tt5000%3A1%3A3/);
    await expect(pause(page)).toBeVisible();
    expect(places(core).at(-1)).toEqual(["tt5000:1:3", 0]);
  });

  test("one already finished doesn't come back to Continue watching: the one after it goes there", async ({ page, context }) => {
    const core = await webVersion(context, { "tt5000:1:1": { secs: 80 } });
    core.answers.progress_get = ({ videoId }: { videoId: string }) =>
      videoId === "tt5000:1:2" ? { videoId, metaId: "tt5000", metaType: "series", name: "Long Show", positionSecs: 79, durationSecs: 80, updatedAt: 5, stream: null } : null;
    await playSeries(page, core);
    await toCredits(page);
    await nextButton(page).click();
    await expect(page.getByRole("alert")).toBeVisible();
    expect(places(core).at(-1)).toEqual(["tt5000:1:3", 0]);
    expect(places(core).some(([id]) => id === "tt5000:1:2")).toBe(false);
  });

  // Marked ahead (fillers): the player goes on in order, Home says what the title's page does.
  test("those marked as seen are passed over in Continue watching, not in the player", async ({ page, context }) => {
    const core = await webVersion(context, LONG);
    core.answers.watched_for = ["tt5000:1:2"];
    core.answers.meta = series();
    core.answers.auto_sources = ({ id }: { id: string }) => [source(id)];
    await page.goto("/detail/series/tt5000?video=tt5000:1:1");
    await page.getByRole("button", { name: /^Watch/ }).first().click();
    await expect(pause(page)).toBeVisible();
    await seekTo(page, 560);
    await expect.poll(() => places(core).at(-1)).toEqual(["tt5000:1:3", 0]);
    await nextButton(page).click();
    await expect(page).toHaveURL(/v=tt5000%3A1%3A2/);
  });

  test("an extra leaves the series in Continue watching, where it was", async ({ page, context }) => {
    const core = await webVersion(context, { "tt5000:0:1": { secs: 600 } });
    const left = { videoId: "tt5000:1:2", metaId: "tt5000", metaType: "series", name: "Long Show", positionSecs: 200, durationSecs: 600, updatedAt: 5, stream: null };
    const show = series([
      { season: 0, episode: 1, released: "2020-01-01T00:00:00.000Z" },
      { season: 1, episode: 1, released: "2020-01-01T00:00:00.000Z" },
      { season: 1, episode: 2, released: "2020-01-01T00:00:00.000Z" },
    ]);
    core.answers.meta = show;
    core.answers.watched_for = ["tt5000:1:1"];
    core.answers.continue_watching = [left];
    core.answers.progress_get = ({ videoId }: { videoId: string }) => (videoId === left.videoId ? left : null);
    core.answers.auto_sources = ({ id }: { id: string }) => [source(id)];
    await page.goto("/detail/series/tt5000?video=tt5000:0:1");
    await page.getByRole("button", { name: /^Watch/ }).first().click();
    await expect(pause(page)).toBeVisible();
    await expect(nextButton(page)).toHaveCount(0);
    await seekTo(page, 560);
    await expect.poll(() => places(core).at(-1)).toEqual(["tt5000:1:2", 200]);
    expect(places(core).at(-2)?.[0]).toBe("tt5000:0:1");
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

test.describe("an episode resumed from Home", () => {
  const goOn = async (page: Page, core: Core, show: ReturnType<typeof series>, videoId: string) => {
    core.answers.meta = show;
    core.answers.auto_sources = [source("episode.wav")];
    core.answers.continue_watching = [
      { videoId, metaId: show.id, metaType: "series", name: show.name, positionSecs: 200, durationSecs: 600, updatedAt: 5, stream: null },
    ];
    await page.goto("/");
    const card = page.getByRole("link", { name: new RegExp(show.name) }).first();
    const said = await card.innerText();
    await card.click();
    await expect(pause(page)).toBeVisible();
    return said;
  };
  const heading = (page: Page) => page.getByRole("heading", { name: "Long Show" }).locator("..");

  // Only its id is known there; the name comes with the series' own page.
  test("has its name in the player, as when it is started from the title's page", async ({ page, context }) => {
    const core = await webVersion(context, { "episode.wav": {} });
    expect(await goOn(page, core, series(), "tt5000:1:2")).toContain("S1 E2");
    await expect(heading(page)).toContainText("S1 E2");
    await expect(heading(page)).toContainText("Part 2");
  });

  test("of an anime without seasons has its number, on the card and in the player", async ({ page, context }) => {
    const core = await webVersion(context, { "episode.wav": {} });
    const anime = series();
    const videos = [40, 41, 42].map((n) => ({ id: `kitsu:1376:${n}`, title: `Part ${n}`, season: null, episode: n, released: "2020-01-01T00:00:00.000Z" }));
    expect(await goOn(page, core, { ...anime, id: "kitsu:1376", videos }, "kitsu:1376:41")).toContain("Episode 41");
    await expect(heading(page)).toContainText("Episode 41");
    await expect(heading(page)).toContainText("Part 41");
  });
});

test("a film is called in the player as on its page, and saved under the add-on's name", async ({ page, context }) => {
  const core = await webVersion(context, { "a.wav": {} });
  core.answers.setting_get = ({ key }: { key: string }) => ({ language: "pt-BR", welcome_done: "1" })[key] ?? null;
  core.answers.language_get = "pt-BR";
  core.answers.localize_available = true;
  core.answers.localize = ({ items }: { items: object[] }) => items.map(() => ({ name: "Filme Longo" }));
  await page.goto(`/detail/movie/${MOVIE.id}`);
  const name = page.getByRole("heading", { name: "Filme Longo", level: 1 });
  await expect(name).toBeVisible();
  await page.getByRole("button", { name: "Assistir", exact: true }).click();
  await expect(page.getByRole("button", { name: "Pausar", exact: true })).toBeVisible();
  await expect(name).toBeVisible();
  await expect(page).toHaveTitle("Filme Longo | Tutio");
  expect(await page.evaluate(() => navigator.mediaSession.metadata?.title)).toBe("Filme Longo");
  await expect.poll(() => position(page)).toBeGreaterThan(1);
  await page.keyboard.press("k");
  await expect.poll(() => saved(core).length).toBeGreaterThan(0);
  expect(saved(core).at(-1)).toMatchObject({ name: MOVIE.name });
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
    core.answers.player_prefs_get = { sourceMode: "manual" };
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

  // The phone went on with it, and this computer hasn't heard: its older place, saved again, would
  // go over the phone's on every device.
  test.describe("on another device meanwhile", () => {
    const setUp = async (page: Page, context: Parameters<typeof webVersion>[0]) => {
      const core = await webVersion(context, { "whole.wav": {} });
      core.answers.continue_watching = [left(100)];
      core.answers.progress_get = left(100);
      await page.goto("/");
      await expect(page.getByRole("link", { name: /Long Film/ }).first()).toBeVisible();
      return core;
    };
    const resume = (page: Page) => page.getByRole("link", { name: /Long Film/ }).first().click();

    test("it opens at the newer place, brought by a sync asked for then", async ({ page, context }) => {
      const core = await setUp(page, context);
      core.answers.sync_now = async () => {
        await new Promise((r) => setTimeout(r, 400));
        core.answers.progress_get = { ...left(400), updatedAt: 9 };
        return { pulled: 1, pushed: 0 };
      };
      await resume(page);
      await expect(pause(page)).toBeVisible();
      await expect.poll(() => position(page)).toBeGreaterThan(399);
      expect(places(core).every(([, secs]) => Number(secs) >= 400)).toBe(true);
    });

    test("a server that doesn't answer holds it only for a moment", async ({ page, context }) => {
      const core = await setUp(page, context);
      core.answers.sync_now = () => new Promise(() => {});
      await resume(page);
      await expect(pause(page)).toBeVisible({ timeout: 8000 });
      await expect.poll(() => position(page)).toBeGreaterThan(100);
      expect(await position(page)).toBeLessThan(130);
    });
  });

  for (const mode of ["auto", "manual"]) {
    test(`a source that stops sending is ${mode === "auto" ? "given up on in automatic mode" : "waited for when picked by hand"}`, async ({ page, context }) => {
      const core = await webVersion(context, { "whole.wav": {} });
      core.answers.player_prefs_get = { sourceMode: mode };
      core.answers.progress_get = left(300);
      core.answers.continue_watching = [left(300)];
      await page.clock.install();
      await page.goto("/");
      await page.getByRole("link", { name: /Long Film/ }).first().click();
      await expect(pause(page)).toBeVisible();
      await expect.poll(() => position(page)).toBeGreaterThan(301);
      const from = core.asked.length;
      // The film's position stops moving, and the video says it waits for data.
      await page.evaluate(() => {
        window.addEventListener("timeupdate", (e) => e.stopPropagation(), true);
        document.querySelector("video")!.dispatchEvent(new Event("waiting"));
      });
      await page.clock.runFor(120_000);
      const looked = () => core.asked.slice(from).some((a) => a.cmd === "auto_sources");
      if (mode === "auto") await expect.poll(looked).toBe(true);
      else expect(looked()).toBe(false);
      await expect(page.getByRole("alert")).toHaveCount(mode === "auto" ? 1 : 0);
    });
  }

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

  // Another device may have gone on from there meanwhile: the old place saved again, with a new
  // date, would win over the later one on every device.
  test("left where it was paused, the film's place isn't saved again", async ({ page, context }) => {
    const core = await webVersion(context, { "a.wav": {} });
    await watch(page);
    await expect(pause(page)).toBeVisible();
    await expect.poll(() => position(page)).toBeGreaterThan(2);
    await page.keyboard.press("k");
    await expect.poll(async () => Math.abs((await position(page)) - (saved(core).at(-1)?.positionSecs ?? 0))).toBeLessThan(0.5);
    const from = core.asked.length;
    await page.evaluate(() => {
      Object.defineProperty(document, "hidden", { configurable: true, value: true });
      document.dispatchEvent(new Event("visibilitychange"));
    });
    await page.getByRole("button", { name: "Back", exact: true }).click();
    await expect.poll(() => core.asked.slice(from).some((a) => a.cmd === "sync_background")).toBe(true);
    expect(core.asked.slice(from).filter((a) => a.cmd === "progress_save")).toEqual([]);
  });

  // The browser ends the worker with the tab, whatever it was still asked.
  test("closing the tab does too", async ({ page, context }) => {
    const core = await webVersion(context, { "a.wav": {} });
    await watch(page);
    await expect(pause(page)).toBeVisible();
    await expect.poll(() => position(page)).toBeGreaterThan(2);
    const from = core.asked.length;
    await page.close({ runBeforeUnload: true });
    // A third save may follow: closing also hides the tab, which saves again, and only chance says
    // whether that one still reaches the worker.
    await expect.poll(() => core.asked.slice(from, from + 2).map((a) => a.cmd)).toEqual(["progress_save", "sync_now"]);
    expect(saved(core).at(-1)!.positionSecs).toBeGreaterThan(1.5);
  });
});

const blamed = (core: Core) => core.asked.filter((a) => a.cmd === "source_report" && a.args.went !== "played");

test.describe("when a source fails", () => {
  test("without a network nothing is blamed or tried, and it goes on from there when it is back", async ({ page, context }) => {
    const core = await webVersion(context, { "a.wav": {}, "b.wav": {} });
    await watch(page);
    await expect(pause(page)).toBeVisible();
    await page.keyboard.press("5");
    await expect.poll(() => position(page)).toBeGreaterThan(300);
    await context.setOffline(true);
    await drop(page);
    await expect(page.getByRole("alert")).toContainText("internet");
    await page.waitForTimeout(500);
    expect(blamed(core)).toEqual([]);
    expect(await page.evaluate(() => document.querySelector("video")!.getAttribute("src"))).toBeNull();
    await context.setOffline(false);
    await expect(pause(page)).toBeVisible();
    await expect.poll(() => position(page)).toBeGreaterThan(300);
    expect(await page.evaluate(() => document.querySelector("video")!.src)).toBe(`${FILMS}/a.wav`);
  });

  // The report takes a moment: it asks the system which network this is.
  test("the next choice waits until the failure is written down", async ({ page, context }) => {
    const core = await webVersion(context, { "b.wav": {} });
    let written = false;
    const knew: boolean[] = [];
    core.answers.source_report = async () => {
      await new Promise((done) => setTimeout(done, 400));
      written = true;
    };
    core.answers.auto_sources = ({ exclude }: { exclude: string[] }) => {
      if (exclude.length) knew.push(written);
      return exclude.length ? [source("b.wav")] : [source("gone")];
    };
    await watch(page);
    await expect(pause(page)).toBeVisible();
    expect(knew).toEqual([true]);
  });

  // A Wi-Fi with nothing behind it (a login page, a dead line) still says that it is online.
  test("connected to a network that leads nowhere, nothing is blamed either", async ({ page, context }) => {
    const core = await webVersion(context, { "a.wav": {}, "b.wav": {} });
    await watch(page);
    await expect(pause(page)).toBeVisible();
    await page.keyboard.press("5");
    await expect.poll(() => position(page)).toBeGreaterThan(300);
    // Finding that out may take a few seconds: meanwhile it says what happened.
    let tell = () => {};
    core.answers.addons_answer = () => new Promise((r) => (tell = () => r(false)));
    await drop(page);
    await expect(page.getByRole("status").filter({ hasText: "stopped sending" })).toBeVisible();
    core.answers.addons_answer = false;
    tell();
    await expect(page.getByRole("alert")).toContainText("nothing answers");
    expect(blamed(core)).toEqual([]);
    core.answers.addons_answer = true;
    await expect(pause(page)).toBeVisible({ timeout: 15_000 });
    await expect.poll(() => position(page)).toBeGreaterThan(300);
    expect(await page.evaluate(() => document.querySelector("video")!.src)).toBe(`${FILMS}/a.wav`);
    expect(blamed(core)).toEqual([]);
  });

  // Paused and left alone, a film whose source goes away must not start talking by itself.
  test("a paused film stays paused on the source that takes its place", async ({ page, context }) => {
    await webVersion(context, { "a.wav": {}, "b.wav": {} });
    await watch(page);
    await expect(pause(page)).toBeVisible();
    await page.keyboard.press("5");
    await expect.poll(() => position(page)).toBeGreaterThan(300);
    await page.keyboard.press("k");
    const play = page.getByRole("button", { name: "Play", exact: true });
    await expect(play).toBeVisible();
    await drop(page);
    await expect.poll(() => page.evaluate(() => document.querySelector("video")!.src)).toBe(`${FILMS}/b.wav`);
    await expect(play).toBeVisible();
    const at = await position(page);
    expect(at).toBeGreaterThan(299);
    await page.waitForTimeout(1500);
    expect(await position(page)).toBe(at);
    // Pressed, it plays, and the one after it would too.
    await play.click();
    await expect.poll(() => position(page)).toBeGreaterThan(at + 0.5);
  });

  // A browser that can't decode the picture plays the sound and calls that playing.
  test("a film with sound and no picture gives way to the next source", async ({ page, context }) => {
    const core = await webVersion(context, { black: {}, "b.wav": {} });
    core.answers.auto_sources = ({ exclude }: { exclude: string[] }) => (exclude.length ? [source("b.wav")] : [source("black", "Long.Film.2160p.mp4")]);
    await watch(page);
    await expect(pause(page)).toBeVisible();
    expect(await page.evaluate(() => document.querySelector("video")!.src)).toBe(`${FILMS}/b.wav`);
    const url = (a: Core["asked"][number]) => (a.args.source as ReturnType<typeof source>).stream.url;
    // Its picture is to blame, not its add-on; and nobody picked either by hand.
    expect(blamed(core).map((a) => [url(a), a.args.went])).toEqual([[`${FILMS}/black`, "undecoded"]]);
    const played = core.asked.filter((a) => a.cmd === "source_report" && a.args.went === "played");
    expect(played.map((a) => [url(a), a.args.pickedFor])).toEqual([[`${FILMS}/b.wav`, null]]);
  });

  // A film just out may have nothing else: automatic mode leaves them out, and the list has them.
  test("with cinema recordings left out, having no source says so and leads to the list", async ({ page, context }) => {
    const core = await webVersion(context);
    core.answers.auto_sources = [];
    await watch(page);
    const alert = page.getByRole("alert");
    await expect(alert).toContainText("No add-on has a source for this title. Cinema recordings are hidden.");
    await alert.getByRole("button", { name: "Choose another source" }).click();
    await expect(page).toHaveURL(/\/detail\/movie\//);
    // Wanted too, there is nothing hidden to tell of.
    core.answers.player_prefs_get = { hideCam: false };
    await page.reload();
    await watch(page);
    await expect(alert).toContainText("No add-on has a source for this title.");
    await expect(alert).not.toContainText("Cinema recordings");
    await expect(alert.getByRole("button", { name: "Choose another source" })).toHaveCount(0);
  });

  // "No add-on has a source" would send the person to change add-ons that are only asleep.
  test("add-ons that didn't answer are asked again, not replaced", async ({ page, context }) => {
    const core = await webVersion(context, { "a.wav": {} });
    core.answers.auto_sources = () => {
      throw "sources_unanswered";
    };
    await watch(page);
    const alert = page.getByRole("alert");
    await expect(alert).toContainText("didn't answer");
    await expect(alert.getByRole("link", { name: "Get the app" })).toHaveCount(0);
    core.answers.auto_sources = () => [source("a.wav")];
    await alert.getByRole("button", { name: "Try again" }).click();
    await expect(pause(page)).toBeVisible();
  });

  test("the engine's own words stay out of the screen", async ({ page, context }) => {
    await webVersion(context, { "a.wav": { body: "not a film" } });
    await watch(page);
    await expect(page.getByRole("alert")).toContainText("This source can't be played.");
    await expect(page.getByRole("button", { name: "Try again" })).toBeVisible();
  });

  // What just failed changes the order of the rest, and more add-ons have answered by then: the
  // sources are asked for again after each failure, not only when the first batch runs out.
  test("the next source is chosen knowing what failed", async ({ page, context }) => {
    const core = await webVersion(context, { "a.wav": { body: "not a film" }, "b.wav": {}, "c.wav": {} });
    const of = (file: string) => ({ ...source(file), servers: [`server ${file[0]}`] });
    core.answers.auto_sources = ({ exclude }: { exclude: string[] }) => (exclude.length ? [of("b.wav")] : [of("a.wav"), of("c.wav")]);
    await watch(page);
    await expect(pause(page)).toBeVisible({ timeout: 10_000 });
    expect(await page.evaluate(() => document.querySelector("video")!.src)).toBe(`${FILMS}/b.wav`);
    // The server behind the add-on takes the blame by name.
    expect(blamed(core).map((a) => (a.args.source as ReturnType<typeof of>).servers)).toEqual([["server a"]]);
  });

  // Asking again fails: what was left of the last answer is still there to try.
  test("a search that fails leaves the sources already found", async ({ page, context }) => {
    const core = await webVersion(context, { "a.wav": { body: "not a film" }, "c.wav": {} });
    core.answers.auto_sources = ({ exclude }: { exclude: string[] }) => {
      if (exclude.length) throw new Error("busy");
      return [source("a.wav"), source("c.wav")];
    };
    await watch(page);
    await expect(pause(page)).toBeVisible({ timeout: 10_000 });
    expect(await page.evaluate(() => document.querySelector("video")!.src)).toBe(`${FILMS}/c.wav`);
  });

  // The add-ons are all down by the time the film's source dies: nobody says no, there is just
  // nothing in the answer.
  test("an empty answer leaves the sources already found too", async ({ page, context }) => {
    const core = await webVersion(context, { "a.wav": { body: "not a film" }, "c.wav": {} });
    core.answers.auto_sources = ({ exclude }: { exclude: string[] }) => (exclude.length ? [] : [source("a.wav"), source("c.wav")]);
    await watch(page);
    await expect(pause(page)).toBeVisible({ timeout: 10_000 });
    expect(await page.evaluate(() => document.querySelector("video")!.src)).toBe(`${FILMS}/c.wav`);
  });

  test("a slow second search doesn't hold up a source already found", async ({ page, context }) => {
    const core = await webVersion(context, { "a.wav": { body: "not a film" }, "c.wav": {} });
    core.answers.auto_sources = ({ exclude }: { exclude: string[] }) => (exclude.length ? new Promise(() => {}) : [source("a.wav"), source("c.wav")]);
    await watch(page);
    await expect(pause(page)).toBeVisible({ timeout: 10_000 });
    expect(await page.evaluate(() => document.querySelector("video")!.src)).toBe(`${FILMS}/c.wav`);
  });

  // Add-ons that answer late are in the second batch, however short the first one was.
  test("a short first batch is followed by one more", async ({ page, context }) => {
    const core = await webVersion(context, { "a.wav": { body: "not a film" }, "b.wav": {} });
    core.answers.auto_sources = ({ exclude }: { exclude: string[] }) => [source(exclude.length ? "b.wav" : "a.wav")];
    await watch(page);
    await expect(pause(page)).toBeVisible({ timeout: 10_000 });
    expect(await page.evaluate(() => document.querySelector("video")!.src)).toBe(`${FILMS}/b.wav`);
  });

  // A live channel has no place to go on from: the next link's window is another one.
  test("a live channel's next source starts live, not where the last one was", async ({ page, context }) => {
    const channel = { ...MOVIE, type: "tv", name: "News" };
    const core = await webVersion(context, { "a.wav": {}, "b.wav": {} });
    core.answers.meta = channel;
    await watch(page, channel);
    await expect(pause(page)).toBeVisible();
    await page.keyboard.press("5");
    await expect.poll(() => position(page)).toBeGreaterThan(300);
    await drop(page);
    await expect.poll(() => page.evaluate(() => document.querySelector("video")!.src)).toBe(`${FILMS}/b.wav`);
    await expect(pause(page)).toBeVisible();
    expect(await position(page)).toBeLessThan(60);
  });
});

test("after a button is clicked with the mouse, Space still pauses", async ({ page, context }) => {
  await webVersion(context, { "a.wav": {} });
  await watch(page);
  await expect(pause(page)).toBeVisible();
  await page.getByRole("button", { name: "Forward 10 seconds" }).click();
  await expect.poll(() => position(page)).toBeGreaterThan(10);
  await page.keyboard.press("Space");
  const play = page.getByRole("button", { name: "Play", exact: true });
  await expect(play).toBeVisible();
  expect(await position(page)).toBeLessThan(18);
  await page.keyboard.press("Space");
  await expect(pause(page)).toBeVisible();
  // A button that has the keyboard (Tab) is still pressed by Space.
  await page.getByRole("button", { name: "Forward 10 seconds" }).focus();
  const before = await position(page);
  await page.keyboard.press("Space");
  await expect.poll(() => position(page)).toBeGreaterThan(before + 9);
  await expect(pause(page)).toBeVisible();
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
  core.answers.player_prefs_get = { soundMode: "night" };
  await watch(page);
  await expect(pause(page)).toBeVisible();
  await expect(page.getByRole("slider", { name: "Position" })).toHaveAttribute("aria-valuemax", "600");
  await expect.poll(() => places(core).length).toBeGreaterThan(0);
});

test("a source that breaks while a sound mode is being put on gives way at once", async ({ page, context }) => {
  const core = await webVersion(context, { "a.wav": { cors: true, body: "not a film", type: "audio/wav" }, "b.wav": { cors: true } });
  core.answers.player_prefs_get = { soundMode: "night" };
  await watch(page);
  await expect(pause(page)).toBeVisible({ timeout: 10_000 });
  expect(await page.evaluate(() => document.querySelector("video")!.src)).toBe(`${FILMS}/b.wav`);
});

test("the wheel brings back the sound of a muted film, and the film goes on", async ({ page, context }) => {
  await webVersion(context, { "a.wav": {} });
  await watch(page);
  await expect(pause(page)).toBeVisible();
  const film = () => page.evaluate(() => (({ muted, paused }) => ({ muted, paused }))(document.querySelector("video")!));
  await page.keyboard.press("m");
  await expect.poll(film).toEqual({ muted: true, paused: false });
  await page.mouse.move(600, 300);
  await page.mouse.wheel(0, -100);
  await expect.poll(film).toEqual({ muted: false, paused: false });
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

test.describe("when the credits are known", () => {
  // Ten minutes: nothing here ends by itself.
  const LONG = { "tt5000:1:1": { secs: 600 }, "tt5000:1:2": { secs: 600 }, "a.wav": { secs: 600 } };
  const CREDITS = [{ kind: "credits", start: 400, end: 600, sure: false }];
  const WITH_SCENE = [
    { kind: "credits", start: 400, end: 500, sure: false },
    { kind: "scene", start: 500, end: 560, sure: false },
    { kind: "credits", start: 560, end: 600, sure: false },
  ];
  const seekTo = (page: Page, secs: number) => page.evaluate((s) => (document.querySelector("video")!.currentTime = s), secs);
  /** The card over the credits: a region, not the dialog that counts down at the end. */
  const card = (page: Page) => page.getByRole("region", { name: "Next episode" });
  async function credits(page: Page, context: Parameters<typeof webVersion>[0], segments: unknown[], films: Parameters<typeof webVersion>[1] = LONG) {
    const core = await webVersion(context, films);
    core.answers.skip_segments = segments;
    await playSeries(page, core);
    await expect.poll(() => core.asked.some((a) => a.cmd === "skip_segments")).toBe(true);
    await expect(card(page)).toHaveCount(0);
    await seekTo(page, 410);
    await expect(card(page)).toBeVisible();
    return core;
  }

  test("the next episode is offered as they start, and waits for an answer", async ({ page, context }) => {
    const core = await credits(page, context, CREDITS);
    await expect(card(page)).toContainText("S1 E2");
    await expect(card(page)).not.toContainText(/\d+ s\b/);
    await expect(upNext(page)).toHaveCount(0);
    await expect(page.getByRole("button", { name: "Skip credits" })).toHaveCount(0);
    // Longer than the countdown at the end of an episode.
    await page.waitForTimeout(12_000);
    await expect(card(page)).toBeVisible();
    await expect(page).not.toHaveURL(/v=tt5000%3A1%3A2/);
    // It is made ready meanwhile, and only that.
    expect(core.asked.some((a) => a.cmd === "auto_sources" && a.args.id === "tt5000:1:2" && !a.args.ahead)).toBe(false);
  });

  test("a picture that doesn't load leaves no hole in the card", async ({ page, context }) => {
    const core = await webVersion(context, LONG);
    core.answers.skip_segments = CREDITS;
    const show = series();
    await playSeries(page, core, { ...show, videos: show.videos.map((v) => ({ ...v, thumbnail: "https://images.example/gone.jpg" })) });
    await seekTo(page, 410);
    await expect(card(page)).toContainText("Part 2");
    await expect(card(page).locator("img")).toHaveCount(0);
  });

  // The credits start at 67% here, long before the 92% that count an episode as watched.
  test("playing it finishes this episode, however early its credits start", async ({ page, context }) => {
    const core = await credits(page, context, CREDITS);
    await card(page).getByRole("button", { name: "Play now" }).click();
    await expect.poll(() => core.asked.some((a) => a.cmd === "auto_sources" && a.args.id === "tt5000:1:2")).toBe(true);
    await expect.poll(() => places(core)).toContainEqual(["tt5000:1:1", 600]);
    // And nothing puts it back to unfinished afterwards.
    await expect(card(page)).toHaveCount(0);
    await expect(pause(page)).toBeVisible();
    expect(places(core).filter(([id]) => id === "tt5000:1:1").at(-1)).toEqual(["tt5000:1:1", 600]);
  });

  test("watching the credits puts the card away for this episode", async ({ page, context }) => {
    await credits(page, context, CREDITS);
    await card(page).getByRole("button", { name: "Watch the credits" }).click();
    await expect(card(page)).toHaveCount(0);
    await seekTo(page, 300);
    await seekTo(page, 420);
    await expect.poll(() => position(page)).toBeGreaterThan(420);
    await expect(card(page)).toHaveCount(0);
  });

  test("nothing else stays over credits somebody chose to watch", async ({ page, context }) => {
    await credits(page, context, CREDITS);
    await card(page).getByRole("button", { name: "Watch the credits" }).click();
    const skip = page.getByRole("button", { name: "Skip credits" });
    // There with the controls, and gone with them.
    await expect(skip).toBeVisible();
    await expect(skip).toHaveCount(0);
    await expect(card(page)).toHaveCount(0);
  });

  test("an episode picked from the list in them finishes this one too", async ({ page, context }) => {
    const core = await credits(page, context, CREDITS);
    await page.getByRole("button", { name: "Episodes", exact: true }).click();
    await page.getByRole("dialog", { name: "Episodes" }).getByRole("button", { name: /Part 2/ }).click();
    await expect.poll(() => core.asked.some((a) => a.cmd === "auto_sources" && a.args.id === "tt5000:1:2")).toBe(true);
    expect(places(core).filter(([id]) => id === "tt5000:1:1").at(-1)).toEqual(["tt5000:1:1", 600]);
  });

  const expectSeenAndQueuedOnce = (core: Core) => {
    const of = (id: string) => places(core).filter((p) => p[0] === id).map((p) => p[1]);
    expect(of("tt5000:1:1").at(-1)).toBe(600);
    expect(of("tt5000:1:2")).toEqual([0]);
    expect(overTheNext(core, 0.92 * 600)).toEqual([]);
  };

  // It is asked for twice: as this one is saved finished, and before the next one opens.
  test("leaving in them queues the next episode once, after this one", async ({ page, context }) => {
    const core = await credits(page, context, CREDITS, { "tt5000:1:1": { secs: 600 } });
    await card(page).getByRole("button", { name: "Play now" }).click();
    // It has no source: "Continue watching" holds what was saved on the way to it.
    await expect(page.getByRole("alert")).toBeVisible();
    expectSeenAndQueuedOnce(core);
  });

  test("skipped to the end, it is seen and the next one waits, for who plays them one at a time", async ({ page, context }) => {
    const core = await webVersion(context, LONG);
    core.answers.skip_segments = CREDITS;
    core.answers.player_prefs_get = { autoNext: false };
    await playSeries(page, core);
    await seekTo(page, 410);
    await expect(page.getByRole("button", { name: "Skip credits" })).toBeVisible();
    await expect(card(page)).toHaveCount(0);
    await page.keyboard.press("s");
    await expect(page).toHaveURL(/\/detail\//);
    await page.waitForTimeout(500);
    expectSeenAndQueuedOnce(core);
  });

  test("one picked further on is the one that waits, however late the next one's place is read", async ({ page, context }) => {
    const core = await credits(page, context, CREDITS, { "tt5000:1:1": { secs: 600 } });
    core.answers.progress_get = ({ videoId }: { videoId: string }) => (videoId === "tt5000:1:2" ? new Promise((r) => setTimeout(r, 1000, null)) : null);
    await page.getByRole("button", { name: "Episodes", exact: true }).click();
    await page.getByRole("dialog", { name: "Episodes" }).getByRole("button", { name: /Part 3/ }).click();
    await expect(page.getByRole("alert")).toBeVisible();
    await page.waitForTimeout(1500);
    expect(places(core).at(-1)).toEqual(["tt5000:1:3", 0]);
  });

  test("before long ones, the next episode's sources are looked for in time", async ({ page, context }) => {
    // Nine minutes of credits in a quarter of an hour.
    const core = await webVersion(context, { ...LONG, "tt5000:1:1": { secs: 900 } });
    core.answers.skip_segments = [{ kind: "credits", start: 550, end: 900, sure: false }];
    const asked = () => core.asked.some((a) => a.cmd === "prefetch_sources" && a.args.id === "tt5000:1:2");
    await playSeries(page, core);
    await seekTo(page, 470);
    await expect.poll(() => position(page)).toBeGreaterThan(471);
    expect(asked()).toBe(false);
    await seekTo(page, 495);
    await expect.poll(asked).toBe(true);
  });

  test("Esc puts the card away before it leaves the player", async ({ page, context }) => {
    await credits(page, context, CREDITS);
    await page.keyboard.press("Escape");
    await expect(card(page)).toHaveCount(0);
    await expect(page).toHaveURL(/\/player/);
    await page.keyboard.press("Escape");
    await expect(page).toHaveURL(/\/detail\//);
  });

  test("a scene after them is announced, and one press away", async ({ page, context }) => {
    await credits(page, context, WITH_SCENE);
    await expect(card(page)).toContainText("There's a scene after the credits");
    await card(page).getByRole("button", { name: "Go to the scene" }).click();
    await expect.poll(() => position(page)).toBeGreaterThanOrEqual(500);
    expect(await position(page)).toBeLessThan(510);
    // The scene is watched in peace; the card is back when it ends.
    await expect(card(page)).toHaveCount(0);
    await seekTo(page, 565);
    await expect(card(page)).toBeVisible();
    await expect(card(page)).not.toContainText("There's a scene");
  });

  test("a film says so too, with nothing to play next", async ({ page, context }) => {
    const core = await webVersion(context, LONG);
    core.answers.skip_segments = WITH_SCENE;
    core.answers.auto_sources = ({ exclude }: { exclude: string[] }) => (exclude.length ? [] : [source("a.wav")]);
    await watch(page);
    await expect(pause(page)).toBeVisible();
    await seekTo(page, 401);
    const go = page.getByRole("button", { name: /There's a scene after the credits.*Go to the scene/ });
    await expect(go).toBeVisible();
    await expect(card(page)).toHaveCount(0);
    await page.keyboard.press("s");
    await expect.poll(() => position(page)).toBeGreaterThanOrEqual(500);
    await expect(go).toHaveCount(0);
  });

  test("the timeline marks each part and names it", async ({ page, context }) => {
    await credits(page, context, [{ kind: "intro", start: 30, end: 90, sure: true }, ...WITH_SCENE]);
    const bar = page.getByRole("slider", { name: "Position" });
    await expect(bar.locator("[data-part]")).toHaveCount(4);
    const box = (await bar.boundingBox())!;
    const at = (secs: number) => page.mouse.move(box.x + (box.width * secs) / 600, box.y + box.height / 2);
    await at(60);
    await expect(bar).toContainText("Intro");
    await at(530);
    await expect(bar).toContainText("Scene after the credits");
    await at(200);
    await expect(bar).not.toContainText(/Intro|credits/i);
  });
});

test("the speeds are not covered by the button that skips the intro", async ({ page, context }) => {
  const core = await webVersion(context, { "a.wav": {} });
  core.answers.skip_segments = [{ kind: "intro", start: 0, end: 500, sure: true }];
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

  // The controls coming up under it would push the card from where the finger is.
  test("a finger on the card over the credits gets what it is on", async ({ page, context }) => {
    const core = await webVersion(context, { "tt5000:1:1": { secs: 600 } });
    core.answers.skip_segments = [
      { kind: "credits", start: 400, end: 500, sure: false },
      { kind: "scene", start: 500, end: 560, sure: false },
    ];
    const card = page.getByRole("region", { name: "Next episode" });
    const cdp = await context.newCDPSession(page);
    const credits = async () => {
      await page.evaluate(() => (document.querySelector("video")!.currentTime = 410));
      await expect(card).toBeVisible();
      await expect(bar(page)).not.toHaveClass(shown, { timeout: 6000 });
      await page.waitForTimeout(500);
    };
    const press = async (name: string) => {
      const at = (await card.getByRole("button", { name }).boundingBox())!;
      await cdp.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x: at.x + at.width / 2, y: at.y + at.height / 2 }] });
      await page.waitForTimeout(110);
      await cdp.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
    };
    await playSeries(page, core);
    await credits();
    await press("Go to the scene");
    await expect.poll(() => position(page)).toBeGreaterThanOrEqual(500);
    await credits();
    await press("Watch the credits");
    await expect(card).toHaveCount(0);
    expect(await position(page)).toBeLessThan(450);
  });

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

  test("the technical panel leaves the film's controls in sight, and its own buttons take a finger", async ({ page, context }) => {
    await webVersion(context, { "a.wav": {} });
    await open(page);
    await page.getByRole("button", { name: "Speed", exact: true }).tap();
    await page.getByRole("menuitemcheckbox", { name: "Playback diagnostics" }).tap();
    const panel = page.getByRole("region", { name: "Playback diagnostics" });
    await expect(panel).toContainText("Loaded ahead");
    await pause(page).tap();
    await page.getByRole("button", { name: "Play", exact: true }).tap();
    await panel.getByRole("button", { name: "Close" }).tap();
    await expect(panel).toBeHidden();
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

test("what was kept of a film by the id of its card is still the film's on its page", async ({ page, context }) => {
  const core = await webVersion(context, { "tt4000": {} });
  // Watched when the page still went by TMDB's id: marked, and left halfway the second time.
  let marked = ["tmdb:7"];
  const place = { videoId: "tmdb:7", metaId: "tmdb:7", metaType: "movie", name: MOVIE.name, positionSecs: 60, durationSecs: 600, updatedAt: 1 };
  core.answers.watched_for = ({ metaId }: { metaId: string }) => marked.filter((id) => id === metaId);
  core.answers.watched_set = ({ items }: { items: { itemId: string }[] }) => void (marked = marked.filter((id) => !items.some((x) => x.itemId === id)));
  core.answers.progress_get = ({ videoId }: { videoId: string }) => (videoId === "tmdb:7" ? place : null);
  await page.goto("/detail/movie/tmdb:7");
  const seen = page.getByRole("button", { name: "Seen", exact: true });
  await expect(seen).toHaveAttribute("aria-pressed", "true");
  await seen.click();
  await expect.poll(() => marked).toEqual([]);

  // It goes on from there, and stays the one card Home has of it.
  await page.getByRole("button", { name: "Resume 1:00" }).click();
  await expect(pause(page)).toBeVisible();
  await expect.poll(() => position(page)).toBeGreaterThan(59);
  await pause(page).click();
  await expect.poll(() => new Set(saved(core).map((p) => p.videoId))).toEqual(new Set(["tmdb:7"]));
});

test("a title saved by the id of its card is in the library on its page, and can leave it there", async ({ page, context }) => {
  const core = await webVersion(context, { "tt4000": {} });
  let saved = ["tmdb:7", "tt1"];
  core.answers.library_list = () => saved.map((metaId) => ({ metaId, metaType: "movie", name: MOVIE.name, poster: null, addedAt: 1 }));
  core.answers.library_remove = ({ metaId }: { metaId: string }) => void (saved = saved.filter((id) => id !== metaId));
  await page.goto("/detail/movie/tmdb:7");
  await expect(page.getByRole("heading", { name: MOVIE.name, level: 1 })).toBeVisible();
  await page.getByRole("button", { name: "In library" }).click();
  await expect(page.getByRole("button", { name: "Library", exact: true })).toHaveAttribute("aria-pressed", "false");
  await expect.poll(() => saved).toEqual(["tt1"]);
});

test("after the volume slider, a button click lets it fold again", async ({ page, context }) => {
  await webVersion(context, { "a.wav": {} });
  await watch(page);
  await expect(pause(page)).toBeVisible();
  const volume = page.getByRole("slider", { name: "Volume" });
  await page.getByRole("button", { name: "Mute" }).hover();
  await volume.click();
  await expect(volume).toBeFocused();
  await page.getByRole("button", { name: "Forward 10 seconds" }).click();
  await expect(volume).not.toBeFocused();
});
