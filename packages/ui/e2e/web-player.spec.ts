import { readFileSync } from "node:fs";
import { expect, test } from "@playwright/test";
import { EPISODES, FILMS, pause, playSeries, position, source, toCredits, upNext, watch, webVersion } from "./web";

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

// An HLS source whose address doesn't end in .m3u8 (a link through an add-on's own server).
test("a playlist whose address doesn't say so plays", async ({ page, context }) => {
  const segment = readFileSync(new URL("./fixtures/tone.mpegts", import.meta.url));
  const list = `#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-TARGETDURATION:4\n#EXT-X-PLAYLIST-TYPE:VOD\n${`#EXT-X-DISCONTINUITY\n#EXTINF:4.0,\n${FILMS}/segment\n`.repeat(30)}#EXT-X-ENDLIST\n`;
  const core = await webVersion(context, {
    "play/abc": { cors: true, whole: true, body: list, type: "text/plain" },
    segment: { cors: true, whole: true, body: segment, type: "video/mp2t" },
  });
  core.answers.auto_sources = ({ exclude }: { exclude: string[] }) => (exclude.length ? [] : [source("play/abc")]);
  // A browser with no HLS of its own (Firefox, an older Chrome): the `<video>` makes nothing of
  // the list, as here, where only the page's own request gets it.
  await page.addInitScript(() => {
    const can = HTMLMediaElement.prototype.canPlayType;
    HTMLMediaElement.prototype.canPlayType = function (type) {
      return /mpegurl/i.test(type) ? "" : can.call(this, type);
    };
  });
  await context.route(`${FILMS}/play/abc`, (route) =>
    route.request().resourceType() === "media" ? route.fulfill({ contentType: "text/plain", body: "" }) : route.fallback(),
  );
  await watch(page);
  await expect(pause(page)).toBeVisible({ timeout: 10_000 });
  await expect.poll(() => position(page)).toBeGreaterThan(0.3);
});
