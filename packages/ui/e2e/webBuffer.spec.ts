import { expect, test, type Page } from "@playwright/test";
import { readFileSync } from "node:fs";
import { createServer, type Server } from "node:http";
import type { AddressInfo } from "node:net";
import { source, watch, webVersion } from "./web";

// Smart Buffer in the browser version's player (src/lib/webPlayer.ts), in a real browser: films from
// a server that sends as much as the test lets it. How much to ask for is `player/buffer.test.ts`.

/** A film of sound: 10 minutes at 176 KB a second, silent. */
const PER_SEC = 176_400;
const SECS = 600;
const HEAD = Buffer.alloc(44);
HEAD.write("RIFF", 0);
HEAD.writeUInt32LE(36 + SECS * PER_SEC, 4);
HEAD.write("WAVEfmt ", 8);
HEAD.writeUInt32LE(16, 16);
HEAD.writeUInt16LE(1, 20);
HEAD.writeUInt16LE(2, 22);
HEAD.writeUInt32LE(44_100, 24);
HEAD.writeUInt32LE(PER_SEC, 28);
HEAD.writeUInt16LE(4, 32);
HEAD.writeUInt16LE(16, 34);
HEAD.write("data", 36);
HEAD.writeUInt32LE(SECS * PER_SEC, 40);
/** The same film with 20 s' worth of bytes more at its start. Chromium guesses how far a film is loaded
 * from its bytes, as if each second took as many: here, as in any film whose start is heavier than
 * the rest, it says some 20 s too much. */
const JUNK = Buffer.alloc(32_768);
JUNK.write("JUNK", 0);
JUNK.writeUInt32LE(JUNK.length - 8, 4);
const HEAVY = Buffer.concat([HEAD.subarray(0, 36), ...Array.from({ length: Math.round((20 * PER_SEC) / JUNK.length) }, () => JUNK), HEAD.subarray(36)]);
const PIECE = readFileSync(new URL("./fixtures/tone.mpegts", import.meta.url));

let server: Server;
let at = "";
/** How many seconds of the film may leave the server. */
let upTo = 0;
/** The pieces of the playlist asked for. */
let pieces = new Set<string>();

test.beforeAll(async () => {
  server = createServer(async (req, res) => {
    const path = req.url ?? "";
    // fickle.wav: the page may ask for it, and then not read it (as in webSound.spec.ts).
    if (path !== "/fickle.wav" || req.headers.range === "bytes=0-1") res.setHeader("Access-Control-Allow-Origin", "*");
    res.setHeader("Access-Control-Allow-Headers", "Range");
    if (req.method === "OPTIONS") return res.writeHead(204).end();
    if (path.endsWith(".m3u8")) {
      // A piece the server says it lacks leaves a hole of a second and a half after each.
      const lacks = path.startsWith("/holes") ? "#EXT-X-DISCONTINUITY\n#EXT-X-GAP\n#EXTINF:1.5,\n/none\n" : "";
      const list = Array.from({ length: 100 }, (_, i) => `#EXT-X-DISCONTINUITY\n#EXTINF:4.0,\n/piece${i}.mpegts\n${lacks}`).join("");
      return res.writeHead(200, { "Content-Type": "application/vnd.apple.mpegurl" }).end(`#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-TARGETDURATION:4\n#EXT-X-PLAYLIST-TYPE:VOD\n${list}#EXT-X-ENDLIST\n`);
    }
    if (path.endsWith(".mpegts")) {
      pieces.add(path);
      return res.writeHead(200, { "Content-Type": "video/mp2t" }).end(PIECE);
    }
    const head = path === "/heavy.wav" ? HEAVY : HEAD;
    const length = head.length + SECS * PER_SEC;
    const from = Number(req.headers.range?.match(/bytes=(\d+)-/)?.[1] ?? 0);
    res.writeHead(206, { "Content-Type": "audio/wav", "Accept-Ranges": "bytes", "Content-Range": `bytes ${from}-${length - 1}/${length}`, "Content-Length": length - from });
    let sent = from;
    if (sent < head.length) {
      res.write(head.subarray(sent));
      sent = head.length;
    }
    while (sent < length && !res.destroyed) {
      const now = Math.min(65_536, head.length + upTo * PER_SEC - sent, length - sent);
      if (now <= 0) await new Promise((r) => setTimeout(r, 20));
      else {
        sent += now;
        // Given up on (a jump, the end of a test), it never drains.
        if (!res.write(Buffer.alloc(now))) while (res.writableNeedDrain && !res.destroyed) await new Promise((r) => setTimeout(r, 5));
      }
    }
    res.end();
  });
  await new Promise<void>((r) => server.listen(0, "127.0.0.1", r));
  at = `http://127.0.0.1:${(server.address() as AddressInfo).port}`;
});
test.afterAll(() => {
  server.closeAllConnections();
  return new Promise((r) => server.close(r));
});

interface Harness {
  events: { type: string; name?: string; value?: unknown }[];
  player: typeof import("../src/lib/webPlayer");
}
declare const harness: Harness;

/** The player's module on a page of this site without the app (as in webSound.spec.ts). */
async function open(page: Page, file: string, secs = 6) {
  upTo = secs;
  pieces = new Set();
  await page.goto("/src/app.css");
  await page.setContent("<button>here</button>");
  await page.evaluate(async () => {
    const load = (path: string) => import(/* @vite-ignore */ path);
    const [player, events] = await Promise.all([load("/src/lib/webPlayer.ts"), load("/src/lib/webEvents.ts")]);
    const heard: Harness["events"] = [];
    events.webListen("player", (e: { payload: Harness["events"][number] }) => heard.push(e.payload));
    player.playerWorker(async (cmd: string) => (cmd === "web_sound" ? { voiceDb: 0, restDb: 0, rest: null, surround: null } : null));
    Object.assign(globalThis, { harness: { events: heard, player } });
  });
  await page.getByRole("button").click();
  await page.evaluate((url) => harness.player.webPlay({ url, behaviorHints: {} } as never, null, null, null).then(() => {}), `${at}${file}`);
}
/** This browser may play HLS by itself; only hls.js can be told how far to load. */
const throughHlsJs = (page: Page) =>
  page.addInitScript(() => {
    const can = HTMLMediaElement.prototype.canPlayType;
    HTMLMediaElement.prototype.canPlayType = function (type) {
      return type.includes("mpegurl") ? "" : can.call(this, type);
    };
  });
const set = (page: Page, name: string, value: string) => page.evaluate(([n, v]) => harness.player.webSet(n, v), [name, value] as const);
const ask = (page: Page, ahead: string, wait: number) => set(page, "buffer", JSON.stringify({ ahead, wait }));
const film = (page: Page) =>
  page.evaluate(() => {
    const v = document.querySelector("video")!;
    const told = (name: string) => harness.events.filter((e) => e.name === name).at(-1)?.value;
    return { pos: v.currentTime, rate: v.playbackRate, waiting: told("paused-for-cache"), paused: told("pause") };
  });
/** Mid-film: the opening waits too. */
const stopped = (page: Page) =>
  expect
    .poll(async () => {
      const { pos, waiting } = await film(page);
      return pos > 3 && waiting;
    }, { timeout: 20_000 })
    .toBe(true);
/** For `ms`, not a hair: whoever counts how long the film stands still starts over when it moves. The
 * clock may still settle at first, by less than a frame. */
async function standsStill(page: Page, ms: number) {
  await page.waitForTimeout(300);
  const before = await film(page);
  expect(before.rate).toBe(0);
  await page.waitForTimeout(ms);
  expect(await film(page)).toEqual(before);
  return before;
}
const goesOn = async (page: Page, from: number) => {
  await expect.poll(async () => (await film(page)).pos, { timeout: 10_000 }).toBeGreaterThan(from + 0.2);
  await expect.poll(async () => (await film(page)).waiting).toBe(false);
};

test("a film that stopped waits for as much as it is asked to, and says one stop", async ({ page }) => {
  await open(page, "/film.wav");
  await stopped(page);
  // Asked for at the very stop, as the page does.
  await ask(page, "more", 4);
  upTo += 2;
  const { pos, waiting, paused } = await standsStill(page, 1500);
  expect([waiting, paused]).toEqual([true, false]);
  upTo += 30;
  await goesOn(page, pos);
  expect((await film(page)).rate).toBe(1);
  const waits = await page.evaluate(() => harness.events.filter((e) => e.name === "paused-for-cache").map((e) => e.value));
  // From the first picture on: the opening may wait too.
  expect(waits.slice(waits.indexOf(false)).filter((on, i, all) => on !== all[i - 1])).toEqual([false, true, false]);
});

test("told that it waited long enough, it goes on with what there is, at the speed picked", async ({ page }) => {
  await open(page, "/film.wav");
  await ask(page, "most", 10);
  await stopped(page);
  await set(page, "speed", "1.5");
  upTo += 3;
  const { pos } = await standsStill(page, 1000);
  await ask(page, "most", 1);
  await goesOn(page, pos);
  expect((await film(page)).rate).toBe(1.5);
});

test("a pause in the middle of the wait is the person's", async ({ page }) => {
  await open(page, "/film.wav");
  await ask(page, "most", 10);
  await stopped(page);
  await page.evaluate(() => harness.player.webCommand(["cycle", "pause"]));
  await expect.poll(async () => (await film(page)).paused).toBe(true);
  upTo += 30;
  const { pos } = await film(page);
  await page.waitForTimeout(1000);
  // Enough came, and it stays paused.
  expect((await film(page)).pos).toBe(pos);
  await page.evaluate(() => harness.player.webCommand(["cycle", "pause"]));
  await goesOn(page, pos);
});

test("a jump in the middle of the wait ends it", async ({ page }) => {
  await open(page, "/film.wav");
  await ask(page, "most", 10);
  await stopped(page);
  await standsStill(page, 500);
  await page.evaluate(() => harness.player.webCommand(["seek", "1", "absolute"]));
  await goesOn(page, 1);
  expect((await film(page)).pos).toBeLessThan(5);
  expect((await film(page)).rate).toBe(1);
});

test("a sound mode picked in the middle of the wait, that the film can't have, doesn't leave it standing", async ({ page }) => {
  await open(page, "/fickle.wav");
  await ask(page, "most", 10);
  await stopped(page);
  await set(page, "speed", "1.5");
  const { pos } = await standsStill(page, 500);
  await set(page, "sound-mode", "night");
  // It is loaded again as it was, without the mode.
  expect(await page.evaluate(() => harness.events.filter((e) => e.name === "sound-available").map((e) => e.value))).toEqual([false, true, false]);
  expect((await film(page)).rate).toBe(1.5);
  upTo += 30;
  await goesOn(page, pos);
  expect((await film(page)).rate).toBe(1.5);
});

test("a jump to where nothing is loaded is a wait too, also where the browser doesn't say so again", async ({ page }) => {
  await open(page, "/film.wav");
  // Firefox, in the middle of a wait.
  await page.evaluate(() => document.addEventListener("waiting", (e) => (e.target as HTMLVideoElement).seeking && e.stopImmediatePropagation(), true));
  await ask(page, "most", 10);
  await stopped(page);
  await standsStill(page, 500);
  await page.evaluate(() => harness.player.webCommand(["seek", "300", "absolute"]));
  await page.waitForTimeout(1000);
  // Told that it goes on, the page would wait for it for ever.
  expect((await film(page)).waiting).toBe(true);
  upTo = 330;
  await goesOn(page, 300);
  expect((await film(page)).rate).toBe(1);
});

/** As Firefox does with a plain file: of a film that stopped for data it says nothing at all, not even
 * once it goes on, and it would be ready to play. */
const saysNothing = (page: Page) =>
  page.evaluate(() => {
    const ready = Object.getOwnPropertyDescriptor(HTMLMediaElement.prototype, "readyState")!.get!;
    Object.defineProperty(document.querySelector("video")!, "readyState", { configurable: true, get: () => 4 });
    for (const name of ["waiting", "playing"]) document.addEventListener(name, (e) => e.stopImmediatePropagation(), true);
    document.addEventListener("timeupdate", (e) => ready.call(e.target) < 3 && e.stopImmediatePropagation(), true);
  });

test("a film that stands still waits for data, also where the browser doesn't say a word", async ({ page }) => {
  await open(page, "/film.wav");
  await expect.poll(async () => (await film(page)).waiting).toBe(false);
  await saysNothing(page);
  await stopped(page);
  await ask(page, "most", 10);
  const { pos } = await standsStill(page, 500);
  // It waited long enough, and still nothing came: that is the same wait, and not one that ended.
  const waits = () => page.evaluate(() => harness.events.filter((e) => e.name === "paused-for-cache").length);
  const before = await waits();
  await ask(page, "most", 1);
  await page.waitForTimeout(2500);
  expect(await film(page)).toMatchObject({ rate: 1, waiting: true });
  expect(await waits()).toBe(before);
  upTo += 30;
  await goesOn(page, pos);
});

test("a pause, and a film that plays, are no wait", async ({ page }) => {
  await open(page, "/film.wav", 60);
  await expect.poll(async () => (await film(page)).pos).toBeGreaterThan(1);
  await page.evaluate(() => harness.player.webCommand(["cycle", "pause"]));
  await page.waitForTimeout(2500);
  await page.evaluate(() => harness.player.webCommand(["cycle", "pause"]));
  await page.waitForTimeout(2500);
  expect(await page.evaluate(() => harness.events.filter((e) => e.name === "paused-for-cache").map((e) => e.value))).toEqual([true, false, false]);
});

test("what the browser guesses to be loaded is no reason to go on: what came since the stop is", async ({ page }) => {
  await open(page, "/heavy.wav");
  await ask(page, "most", 10);
  await stopped(page);
  const ahead = await page.evaluate(() => {
    const v = document.querySelector("video")!;
    return v.buffered.end(v.buffered.length - 1) - v.currentTime;
  });
  expect(ahead).toBeGreaterThan(15);
  upTo += 5;
  const { pos } = await standsStill(page, 1500);
  upTo += 30;
  await goesOn(page, pos);
});

test("nor is it to look for another source any later", async ({ page, context }) => {
  upTo = 8;
  const core = await webVersion(context);
  core.answers.auto_sources = ({ exclude }: { exclude: string[] }) => {
    const film = source("heavy.wav");
    return exclude.length ? [] : [{ ...film, stream: { ...film.stream, url: `${at}/heavy.wav` } }];
  };
  const looked = () => core.asked.filter((a) => a.cmd === "auto_sources").length;
  await page.addInitScript(() => document.addEventListener("waiting", (e) => Object.assign(window, { stoppedAt: (e.target as HTMLVideoElement).currentTime }), true));
  await watch(page);
  await expect.poll(() => page.evaluate(() => (window as { stoppedAt?: number }).stoppedAt ?? 0), { timeout: 20_000 }).toBeGreaterThan(5);
  // After 2.5 s of a source that sends nothing, as ever (player/stall.ts).
  await expect.poll(looked, { timeout: 5000 }).toBeGreaterThan(1);
});

test("a hole between two pieces of a playlist is jumped over, not waited for", async ({ page }) => {
  await throughHlsJs(page);
  await open(page, "/holes.m3u8");
  await ask(page, "most", 10);
  const holes = () => page.evaluate(() => document.querySelector("video")!.buffered.length);
  await expect.poll(holes).toBeGreaterThan(1);
  await expect.poll(async () => (await film(page)).pos, { timeout: 15_000 }).toBeGreaterThan(6);
});

test("a playlist is loaded further ahead when the connection is unsteady", async ({ page }) => {
  await throughHlsJs(page);
  await open(page, "/film.m3u8");
  await page.waitForTimeout(3000);
  // 30 s in pieces of 4 s, and what played meanwhile.
  expect(pieces.size).toBeGreaterThan(6);
  expect(pieces.size).toBeLessThan(12);
  await ask(page, "more", 4);
  await expect.poll(() => pieces.size, { timeout: 15_000 }).toBeGreaterThan(20);
  await page.waitForTimeout(1500);
  expect(pieces.size).toBeLessThan(30);
});
