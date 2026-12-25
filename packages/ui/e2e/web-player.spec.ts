import { readFileSync } from "node:fs";
import { expect, test, type BrowserContext, type Page } from "@playwright/test";
import { EPISODES, FILMS, pause, playSeries, position, source, toCredits, upNext, watch, webVersion, type Film } from "./web";

// The web version's own player (src/lib/webPlayer.ts), from the player screen: what a `<video>`
// does differently from the apps' players. Its sound modes: webSound.spec.ts.

test.describe("at the end of an episode", () => {
  test("a click or Space during the countdown doesn't start it over", async ({ page, context }) => {
    const core = await webVersion(context, EPISODES);
    await playSeries(page, core);
    await toCredits(page);
    await page.keyboard.press("ArrowRight");
    await expect(upNext(page)).toBeVisible();
    await page.keyboard.press("k");
    await page.mouse.click(400, 300);
    await page.waitForTimeout(600);
    expect(await position(page)).toBeGreaterThan(79);
    await expect(upNext(page)).toBeVisible();
  });

  test("going back from it plays on from there", async ({ page, context }) => {
    const core = await webVersion(context, EPISODES);
    await playSeries(page, core);
    await toCredits(page);
    await page.keyboard.press("ArrowRight");
    await expect(upNext(page)).toBeVisible();
    await page.keyboard.press("Shift+ArrowLeft");
    await expect(upNext(page)).toHaveCount(0);
    await expect.poll(() => position(page)).toBeGreaterThan(20.5);
    expect(await position(page)).toBeLessThan(40);
    await expect(pause(page)).toBeVisible();
  });
});

test("the subtitle chosen is the only one on, whatever the browser would pick", async ({ page, context }) => {
  const core = await webVersion(context, { "a.wav": {} });
  const vtt = "WEBVTT\n\n00:10.000 --> 00:12.000\nHello\n";
  core.answers.web_subtitles = ["eng", "por", "spa"].map((lang) => ({ lang, title: lang, select: lang === "spa", vtt }));
  await watch(page);
  await expect(pause(page)).toBeVisible();
  await page.waitForTimeout(500);
  expect(await page.evaluate(() => [...document.querySelector("video")!.textTracks].map((t) => t.mode))).toEqual(["disabled", "disabled", "showing"]);
});

test("a subtitle delay holds for a subtitle chosen after it", async ({ page, context }) => {
  const core = await webVersion(context, { "a.wav": {} });
  const vtt = "WEBVTT\n\n00:10.000 --> 00:12.000\nHello\n";
  core.answers.web_subtitles = [
    { lang: "eng", title: "One", select: true, vtt },
    { lang: "spa", title: "Two", select: false, vtt },
  ];
  await watch(page);
  await expect(pause(page)).toBeVisible();
  const starts = () => page.evaluate(() => [...document.querySelector("video")!.textTracks].map((t) => (t.mode === "showing" ? t.cues?.[0]?.startTime : null)));
  await expect.poll(starts).toEqual([10, null]);
  for (let i = 0; i < 5; i++) await page.keyboard.press("x");
  await expect.poll(starts).toEqual([10.5, null]);
  await page.getByRole("button", { name: "Audio & subtitles" }).click();
  await page.getByRole("menuitemradio", { name: /Spanish/ }).click();
  await expect.poll(starts).toEqual([null, 10.5]);
});

test("without internet the film says so, and goes on from there once there is", async ({ page, context }) => {
  const films: Record<string, Film> = { "a.wav": {} };
  await webVersion(context, films);
  await watch(page);
  await expect(pause(page)).toBeVisible();
  await page.keyboard.press("5");
  await expect.poll(() => position(page)).toBeGreaterThan(300);
  // It drops, and what comes next of the film doesn't arrive (all of this one already did).
  delete films["a.wav"];
  await context.setOffline(true);
  await page.evaluate(() => {
    const video = document.querySelector("video")!;
    Object.defineProperty(video, "error", { value: { code: MediaError.MEDIA_ERR_NETWORK, message: "" }, configurable: true });
    video.dispatchEvent(new Event("error"));
  });
  const notice = page.getByRole("alert");
  await expect(notice).toContainText("You're offline. Connect to the internet and try again.");
  await expect(notice.getByRole("button", { name: "Try again" })).toBeVisible();
  await expect(notice).not.toContainText("Get the app");
  films["a.wav"] = {};
  await context.setOffline(false);
  await expect(notice).toHaveCount(0);
  await expect(pause(page)).toBeVisible();
  await expect.poll(() => position(page)).toBeGreaterThan(295);
});

test("the system's own controls know the episode and work on it", async ({ page, context }) => {
  // What the page hands to the system, as the system would use it.
  await page.addInitScript(() => {
    const given = ((window as unknown as { system: Record<string, unknown> }).system = {});
    const set = navigator.mediaSession.setActionHandler.bind(navigator.mediaSession);
    navigator.mediaSession.setActionHandler = (action, handler) => (Object.assign(given, { [action]: handler }), set(action, handler));
  });
  const press = (action: string, details = {}) =>
    page.evaluate(([a, d]) => (window as unknown as { system: Record<string, (d: unknown) => void> }).system[a as string]?.(d), [action, details] as const);
  const shown = () => page.evaluate(() => [navigator.mediaSession.metadata?.title, navigator.mediaSession.metadata?.artist]);
  const core = await webVersion(context, EPISODES);
  await playSeries(page, core);
  expect(await shown()).toEqual(["S1 E1 · Part 1", "Long Show"]);
  await press("seekto", { seekTime: 40 });
  await expect.poll(() => position(page)).toBeGreaterThan(39);
  await press("pause");
  await expect(page.getByRole("button", { name: "Play", exact: true })).toBeVisible();
  await press("pause");
  await expect(page.getByRole("button", { name: "Play", exact: true })).toBeVisible();
  await press("play");
  await expect(pause(page)).toBeVisible();
  await press("nexttrack");
  await expect.poll(shown).toEqual(["S1 E2 · Part 2", "Long Show"]);
  await page.keyboard.press("Escape");
  await expect.poll(shown).toEqual([undefined, undefined]);
});

/** Two minutes of a tone, as an HLS playlist and the only piece it is made of. */
const segment = readFileSync(new URL("./fixtures/tone.mpegts", import.meta.url));
const list = `#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-TARGETDURATION:4\n#EXT-X-PLAYLIST-TYPE:VOD\n${`#EXT-X-DISCONTINUITY\n#EXTINF:4.0,\n${FILMS}/segment\n`.repeat(30)}#EXT-X-ENDLIST\n`;
const hls = (path: string, body = list): Record<string, Film> => ({
  [path]: { cors: true, whole: true, body, type: "application/vnd.apple.mpegurl" },
  segment: { cors: true, whole: true, body: segment, type: "video/mp2t" },
});

/** What this browser says of HLS: "" as Firefox and an older Chrome do, "maybe" as a newer one. */
const saysOfHls = (page: Page, answer: "" | "maybe") =>
  page.addInitScript((answer) => {
    const can = HTMLMediaElement.prototype.canPlayType;
    HTMLMediaElement.prototype.canPlayType = function (type) {
      return /mpegurl/i.test(type) ? answer : can.call(this, type);
    };
  }, answer);

/** The `<video>` makes nothing of the list at `path`; the page's own request gets it. */
const onlyForThePage = (context: BrowserContext, path: string) =>
  context.route(`${FILMS}/${path}`, (route) =>
    route.request().resourceType() === "media" ? route.fulfill({ contentType: "text/plain", body: "" }) : route.fallback(),
  );

// An HLS source whose address doesn't end in .m3u8 (a link through an add-on's own server).
test("a playlist whose address doesn't say so plays", async ({ page, context }) => {
  const core = await webVersion(context, hls("play/abc"));
  core.answers.auto_sources = ({ exclude }: { exclude: string[] }) => (exclude.length ? [] : [source("play/abc")]);
  await saysOfHls(page, "");
  await onlyForThePage(context, "play/abc");
  await watch(page);
  await expect(pause(page)).toBeVisible({ timeout: 10_000 });
  await expect.poll(() => position(page)).toBeGreaterThan(0.3);
});

test("a playlist the browser says it plays, and doesn't, plays", async ({ page, context }) => {
  const core = await webVersion(context, hls("film.m3u8"));
  core.answers.auto_sources = ({ exclude }: { exclude: string[] }) => (exclude.length ? [] : [source("film.m3u8")]);
  await saysOfHls(page, "maybe");
  await onlyForThePage(context, "film.m3u8");
  await watch(page);
  await expect(pause(page)).toBeVisible({ timeout: 10_000 });
  await expect.poll(() => position(page)).toBeGreaterThan(0.3);
});

test("a playlist that is dead is given up, each way tried once", async ({ page, context }) => {
  const core = await webVersion(context, {});
  core.answers.auto_sources = ({ exclude }: { exclude: string[] }) => (exclude.length ? [] : [source("film.m3u8")]);
  await saysOfHls(page, "maybe");
  let asked = 0;
  page.on("request", (r) => void (r.url() === `${FILMS}/film.m3u8` && asked++));
  await watch(page);
  await expect(page.getByRole("alert")).toBeVisible({ timeout: 10_000 });
  expect(asked).toBe(2);
});

test("a playlist's own subtitles are off until chosen, and one is on at a time", async ({ page, context }) => {
  const track = (name: string, lang: string, on: string) =>
    `#EXT-X-MEDIA:TYPE=SUBTITLES,GROUP-ID="s",NAME="${name}",LANGUAGE="${lang}",DEFAULT=${on},AUTOSELECT=${on},URI="${FILMS}/${lang}.m3u8"\n`;
  const master = `#EXTM3U\n${track("English", "en", "YES")}${track("Deutsch", "de", "NO")}#EXT-X-STREAM-INF:BANDWIDTH=100000,CODECS="mp4a.40.2",SUBTITLES="s"\n${FILMS}/sound.m3u8\n`;
  const lines = `#EXTM3U\n#EXT-X-TARGETDURATION:120\n#EXT-X-PLAYLIST-TYPE:VOD\n#EXT-X-DISCONTINUITY\n#EXTINF:120.0,\n${FILMS}/lines.vtt\n#EXT-X-ENDLIST\n`;
  const vtt = "WEBVTT\n\n00:00.000 --> 01:50.000\nHello\n";
  const core = await webVersion(context, {
    ...hls("film.m3u8", master),
    ...hls("sound.m3u8"),
    ...hls("en.m3u8", lines),
    ...hls("de.m3u8", lines),
    "lines.vtt": { cors: true, whole: true, body: vtt, type: "text/vtt" },
  });
  core.answers.auto_sources = ({ exclude }: { exclude: string[] }) => (exclude.length ? [] : [source("film.m3u8")]);
  // The add-ons' subtitle comes well after the playlist's own.
  let answer!: () => void;
  const late = new Promise<void>((resolve) => (answer = resolve));
  core.answers.web_subtitles = async () => (await late, [{ lang: "spa", title: "Add-on", select: false, vtt }]);
  await saysOfHls(page, "");
  await watch(page);
  await expect(pause(page)).toBeVisible({ timeout: 10_000 });
  const on = () => page.evaluate(() => [...document.querySelector("video")!.textTracks].filter((t) => t.mode === "showing").map((t) => t.label));
  const pick = async (name: RegExp) => {
    await page.getByRole("button", { name: "Audio & subtitles" }).click();
    await page.getByRole("menuitemradio", { name }).click();
  };
  await page.waitForTimeout(500);
  expect(await on()).toEqual([]);
  await pick(/German/);
  await expect.poll(on).toEqual(["Deutsch"]);
  await expect.poll(() => page.evaluate(() => [...document.querySelector("video")!.textTracks].find((t) => t.mode === "showing")?.cues?.[0]?.startTime)).toBe(0);
  await page.keyboard.press("x");
  await expect.poll(() => page.evaluate(() => [...document.querySelector("video")!.textTracks].find((t) => t.mode === "showing")?.cues?.[0]?.startTime)).toBe(0.1);
  answer();
  await expect.poll(() => page.evaluate(() => document.querySelector("video")!.textTracks.length)).toBe(3);
  await page.waitForTimeout(500);
  expect(await on()).toEqual(["Deutsch"]);
  await pick(/Spanish/);
  await expect.poll(on).toEqual(["Add-on"]);
  await pick(/English/);
  await expect.poll(on).toEqual(["English"]);
  await pick(/^Off$/);
  await expect.poll(on).toEqual([]);
});
