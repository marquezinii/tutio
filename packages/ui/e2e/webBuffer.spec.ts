import { expect, test, type Page } from "@playwright/test";
import { readFileSync } from "node:fs";
import { createServer, type Server } from "node:http";
import type { AddressInfo } from "node:net";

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
    res.setHeader("Access-Control-Allow-Origin", "*");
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
    const length = HEAD.length + SECS * PER_SEC;
    const from = Number(req.headers.range?.match(/bytes=(\d+)-/)?.[1] ?? 0);
    res.writeHead(206, { "Content-Type": "audio/wav", "Accept-Ranges": "bytes", "Content-Range": `bytes ${from}-${length - 1}/${length}`, "Content-Length": length - from });
    let sent = from;
    if (sent < HEAD.length) {
      res.write(HEAD.subarray(sent));
      sent = HEAD.length;
    }
    while (sent < length && !res.destroyed) {
      const now = Math.min(65_536, HEAD.length + upTo * PER_SEC - sent, length - sent);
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
    player.playerWorker(async () => null);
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
  expect((await film(page)).waiting).toBe(false);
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
