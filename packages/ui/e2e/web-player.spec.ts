import { readFileSync } from "node:fs";
import { expect, test, type BrowserContext, type Page } from "@playwright/test";
import { drop, EPISODES, FILMS, MOVIE, pause, playSeries, position, saved, source, toCredits, upNext, watch, webVersion, type Film } from "./web";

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

// An iPhone's full screen is the system's, with a subtitle menu of its own that only says so by
// switching the tracks.
test("a subtitle turned off in the system's own player stays off as others arrive", async ({ page, context }) => {
  const core = await webVersion(context, { "a.wav": {} });
  const vtt = "WEBVTT\n\n00:00.000 --> 05:00.000\nHello\n";
  const film = source("a.wav");
  core.answers.auto_sources = [{ ...film, stream: { ...film.stream, subtitles: [{ url: `${FILMS}/a.srt`, lang: "eng" }] } }];
  let answer!: () => void;
  const late = new Promise<void>((resolve) => (answer = resolve));
  core.answers.web_subtitles = async ({ videoId }: { videoId: string | null }) =>
    videoId ? (await late, [{ lang: "eng", title: "Add-on", select: true, vtt }]) : [{ lang: "eng", title: "Own", select: true, vtt }];
  await watch(page);
  await expect(pause(page)).toBeVisible();
  const modes = () => page.evaluate(() => [...document.querySelector("video")!.textTracks].map((t) => t.mode));
  await expect.poll(modes).toEqual(["showing"]);
  // For a second after a new track, a change is the browser's own.
  await page.waitForTimeout(1200);
  await page.evaluate(() => void (document.querySelector("video")!.textTracks[0].mode = "disabled"));
  await page.getByRole("button", { name: "Audio & subtitles" }).click();
  await expect(page.getByRole("menuitemradio", { name: /^Off$/ })).toHaveAttribute("aria-checked", "true");
  answer();
  await expect.poll(async () => (await modes()).length).toBe(2);
  await page.waitForTimeout(300);
  expect(await modes()).toEqual(["disabled", "disabled"]);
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

/** From where to where the subtitle's (red) letters can be read, in pixels up from the window's
 * bottom. Behind the controls they are too dark. */
async function letters(page: Page): Promise<[number, number]> {
  const shot = (await page.screenshot()).toString("base64");
  return page.evaluate(async (shot) => {
    const image = await createImageBitmap(new Blob([Uint8Array.from(atob(shot), (c) => c.charCodeAt(0))]));
    const canvas = new OffscreenCanvas(image.width, image.height).getContext("2d")!;
    canvas.drawImage(image, 0, 0);
    const { data, width, height } = canvas.getImageData(0, 0, image.width, image.height);
    const rows = [...Array(height).keys()].filter((y) => {
      for (let i = y * width * 4; i < (y + 1) * width * 4; i += 4) if (data[i] > 100 && data[i + 1] < 40 && data[i + 2] < 40) return true;
      return false;
    });
    return [height - rows[rows.length - 1] - 1, height - rows[0]];
  }, shot);
}

test("a subtitle is as tall as in the apps, and clear of the controls while they are up", async ({ page, context }) => {
  const core = await webVersion(context, { "a.wav": {} });
  core.answers.player_prefs_get = { subColor: "#FF0000" };
  // The first is long enough to take more lines on a narrow screen; the second goes at the top.
  const vtt = "WEBVTT\n\n00:00.000 --> 05:00.000\nHHHHHHHHH HHHHHHHHH HHHHHHHHH\nHHHHHHHHH\n\n05:00.000 --> 10:00.000 line:0\nH\n";
  core.answers.web_subtitles = [{ lang: "eng", title: "One", select: true, vtt }];
  const controls = page.locator(".ui.visible .bottom .seekbar");
  const up = async () => page.viewportSize()!.height - ((await controls.boundingBox())?.y ?? 0);
  const lowest = async () => (await letters(page))[0];

  await page.setViewportSize({ width: 1920, height: 1080 });
  await watch(page);
  await expect(pause(page)).toBeVisible();
  await page.keyboard.press("k");
  for (const size of [{ width: 1920, height: 1080 }, { width: 390, height: 780 }, { width: 900, height: 450 }]) {
    await page.setViewportSize(size);
    await expect.poll(lowest, { message: `${size.width}x${size.height}` }).toBeGreaterThan(await up());
  }
  // The controls go: back to the bottom. And up again with them.
  await page.keyboard.press("k");
  await expect(controls).toHaveCount(0);
  await expect.poll(lowest).toBeLessThan(450 * 0.05);
  await page.keyboard.press("k");
  await expect.poll(lowest).toBeGreaterThan(await up());

  // A capital at 5.3% of the window's smaller side, as mpv and Android draw it.
  await page.setViewportSize({ width: 1920, height: 1080 });
  await page.keyboard.press("6");
  await page.keyboard.press("k");
  await expect(controls).toHaveCount(0);
  await expect.poll(lowest).toBeGreaterThan(1000);
  const [low, high] = await letters(page);
  expect((high - low) / 1080).toBeGreaterThan(0.03);
  expect((high - low) / 1080).toBeLessThan(0.05);
});

// Seamless Failover (docs/seamless-failover.md).
test.describe("another source takes over", () => {
  const PICTURE = { body: readFileSync(new URL("./fixtures/picture.webm", import.meta.url)), type: "video/webm" };

  test("the last picture stays until the next one has its own, at the same moment", async ({ page, context }) => {
    let answer!: () => void;
    const late = new Promise<void>((resolve) => (answer = resolve));
    await webVersion(context, { "a.webm": PICTURE, "b.webm": { ...PICTURE, after: late } });
    await watch(page);
    await expect(pause(page)).toBeVisible();
    await page.keyboard.press("5");
    await expect.poll(() => position(page)).toBeGreaterThan(75.5);
    const last = page.locator("canvas.web-player-last");
    await expect(last).toHaveCount(0);
    const at = await position(page);
    await drop(page);
    await expect(last).toBeVisible();
    // It covers what the film covered.
    const box = (sel: string) => page.locator(sel).boundingBox();
    expect(await box("canvas.web-player-last")).toEqual(await box("video"));
    answer();
    await expect(page.getByRole("status").filter({ hasText: "New source: Films · 720p" })).toBeVisible();
    await expect(last).toHaveCount(0);
    expect(await position(page)).toBeGreaterThanOrEqual(at - 1);
    expect(await position(page)).toBeLessThan(at + 6);
    await expect(pause(page)).toBeVisible();
  });

  test("the picture of a film that was left behind goes with the player", async ({ page, context }) => {
    await webVersion(context, { "a.webm": PICTURE, "b.webm": { ...PICTURE, after: new Promise(() => {}) } });
    await watch(page);
    await expect(pause(page)).toBeVisible();
    await drop(page);
    await expect(page.locator("canvas.web-player-last")).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page).toHaveURL(/\/detail\//);
    await expect(page.locator("canvas.web-player-last")).toHaveCount(0);
  });

  test("the next episode opens with nothing of the last one on the screen", async ({ page, context }) => {
    const core = await webVersion(context, { "tt5000:1:1": PICTURE, "tt5000:1:2": PICTURE });
    await playSeries(page, core);
    await page.evaluate(() => {
      const seen = window as unknown as { lasts: number };
      seen.lasts = 0;
      new MutationObserver(() => (seen.lasts += document.querySelectorAll("canvas.web-player-last").length)).observe(document.body, { childList: true, subtree: true });
    });
    await page.mouse.move(300, 300);
    await page.getByRole("button", { name: "Next episode", exact: true }).click();
    await expect(page).toHaveURL(/v=tt5000%3A1%3A2/);
    await expect(pause(page)).toBeVisible();
    await expect.poll(() => position(page)).toBeGreaterThan(0.2);
    expect(await page.evaluate(() => (window as unknown as { lasts: number }).lasts)).toBe(0);
  });

  test("with only a source that starts over, it plays from there, says so and the place is kept", async ({ page, context }) => {
    const core = await webVersion(context, { "whole.wav": { whole: true } });
    core.answers.auto_sources = ({ exclude }: { exclude: string[] }) => (exclude.length ? [] : [source("whole.wav")]);
    core.answers.progress_get = { videoId: MOVIE.id, metaId: MOVIE.id, metaType: "movie", name: MOVIE.name, positionSecs: 300, durationSecs: 600, updatedAt: 5, stream: null };
    await watch(page);
    await expect(page.getByRole("status").filter({ hasText: "This source only plays from the start" })).toBeVisible();
    await expect(pause(page)).toBeVisible();
    await expect.poll(() => position(page)).toBeGreaterThan(1);
    expect(await position(page)).toBeLessThan(60);
    await page.keyboard.press("Escape");
    await expect(page).toHaveURL(/\/detail\//);
    expect(saved(core)).toEqual([]);
  });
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

test("the technical panel says what the browser knows of the film, and nothing it doesn't", async ({ page, context }) => {
  const core = await webVersion(context, hls("film.m3u8"));
  core.answers.auto_sources = ({ exclude }: { exclude: string[] }) => (exclude.length ? [] : [source("film.m3u8")]);
  await saysOfHls(page, "");
  await watch(page);
  await expect(pause(page)).toBeVisible({ timeout: 10_000 });
  await page.keyboard.press("i");
  const panel = page.getByRole("region", { name: "Playback diagnostics" });
  await expect(panel).toContainText("· hls");
  await expect(panel).toContainText(/Connection\s*[\d.,]+ Mbps/);
  await expect(panel).toContainText(/Loaded ahead\s*[\d.,]+ s/);
  await expect(panel.getByText("Decoded by")).toHaveCount(0);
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

// The browser's own HLS was tried already: a quality that is gone leaves the others to hls.js.
test("a playlist only hls.js plays gets past a quality that is gone", async ({ page, context }) => {
  const quality = (name: string, bits: number) => `#EXT-X-STREAM-INF:BANDWIDTH=${bits},CODECS="mp4a.40.2"\n${FILMS}/${name}.m3u8\n`;
  const core = await webVersion(context, { ...hls("film.m3u8", `#EXTM3U\n${quality("gone", 200000)}${quality("sound", 100000)}`), ...hls("sound.m3u8") });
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

// The first mode has the film loaded again in a way that lets its sound be shaped: a wait, and not
// the connection's (Smart Buffer, src/lib/player/buffer.ts).
test("picking a sound mode says nothing of the connection", async ({ page, context }) => {
  await webVersion(context, { "a.wav": { cors: true } });
  await watch(page);
  await expect(pause(page)).toBeVisible();
  // Past the opening, whose waits never count.
  await expect.poll(() => position(page), { timeout: 15_000 }).toBeGreaterThan(5.5);
  // The film stops for data, and 6 s more come: after a first stop of its own that is enough to go on
  // (4 s), after a second one it isn't (10 s).
  const standsStill = async () => {
    await page.evaluate(() => {
      const video = document.querySelector("video")!;
      let end = video.currentTime;
      Object.defineProperty(video, "buffered", { configurable: true, value: { length: 1, start: () => 0, end: () => end } });
      Object.defineProperty(video, "networkState", { configurable: true, value: video.NETWORK_LOADING });
      video.dispatchEvent(new Event("waiting"));
      end += 6;
    });
    await page.waitForTimeout(1000);
    return page.evaluate(() => document.querySelector("video")!.playbackRate === 0);
  };
  await page.getByRole("button", { name: "Audio & subtitles" }).click();
  await page.getByRole("menuitemradio", { name: "Night" }).click();
  await expect.poll(() => page.evaluate(() => document.querySelector("video")!.crossOrigin)).toBe("anonymous");
  const before = await position(page);
  await expect.poll(() => position(page), { timeout: 10_000 }).toBeGreaterThan(before + 5.5);
  expect(await standsStill()).toBe(false);
  expect(await standsStill()).toBe(true);
});
