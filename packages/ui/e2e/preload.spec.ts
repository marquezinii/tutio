import { expect, test, type BrowserContext, type Page } from "@playwright/test";
import { EPISODES, FILMS, pause, playSeries, position, source, toCredits, webVersion, type Core } from "./web";

// Predictive Preloading (docs/predictive-preloading.md): near the end of an episode the next one is
// made ready behind it, and it plays from what was opened. When each step is due: preload.test.ts.

const NEXT = "tt5000:1:2";
const askedFor = (core: Core, cmd: string) => core.asked.filter((a) => a.cmd === cmd && a.args.id === NEXT);
/** The sources the page wanted to open before their turn: the core says whether it may. */
const offered = (core: Core) => core.asked.filter((a) => a.cmd === "web_opens_ahead");
/** What was asked of the file of an episode, by where each request starts. */
async function opened(context: BrowserContext, file = NEXT) {
  const from: number[] = [];
  await context.route(`${FILMS}/${file}`, (route) => {
    from.push(Number(/bytes=(\d+)/.exec(route.request().headers().range ?? "")?.[1] ?? 0));
    return route.fallback();
  });
  return from;
}
/** What becomes of the film's `<video>` and of the one loading out of sight, in order. */
const videos = (page: Page) =>
  page.addInitScript(() => {
    const seen = ((window as unknown as { seen: string[] }).seen = []) as string[];
    const make = document.createElement.bind(document);
    document.createElement = ((tag: string, options?: ElementCreationOptions) => {
      const made = make(tag, options);
      if (tag === "video") for (const what of ["loadeddata", "emptied"]) made.addEventListener(what, () => seen.push(`${made.isConnected ? "film" : "ahead"} ${what}`));
      return made;
    }) as typeof document.createElement;
  });
const pastTheMiddle = async (page: Page) => {
  await page.evaluate(() => (document.querySelector("video")!.currentTime = 45));
  await expect.poll(() => position(page)).toBeGreaterThan(45.5);
};
const seekTo = (page: Page, secs: number) => page.evaluate((s) => void (document.querySelector("video")!.currentTime = s), secs);
const seen = (page: Page) => page.evaluate(() => (window as unknown as { seen: string[] }).seen);
/** How each try at a file was reported. */
const reports = (core: Core, file: string) =>
  core.asked.filter((a) => a.cmd === "source_report" && (a.args.source as { stream: { url: string } }).stream.url === `${FILMS}/${file}`).map((a) => [a.args.went, a.args.ms]);
const nextEpisode = async (page: Page) => {
  await page.mouse.move(300, 300);
  await page.getByRole("button", { name: "Next episode", exact: true }).click();
  await expect(page).toHaveURL(/v=tt5000%3A1%3A2/);
  await expect(pause(page)).toBeVisible();
};

test("the next episode is opened behind this one, and plays from what was opened", async ({ page, context }) => {
  const core = await webVersion(context, EPISODES);
  core.answers.web_opens_ahead = true;
  const files = await opened(context);
  await videos(page);
  await playSeries(page, core);
  expect(askedFor(core, "prefetch_sources")).toHaveLength(0);
  await pastTheMiddle(page);
  await expect.poll(() => files.length).toBe(1);
  expect(askedFor(core, "prefetch_sources")).toHaveLength(1);
  // Chosen for later, and away from the server of the one playing.
  expect(askedFor(core, "auto_sources").map((a) => [a.args.ahead, (a.args.beside as { url: string }).url])).toEqual([[true, `${FILMS}/tt5000:1:1`]]);
  // This one goes on as if nothing happened.
  const at = await position(page);
  await expect.poll(() => position(page)).toBeGreaterThan(at);

  await nextEpisode(page);
  await expect.poll(() => position(page)).toBeGreaterThan(0.2);
  expect(await position(page)).toBeLessThan(30);
  expect(await page.evaluate(() => document.querySelector("video")!.src)).toBe(`${FILMS}/${NEXT}`);
  expect(askedFor(core, "auto_sources")).toHaveLength(1);
  // What came of the file is there until the film has it: a browser shares it between the two only
  // while both are (not in this test, where the cache is off because the test answers for the servers).
  expect(await seen(page)).toEqual(["film loadeddata", "ahead loadeddata", "film emptied", "film loadeddata", "ahead emptied"]);
});

test("how fast an episode opened ahead starts says nothing of its server", async ({ page, context }) => {
  // Long enough to be an episode, not a "downloading…" clip.
  const core = await webVersion(context, { "tt5000:1:1": { secs: 600 }, [NEXT]: { secs: 600 } });
  core.answers.web_opens_ahead = true;
  const files = await opened(context);
  await playSeries(page, core);
  await expect.poll(() => reports(core, "tt5000:1:1")).toEqual([["played", expect.any(Number)]]);
  expect(reports(core, "tt5000:1:1")[0][1]).toBeGreaterThan(0);
  await seekTo(page, 570);
  await expect.poll(() => files.length).toBe(1);
  await nextEpisode(page);
  await expect.poll(() => reports(core, NEXT)).toEqual([["played", 0]]);
});

test("a film the browser never loads to its end doesn't keep the next one waiting", async ({ page, context }) => {
  const core = await webVersion(context, { ...EPISODES, "tt5000:1:1": { secs: 1200 } });
  core.answers.web_opens_ahead = true;
  core.answers.skip_segments = [{ kind: "credits", start: 700, end: 1200, sure: false }];
  const files = await opened(context);
  await playSeries(page, core);
  await expect.poll(() => core.asked.some((a) => a.cmd === "skip_segments")).toBe(true);
  await seekTo(page, 645);
  await expect.poll(() => askedFor(core, "prefetch_sources").length).toBe(1);
  await page.waitForTimeout(1500);
  expect(files).toEqual([]);
  await seekTo(page, 656);
  await expect.poll(() => files.length).toBe(1);
  expect(await page.evaluate(() => document.querySelector("video")!.buffered.end(0))).toBeLessThan(1100);
});

test("the film's own server is asked for the next one only once it has given the whole film", async ({ page, context }) => {
  const core = await webVersion(context, { ...EPISODES, "tt5000:1:1": { secs: 1200 } });
  // The core's rule: one viewer at a time.
  core.answers.web_opens_ahead = ({ beside }: { beside: unknown }) => !beside;
  core.answers.skip_segments = [{ kind: "credits", start: 700, end: 1200, sure: false }];
  const files = await opened(context);
  const beside = () => offered(core).map((a) => (a.args.beside as { url: string } | null)?.url ?? null);
  await playSeries(page, core);
  await expect.poll(() => core.asked.some((a) => a.cmd === "skip_segments")).toBe(true);
  await seekTo(page, 656);
  await expect.poll(beside).toEqual([`${FILMS}/tt5000:1:1`]);
  await page.waitForTimeout(1500);
  expect(files).toEqual([]);
  await seekTo(page, 1150);
  await expect.poll(() => files.length).toBe(1);
  expect(beside()).toEqual([`${FILMS}/tt5000:1:1`, null]);
});

test("back to an earlier part of the film, what was opened is let go of", async ({ page, context }) => {
  const core = await webVersion(context, EPISODES);
  core.answers.web_opens_ahead = true;
  await videos(page);
  await playSeries(page, core);
  await pastTheMiddle(page);
  await expect.poll(() => seen(page)).toContain("ahead loadeddata");
  await seekTo(page, 5);
  await expect.poll(() => seen(page)).toContain("ahead emptied");
  await pastTheMiddle(page);
  await expect.poll(() => offered(core).length).toBe(2);
});

test("the countdown at the end goes on to what was opened too", async ({ page, context }) => {
  const core = await webVersion(context, EPISODES);
  core.answers.web_opens_ahead = true;
  await playSeries(page, core);
  await toCredits(page);
  await expect.poll(() => offered(core).length).toBe(1);
  await expect(page).toHaveURL(/v=tt5000%3A1%3A2/, { timeout: 30_000 });
  await expect(pause(page)).toBeVisible();
  expect(askedFor(core, "auto_sources")).toHaveLength(1);
});

test("a source that has to wait for its turn isn't touched, and the next episode chooses as always", async ({ page, context }) => {
  const core = await webVersion(context, EPISODES);
  core.answers.web_opens_ahead = false;
  const files = await opened(context);
  await playSeries(page, core);
  await pastTheMiddle(page);
  await expect.poll(() => offered(core).length).toBe(1);
  await page.waitForTimeout(1500);
  expect(files).toEqual([]);
  expect(offered(core)).toHaveLength(1);
  await nextEpisode(page);
  expect(askedFor(core, "auto_sources").map((a) => a.args.ahead)).toEqual([true, false]);
});

test("one that won't open is told apart, and the next best is opened in its place", async ({ page, context }) => {
  const core = await webVersion(context, EPISODES);
  core.answers.web_opens_ahead = true;
  await playSeries(page, core);
  // Its server has it no more.
  core.answers.auto_sources = [source("gone"), source(NEXT)];
  const files = await opened(context);
  await pastTheMiddle(page);
  await expect.poll(() => files.length).toBe(1);
  expect(offered(core).map((a) => (a.args.stream as { url: string }).url)).toEqual([`${FILMS}/gone`, `${FILMS}/${NEXT}`]);
  expect(reports(core, "gone")).toEqual([["failed", 0]]);
  await nextEpisode(page);
  expect(await page.evaluate(() => document.querySelector("video")!.src)).toBe(`${FILMS}/${NEXT}`);
});

test("what was opened and plays no more gives way to another source", async ({ page, context }) => {
  // Opened ahead, and gone when its turn comes.
  const core = await webVersion(context, { ...EPISODES, "soon-gone": { secs: 80 }, "other.wav": { secs: 80 } });
  core.answers.web_opens_ahead = true;
  await videos(page);
  await playSeries(page, core);
  core.answers.auto_sources = ({ exclude }: { exclude: string[] }) => (exclude.length ? [source("other.wav")] : [source("soon-gone")]);
  let gone = false;
  let refused = 0;
  await context.route(`${FILMS}/soon-gone`, (route) => {
    if (!gone) return route.fallback();
    refused++;
    return route.fulfill({ status: 404 });
  });
  await pastTheMiddle(page);
  await expect.poll(() => seen(page)).toContain("ahead loadeddata");
  const before = askedFor(core, "auto_sources").length;
  gone = true;
  await nextEpisode(page);
  await expect.poll(() => position(page)).toBeGreaterThan(0.2);
  expect(await page.evaluate(() => document.querySelector("video")!.src)).toBe(`${FILMS}/other.wav`);
  // It was tried first, with nobody asked for a choice before that.
  expect(refused).toBeGreaterThan(0);
  expect(reports(core, "soon-gone")).toEqual([["failed", 0]]);
  expect(askedFor(core, "auto_sources").slice(before).map((a) => a.args.exclude)).toEqual([[`${FILMS}/soon-gone`]]);
});

test("another episode than the next one doesn't play the source opened for it, which is let go of", async ({ page, context }) => {
  const core = await webVersion(context, EPISODES);
  core.answers.web_opens_ahead = true;
  await videos(page);
  await playSeries(page, core);
  await pastTheMiddle(page);
  await expect.poll(() => seen(page)).toContain("ahead loadeddata");
  await page.mouse.move(300, 300);
  await page.getByRole("button", { name: "Episodes", exact: true }).click();
  await page.getByRole("dialog", { name: "Episodes" }).getByRole("button", { name: /Part 3/ }).click();
  await expect(page).toHaveURL(/v=tt5000%3A1%3A3/);
  await expect(pause(page)).toBeVisible();
  expect(await page.evaluate(() => document.querySelector("video")!.src)).toBe(`${FILMS}/tt5000:1:3`);
  await expect.poll(() => seen(page)).toContain("ahead emptied");
});

test("with the next episode not starting by itself, only its links are gathered", async ({ page, context }) => {
  const core = await webVersion(context, EPISODES);
  core.answers.player_prefs_get = { autoNext: false };
  core.answers.web_opens_ahead = true;
  await playSeries(page, core);
  await pastTheMiddle(page);
  await expect.poll(() => askedFor(core, "prefetch_sources").length).toBe(1);
  await page.waitForTimeout(1500);
  expect(askedFor(core, "auto_sources")).toEqual([]);
  expect(offered(core)).toEqual([]);
});

test("a browser told to spare the connection opens nothing ahead", async ({ page, context }) => {
  const core = await webVersion(context, EPISODES);
  core.answers.web_opens_ahead = true;
  await page.addInitScript(() => Object.defineProperty(navigator, "connection", { value: { saveData: true } }));
  await playSeries(page, core);
  await pastTheMiddle(page);
  await expect.poll(() => askedFor(core, "prefetch_sources").length).toBe(1);
  await page.waitForTimeout(1500);
  expect(offered(core)).toEqual([]);
});
