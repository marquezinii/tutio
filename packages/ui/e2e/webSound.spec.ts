import { expect, test, type Page } from "@playwright/test";
import { readFileSync } from "node:fs";
import { createServer, type Server } from "node:http";
import type { AddressInfo } from "node:net";
import { SoundDsp, type SoundShape } from "../src/lib/player/soundDsp";

// The browser version's player (src/lib/webPlayer.ts) in a real browser, on films from another
// address: one whose server lets the page read them (CORS) and one that doesn't, as most do.
// Playwright's browser is muted; what would reach the speakers is measured inside the page.

const MODES = JSON.parse(readFileSync(new URL("../../../crates/tutio-core/src/sound.json", import.meta.url), "utf8")) as Record<string, SoundShape>;
const RATE = 48_000;
const SECS = 12;

const sine = (i: number, hz: number, db: number) => 10 ** (db / 20) * Math.SQRT2 * Math.sin((2 * Math.PI * hz * i) / RATE);
/** Quiet voices in the centre under loud music at the sides, 5.1. */
const surround = (i: number, c: number) => (c === 2 ? sine(i, 1000, -30) : c < 2 ? sine(i, 3000, -14) : 0);

function wav(): Buffer {
  const channels = 6;
  const data = Buffer.alloc(SECS * RATE * channels * 2);
  for (let i = 0; i < SECS * RATE; i++) for (let c = 0; c < channels; c++) data.writeInt16LE(Math.round(surround(i, c) * 32767), (i * channels + c) * 2);
  const h = Buffer.alloc(68);
  h.write("RIFF", 0);
  h.writeUInt32LE(60 + data.length, 4);
  h.write("WAVEfmt ", 8);
  h.writeUInt32LE(40, 16);
  h.writeUInt16LE(0xfffe, 20); // WAVE_FORMAT_EXTENSIBLE, for the layout's mask
  h.writeUInt16LE(channels, 22);
  h.writeUInt32LE(RATE, 24);
  h.writeUInt32LE(RATE * channels * 2, 28);
  h.writeUInt16LE(channels * 2, 32);
  h.writeUInt16LE(16, 34);
  h.writeUInt16LE(22, 36);
  h.writeUInt16LE(16, 38);
  h.writeUInt32LE(0x3f, 40);
  Buffer.from("0100000000001000800000aa00389b71", "hex").copy(h, 44);
  h.write("data", 60);
  h.writeUInt32LE(data.length, 64);
  return Buffer.concat([h, data]);
}

/** 4 s of a 1 kHz tone at -30 dBFS, as one HLS segment (AAC in MPEG-TS), and a film of five.
 * Made with: ffmpeg -f lavfi -i "aevalsrc=0.0447*sin(2*PI*1000*t):s=48000:d=4" -c:a aac -b:a 24k
 * -bitexact -f mpegts -muxdelay 0 tone.mpegts */
const SEGMENT = readFileSync(new URL("./fixtures/tone.mpegts", import.meta.url));
const playlist = (segment: string) =>
  `#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-TARGETDURATION:4\n#EXT-X-PLAYLIST-TYPE:VOD\n${`#EXT-X-DISCONTINUITY\n#EXTINF:4.0,\n${segment}\n`.repeat(5)}#EXT-X-ENDLIST\n`;

let server: Server;
let at = "";
/** Requests as "/open.wav bytes=0-1": which addresses were asked, and for what. */
let asked: string[] = [];

test.beforeAll(async () => {
  const file = wav();
  server = createServer((req, res) => {
    const path = req.url ?? "";
    asked.push(`${path} ${req.headers.range ?? ""}`.trim());
    // open: allowed. closed: not. fickle.wav: allowed only to the probe. half.m3u8: the list is
    // allowed and its pieces aren't.
    const range = req.headers.range?.match(/bytes=(\d+)-(\d*)/);
    const probe = req.headers.range === "bytes=0-1";
    if (path.startsWith("/open") || path === "/half.m3u8" || (path === "/fickle.wav" && probe)) {
      res.setHeader("Access-Control-Allow-Origin", "*");
      res.setHeader("Access-Control-Allow-Headers", "Range");
    }
    if (req.method === "OPTIONS") return res.writeHead(204).end();
    if (!path.endsWith(".wav")) {
      const list = path.endsWith(".m3u8");
      res.writeHead(200, { "Content-Type": list ? "application/vnd.apple.mpegurl" : "video/mp2t" });
      return res.end(list ? playlist(path === "/half.m3u8" ? "/closed.mpegts" : "/open.mpegts") : SEGMENT);
    }
    const [from, to] = range ? [Number(range[1]), range[2] ? Number(range[2]) : file.length - 1] : [0, file.length - 1];
    res.setHeader("Accept-Ranges", "bytes");
    res.setHeader("Content-Type", "audio/wav");
    if (range) res.setHeader("Content-Range", `bytes ${from}-${to}/${file.length}`);
    res.writeHead(range ? 206 : 200, { "Content-Length": to - from + 1 });
    res.end(file.subarray(from, to + 1));
  });
  await new Promise<void>((r) => server.listen(0, "127.0.0.1", r));
  at = `http://127.0.0.1:${(server.address() as AddressInfo).port}`;
});
test.afterAll(() => new Promise((r) => server.close(r)));

interface Harness {
  events: { type: string; name?: string; value?: unknown }[];
  player: typeof import("../src/lib/webPlayer");
  level(): number;
}
declare const harness: Harness;

/** The player's module on a page of this site, with the worker's answers played by the test. */
async function open(page: Page, prefs: object = {}) {
  asked = [];
  // A page of this site without the app: a text file of the dev server's, emptied. An address it
  // doesn't know brings the whole app, whose worker takes the place of the test's whenever it
  // loads after it, and a page made up with `route.fulfill` isn't let near the films' server
  // (Chromium keeps the loopback address from it).
  const start = await page.goto("/src/app.css");
  expect(start?.headers()["content-type"]).toContain("text/css");
  await page.setContent("<button>here</button>");
  await page.evaluate(
    async ([modes, prefs]) => {
      // Everything on its way to the speakers also goes to a meter.
      const meters: AnalyserNode[] = [];
      const connect = AudioNode.prototype.connect as (this: AudioNode, to: AudioNode) => AudioNode;
      AudioNode.prototype.connect = function (this: AudioNode, to: AudioNode) {
        if (to instanceof AudioDestinationNode) {
          const split = new ChannelSplitterNode(this.context, { numberOfOutputs: 2 });
          const meter = new AnalyserNode(this.context, { fftSize: 32768 });
          connect.call(this, split);
          split.connect(meter, 0);
          meters.push(meter);
        }
        return connect.call(this, to);
      } as typeof AudioNode.prototype.connect;
      const load = (path: string) => import(/* @vite-ignore */ path);
      const [player, events] = await Promise.all([load("/src/lib/webPlayer.ts"), load("/src/lib/webEvents.ts")]);
      const heard: Harness["events"] = [];
      events.webListen("player", (e: { payload: Harness["events"][number] }) => heard.push(e.payload));
      player.playerWorker(async (cmd: string, args: { mode?: string }) => {
        if (cmd === "player_prefs_get") return prefs;
        if (cmd !== "web_sound") return [];
        const shape = (modes as Record<string, unknown>)[args.mode ?? ""];
        if (!shape) throw "player_command_refused";
        return shape;
      });
      Object.assign(globalThis, {
        harness: {
          events: heard,
          player,
          level() {
            const meter = meters.at(-1);
            if (!meter) return NaN;
            const x = new Float32Array(meter.fftSize);
            meter.getFloatTimeDomainData(x);
            return 10 * Math.log10(Math.max(1e-12, x.reduce((s, v) => s + v * v, 0) / x.length));
          },
        },
      });
    },
    [MODES, prefs] as const,
  );
  // Browsers let a page make sound only after a click on it.
  await page.getByRole("button").click();
}

const play = (page: Page, file: string) =>
  page.evaluate((url) => harness.player.webPlay({ url, behaviorHints: {} } as never, null, null, null).then(() => {}), `${at}${file}`);
const set = (page: Page, name: string, value: string) => page.evaluate(([n, v]) => harness.player.webSet(n, v), [name, value] as const);
const last = (page: Page, name: string) => page.evaluate((n) => harness.events.filter((e) => e.name === n).at(-1)?.value, name);
const position = (page: Page) => page.evaluate(() => document.querySelector("video")!.currentTime);

/** What the mode makes of the film once it has settled, by the same arithmetic: left side, dBFS. */
function expected(mode: string, channels = 6, film = surround): number {
  const dsp = new SoundDsp(RATE, channels, channels > 2, MODES[mode]);
  const block = (n: number) => Array.from({ length: n }, () => new Float32Array(128));
  let sum = 0;
  const blocks = 1125; // 3 s; the last second counts
  for (let b = 0; b < blocks; b++) {
    const input = block(channels).map((p, c) => p.map((_, i) => film(b * 128 + i, c)));
    const out = block(2);
    dsp.process(input, out);
    if (b >= 750) sum += out[0].reduce((s, v) => s + v * v, 0);
  }
  return 10 * Math.log10(sum / (375 * 128));
}

async function expectLevel(page: Page, want: number) {
  await expect.poll(async () => Math.abs((await page.evaluate(() => harness.level())) - want), { timeout: 10_000, message: `about ${want.toFixed(1)} dBFS` }).toBeLessThan(0.7);
}

test("a film whose server allows it takes a sound mode, at the same moment", async ({ page }) => {
  await open(page);
  await play(page, "/open.wav");
  // Offered once it plays; nothing about its sound was touched until then.
  await expect.poll(() => last(page, "sound-available")).toBe(true);
  expect(await page.evaluate(() => document.querySelector("video")!.crossOrigin)).toBeNull();
  await expect.poll(() => position(page)).toBeGreaterThan(1);
  const before = await position(page);
  await set(page, "sound-mode", "voices");
  await expect.poll(() => position(page)).toBeGreaterThan(before);
  expect(await position(page)).toBeLessThan(before + 4);
  // For the page the film never stopped: no second "file loaded", no jump back to 0.
  const events = await page.evaluate(() => harness.events);
  expect(events.filter((e) => e.type === "fileLoaded")).toHaveLength(1);
  const times = events.filter((e) => e.name === "time-pos").map((e) => e.value as number);
  expect(times.every((t, i) => !i || t >= times[i - 1] - 0.3)).toBe(true);
  await expectLevel(page, expected("voices"));
  // From one mode to another without loading anything.
  const requests = asked.length;
  await set(page, "sound-mode", "even");
  await expectLevel(page, expected("even"));
  await set(page, "sound-mode", "night");
  await expectLevel(page, expected("night"));
  await set(page, "sound-mode", "original");
  await expectLevel(page, expected("original"));
  expect(asked).toHaveLength(requests);
});

test("the volume and mute still work with a mode on, and don't undo it", async ({ page }) => {
  await open(page, { soundMode: "night", volume: 50 });
  await play(page, "/open.wav");
  await expect.poll(() => last(page, "volume")).toBe(50);
  await expectLevel(page, expected("night") - 6.02);
  await set(page, "volume", "100");
  await expect.poll(() => last(page, "volume")).toBe(100);
  await expectLevel(page, expected("night"));
  await set(page, "mute", "yes");
  await expect.poll(() => page.evaluate(() => harness.level())).toBeLessThan(-90);
  expect(await last(page, "volume")).toBe(100);
  await set(page, "mute", "no");
  await expectLevel(page, expected("night"));
});

// Turning the volume or the sound on while the film loads asks for the mode a second time: the
// second taking used to cut the first one's way to the speakers, for this film and the next ones.
test("asked for the mode twice at once, the film is heard, in the last mode asked", async ({ page }) => {
  await open(page);
  const taken = await page.evaluate(
    async ([url, voices, night]) => {
      const path = "/src/lib/webSound.ts";
      const sound = (await import(/* @vite-ignore */ path)) as typeof import("../src/lib/webSound");
      const v = Object.assign(document.createElement("video"), { crossOrigin: "anonymous", src: url });
      document.body.append(v);
      const both = await Promise.allSettled([sound.shapeSound(v, voices, () => true), sound.shapeSound(v, night, () => true)]);
      await v.play();
      return both.map((r) => (r.status === "fulfilled" ? r.value : String(r.reason)));
    },
    [`${at}/open.wav`, MODES.voices, MODES.night] as const,
  );
  expect(taken).toEqual([true, true]);
  await expectLevel(page, expected("night"));
});

test("a film whose server doesn't allow it plays as it is, and no mode is offered", async ({ page }) => {
  await open(page, { soundMode: "night" });
  await play(page, "/closed.wav");
  await expect.poll(() => position(page)).toBeGreaterThan(0.5);
  expect(await last(page, "sound-available")).toBe(false);
  expect(await page.evaluate(() => document.querySelector("video")!.crossOrigin)).toBeNull();
  // Its sound was not taken: that would have silenced it.
  expect(await page.evaluate(() => harness.level())).toBeNaN();
});

test("after a film with a mode on, one that can't have it still has sound", async ({ page }) => {
  await open(page, { soundMode: "voices" });
  await play(page, "/open.wav");
  await expectLevel(page, expected("voices"));
  await page.evaluate(() => Object.assign(globalThis, { first: document.querySelector("video") }));
  await play(page, "/closed.wav");
  await expect.poll(() => position(page)).toBeGreaterThan(0.5);
  // A taken <video> would play it in silence: this one is new, and the only one.
  expect(await page.evaluate(() => document.querySelector("video") !== (globalThis as { first?: unknown }).first)).toBe(true);
  await expect(page.locator("video")).toHaveCount(1);
  expect(await last(page, "sound-available")).toBe(false);
});

test("a server that allows the question but not the film doesn't cost the film", async ({ page }) => {
  await open(page, { soundMode: "night" });
  await play(page, "/fickle.wav");
  await expect.poll(() => position(page)).toBeGreaterThan(0.5);
  expect(await last(page, "sound-available")).toBe(false);
  expect(await page.evaluate(() => harness.events.some((e) => e.type === "endFile"))).toBe(false);
});

test("a mode chosen mid-film on such a server: the film goes on, and the page isn't told of a new one", async ({ page }) => {
  await open(page);
  await play(page, "/fickle.wav");
  await expect.poll(() => last(page, "sound-available")).toBe(true);
  await expect.poll(() => position(page)).toBeGreaterThan(1);
  const before = await position(page);
  await set(page, "sound-mode", "night");
  await expect.poll(() => last(page, "sound-available")).toBe(false);
  await expect.poll(() => position(page)).toBeGreaterThan(before + 0.5);
  expect(await page.evaluate(() => document.querySelector("video")!.paused)).toBe(false);
  expect(await page.evaluate(() => harness.events.filter((e) => e.type === "fileLoaded").length)).toBe(1);
  expect(await page.evaluate(() => harness.events.some((e) => e.type === "endFile"))).toBe(false);
});

test("a mode the core doesn't know is refused and changes nothing", async ({ page }) => {
  await open(page);
  await play(page, "/open.wav");
  await expect.poll(() => last(page, "sound-available")).toBe(true);
  await expect(set(page, "sound-mode", "lavfi=[volume=9]")).rejects.toThrow(/player_command_refused/);
  expect(await page.evaluate(() => document.querySelector("video")!.crossOrigin)).toBeNull();
});

const TONE = (i: number) => sine(i, 1000, -30);

test("an HLS film takes a sound mode too, at the same moment", async ({ page }) => {
  await open(page);
  await play(page, "/open.m3u8");
  await expect.poll(() => last(page, "sound-available")).toBe(true);
  await expect.poll(() => position(page)).toBeGreaterThan(1);
  const before = await position(page);
  await set(page, "sound-mode", "night");
  await expect.poll(() => position(page)).toBeGreaterThan(before);
  expect(await position(page)).toBeLessThan(before + 4);
  expect(await page.evaluate(() => harness.events.filter((e) => e.type === "fileLoaded").length)).toBe(1);
  await expectLevel(page, expected("night", 1, TONE));
});

test("an HLS film whose pieces aren't allowed plays as it is", async ({ page }) => {
  await open(page, { soundMode: "night" });
  // Only where the browser plays HLS by itself: hls.js needs the pieces to be allowed anyway.
  test.skip(!(await page.evaluate(() => document.createElement("video").canPlayType("application/vnd.apple.mpegurl"))), "no HLS of its own");
  await play(page, "/half.m3u8");
  await expect.poll(() => position(page), { timeout: 15_000 }).toBeGreaterThan(0.5);
  expect(await last(page, "sound-available")).toBe(false);
  expect(await page.evaluate(() => harness.events.some((e) => e.type === "endFile"))).toBe(false);
});
