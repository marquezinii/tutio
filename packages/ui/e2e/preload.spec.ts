import { expect, test, type BrowserContext, type Page } from "@playwright/test";
import { EPISODES, FILMS, pause, playSeries, position, series, source, toCredits, watch, webVersion, type Core } from "./web";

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
  const seen = await page.evaluate(() => (window as unknown as { seen: string[] }).seen);
  expect(seen).toEqual(["film loadeddata", "ahead loadeddata", "film emptied", "film loadeddata", "ahead emptied"]);
});

test("a film the browser never loads to its end doesn't keep the next one waiting", async ({ page, context }) => {
  const core = await webVersion(context, { ...EPISODES, "tt5000:1:1": { secs: 1200 } });
  core.answers.web_opens_ahead = true;
  core.answers.skip_segments = [{ kind: "credits", start: 700, end: 1200, sure: false }];
  const files = await opened(context);
  const seekTo = (secs: number) => page.evaluate((s) => void (document.querySelector("video")!.currentTime = s), secs);
  await playSeries(page, core);
  await expect.poll(() => core.asked.some((a) => a.cmd === "skip_segments")).toBe(true);
  await seekTo(645);
  await expect.poll(() => askedFor(core, "prefetch_sources").length).toBe(1);
  await page.waitForTimeout(1500);
  expect(files).toEqual([]);
  await seekTo(656);
  await expect.poll(() => files.length).toBe(1);
  expect(await page.evaluate(() => document.querySelector("video")!.buffered.end(0))).toBeLessThan(1100);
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
  core.answers.web_opens_ahead = ({ stream }: { stream: { url: string } }) => {
    if (stream.url.endsWith("gone")) throw "http_error: 404";
    return true;
  };
  await playSeries(page, core);
  core.answers.auto_sources = [source("gone"), source(NEXT)];
  const files = await opened(context);
  await pastTheMiddle(page);
  await expect.poll(() => files.length).toBe(1);
  expect(offered(core).map((a) => (a.args.stream as { url: string }).url)).toEqual([`${FILMS}/gone`, `${FILMS}/${NEXT}`]);
  expect(core.asked.filter((a) => a.cmd === "source_report").map((a) => (a.args.source as { stream: { url: string } }).stream.url)).toContain(`${FILMS}/gone`);
});

test("what was opened and plays no more gives way to another source", async ({ page, context }) => {
  // Opened by the core, and gone when its turn comes.
  const core = await webVersion(context, { ...EPISODES, "other.wav": { secs: 80 } });
  core.answers.web_opens_ahead = true;
  await playSeries(page, core);
  const ready = source("soon-gone");
  core.answers.auto_sources = ({ exclude }: { exclude: string[] }) => (exclude.length ? [source("other.wav")] : [ready]);
  let gone = false;
  await context.route(`${FILMS}/soon-gone`, (route) => {
    if (gone) return route.fulfill({ status: 404 });
    return route.fulfill({ status: 200, contentType: "audio/wav", body: Buffer.from("UklGRg==", "base64") });
  });
  await pastTheMiddle(page);
  await expect.poll(() => offered(core).length).toBeGreaterThan(0);
  gone = true;
  await nextEpisode(page);
  await expect.poll(() => position(page)).toBeGreaterThan(0.2);
  expect(await page.evaluate(() => document.querySelector("video")!.src)).toBe(`${FILMS}/other.wav`);
});

test("another episode than the next one doesn't play the source opened for it", async ({ page, context }) => {
  const core = await webVersion(context, EPISODES);
  core.answers.web_opens_ahead = true;
  const files = await opened(context);
  await playSeries(page, core);
  await pastTheMiddle(page);
  await expect.poll(() => files.length).toBe(1);
  await page.goBack();
  await expect(page).toHaveURL(/\/detail\//);
  await watch(page, series());
  await expect(pause(page)).toBeVisible();
  expect(await page.evaluate(() => document.querySelector("video")!.src)).toBe(`${FILMS}/tt5000:1:1`);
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
