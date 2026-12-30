import { readFileSync } from "node:fs";
import { expect, type BrowserContext, type Page } from "@playwright/test";

// Tutio in the browser (app.tutio.online) on the dev server: the interface in web mode, its real
// worker (apps/web/worker.js) and a stand-in for the core behind it, played by the test. The films
// are real files a `<video>` plays, from another address.

const WORKER = readFileSync(new URL("../../../apps/web/worker.js", import.meta.url), "utf8");
/** The core's place: every command goes to the test, which keeps the "database". */
const CORE = `
const ask = async (cmd, args) => {
  const r = await fetch("/core/" + cmd, { method: "POST", body: args, keepalive: true });
  if (!r.ok) throw await r.text();
  return r.text();
};
export default async () => {};
export const start = (tell) => ((self.tell = tell), ask("start", "{}"));
export const call = async (cmd, args) => {
  const answer = await ask(cmd, args);
  if (cmd !== "web_subtitles" && cmd !== "streams") return answer;
  // As the core does: each subtitle, or add-on's sources, by itself, and then how many there were.
  const { channel } = JSON.parse(args);
  const list = JSON.parse(answer) ?? [];
  for (const one of list)
    if (cmd === "streams") self.tell("streams", JSON.stringify({ channel, ...one }));
    else self.tell("subtitles", JSON.stringify({ channel, subtitle: one }));
  return String(list.length);
};
`;

export const FILMS = "https://films.example";

/** `secs` of silence as a WAV file (8 kHz, 8 bits): a film without a picture, small enough. */
function silence(secs: number): Buffer {
  const data = Buffer.alloc(secs * 8000, 128);
  const h = Buffer.alloc(44);
  h.write("RIFF", 0);
  h.writeUInt32LE(36 + data.length, 4);
  h.write("WAVEfmt ", 8);
  h.writeUInt32LE(16, 16);
  h.writeUInt16LE(1, 20);
  h.writeUInt16LE(1, 22);
  h.writeUInt32LE(8000, 24);
  h.writeUInt32LE(8000, 28);
  h.writeUInt16LE(1, 32);
  h.writeUInt16LE(8, 34);
  h.write("data", 36);
  h.writeUInt32LE(data.length, 40);
  return Buffer.concat([h, data]);
}

export interface Film {
  /** How long it is (default 10 minutes). */
  secs?: number;
  /** Its server only sends it whole, from the start. */
  whole?: boolean;
  /** Its server lets the page read it: a sound mode can be used. */
  cors?: boolean;
  /** Its server answers once this settles. */
  after?: Promise<unknown>;
  /** Anything else than a WAV: what it is served as, and what is in it. */
  body?: Buffer | string;
  type?: string;
}

export interface Core {
  /** What each command answers: a value, or a function of its arguments. Null when missing. */
  answers: Record<string, unknown>;
  /** The commands asked, in order. */
  asked: { cmd: string; args: Record<string, unknown> }[];
}

export const MOVIE = { id: "tt4000", type: "movie", name: "Long Film", genres: [], cast: [], director: [], videos: [], trailerStreams: [] };

/** A series of three episodes, each on a film of its own name ("tt5000:1:2" plays "tt5000:1:2"). */
export const series = (videos = [1, 2, 3].map((n) => ({ season: 1 as number | null, episode: n, released: "2020-01-01T00:00:00.000Z" }))) => ({
  ...MOVIE,
  id: "tt5000",
  type: "series",
  name: "Long Show",
  videos: videos.map((v) => ({ ...v, id: `tt5000:${v.season ?? 0}:${v.episode}`, title: `Part ${v.episode}` })),
});

/** A source as automatic mode gets it. Its name says that it is only sound: a film whose picture
 * never comes is given up. */
export const source = (file: string, filename = `${file}.wav`) => ({
  stream: { url: `${FILMS}/${file}`, name: file, sources: [], subtitles: [], behaviorHints: { notWebReady: false, filename } },
  addonUrl: "https://addon.example/manifest.json",
  addonName: "Films",
  score: 1,
  resolution: 720,
  servers: [] as string[],
});

/** The film playing drops, as a `<video>` says it when the connection goes. */
export const drop = (page: Page) =>
  page.evaluate(() => {
    const video = document.querySelector("video")!;
    Object.defineProperty(video, "error", { configurable: true, value: { code: MediaError.MEDIA_ERR_NETWORK } });
    video.dispatchEvent(new Event("error"));
    delete (video as { error?: unknown }).error;
  });

/** An add-on's answer in the list of sources (`streams` answers a list of these). */
export const sourcesOf = (addonName: string, data: object[], onlyInApp = 0) => ({
  result: { addonName, addonUrl: `https://${addonName.toLowerCase()}.example/manifest.json`, status: "ok", data },
  onlyInApp,
});
export const silent = (addonName: string) => ({
  result: { addonName, addonUrl: `https://${addonName.toLowerCase()}.example/manifest.json`, status: "err", message: "request_failed: https://x: timed out" },
  onlyInApp: 0,
});

/** Sets the stage in `context`: every page of it is the web version, with `films` to play. */
export async function webVersion(context: BrowserContext, films: Record<string, Film> = {}): Promise<Core> {
  const settings: Record<string, string> = { language: "en", welcome_done: "1" };
  const core: Core = {
    asked: [],
    answers: {
      profiles_list: { profiles: [{ id: 1, uid: "a", name: "Felipe", color: "#8CB476", avatar: "a02", position: 0 }], active: 1 },
      sync_status: { available: true, email: null },
      setting_get: ({ key }: { key: string }) => settings[key] ?? null,
      setting_set: ({ key, value }: { key: string; value: string }) => void (settings[key] = value),
      player_prefs_get: {},
      language_get: "en",
      kids_status: { kids: false, blocked: null },
      meta: MOVIE,
      board: [{ transportUrl: "https://addon.example/manifest.json", addonName: "Films", type: "movie", id: "top", name: "Popular" }],
      catalog: [{ id: MOVIE.id, type: MOVIE.type, name: MOVIE.name }],
      catalog_page: { items: [{ id: MOVIE.id, type: MOVIE.type, name: MOVIE.name }], sent: 1 },
      auto_sources: ({ exclude }: { exclude: string[] }) => Object.keys(films).filter((f) => !exclude.includes(`${FILMS}/${f}`)).map((f) => source(f)),
      addons_list: [{ transportUrl: "https://addon.example/manifest.json", manifest: { id: "films", name: "Films", version: "1.0.0", resources: ["stream"], types: ["movie", "series"], catalogs: [], behaviorHints: {} }, enabled: true }],
      addons_answer: true,
      web_sound: { voiceDb: 0, restDb: 0, rest: null, surround: null },
    },
  };
  for (const list of ["discover_catalogs", "continue_watching", "watch_history", "library_list", "lists_list", "lists_with", "watched_for", "trackers_status", "localize", "skip_segments", "web_subtitles", "taste_marks", "taste_starters"])
    core.answers[list] = [];

  await context.route(/^https?:\/\/(?!127\.0\.0\.1|localhost)/, (route) => route.abort());
  // The build's switch (apps/web/build.mjs), put on as the dev server hands the modules over.
  await context.route(/\/src\/lib\/(platform|web\.svelte)\.ts/, async (route) => {
    const r = await route.fetch();
    await route.fulfill({ response: r, body: (await r.text()).replace("import.meta.env = {", 'import.meta.env = {"VITE_TUTIO_WEB": "1", ') });
  });
  await context.route("**/tutio-worker.js", (route) => route.fulfill({ contentType: "text/javascript", body: WORKER }));
  await context.route("**/pkg/tutio_web.js", (route) => route.fulfill({ contentType: "text/javascript", body: CORE }));
  await context.route("**/core/*", async (route) => {
    const cmd = new URL(route.request().url()).pathname.slice("/core/".length);
    const args = JSON.parse(route.request().postData() ?? "{}") as Record<string, unknown>;
    core.asked.push({ cmd, args });
    try {
      const answer = core.answers[cmd];
      const value = typeof answer === "function" ? await answer(args) : answer;
      await route.fulfill({ contentType: "application/json", body: JSON.stringify(value ?? null) });
    } catch (e) {
      await route.fulfill({ status: 500, body: String(e) }).catch(() => {});
    }
  });
  await context.route(`${FILMS}/**`, async (route) => {
    const film = films[new URL(route.request().url()).pathname.slice(1)];
    if (!film) return route.fulfill({ status: 404 });
    await film.after;
    const file = film.body ? Buffer.from(film.body) : silence(film.secs ?? 600);
    const range = !film.whole && route.request().headers().range?.match(/bytes=(\d+)-(\d*)/);
    const [from, to] = range ? [Number(range[1]), range[2] ? Number(range[2]) : file.length - 1] : [0, file.length - 1];
    await route.fulfill({
      status: range ? 206 : 200,
      headers: {
        "Content-Type": film.type ?? "audio/wav",
        ...(range ? { "Accept-Ranges": "bytes", "Content-Range": `bytes ${from}-${to}/${file.length}` } : {}),
        ...(film.cors ? { "Access-Control-Allow-Origin": "*", "Access-Control-Allow-Headers": "Range" } : {}),
      },
      body: file.subarray(from, to + 1),
    });
  });
  return core;
}

/** The core tells the page something changed, as it does for what it did by itself. */
export const tell = (page: Page, event: string) =>
  page.workers()[0].evaluate((name) => (self as unknown as { tell: (name: string, payload: string) => void }).tell(name, "null"), event);

/** Opens a title's page and presses Watch. */
export async function watch(page: Page, title: { id: string; type: string; name: string } = MOVIE) {
  await page.goto(`/detail/${title.type}/${title.id}`);
  await expect(page.getByRole("heading", { name: title.name, level: 1 })).toBeVisible();
  await page.getByRole("button", { name: /^(Watch|Resume)/ }).first().click();
}

/** The places in the film the page saved, in order. */
export const saved = (core: Core) =>
  core.asked.filter((a) => a.cmd === "progress_save").map((a) => (a.args.progress as { positionSecs: number; videoId: string }));

export const pause = (page: Page) => page.getByRole("button", { name: "Pause", exact: true });
export const upNext = (page: Page) => page.getByRole("dialog", { name: "Next episode" });
/** Where the film is, in seconds. */
export const position = (page: Page) => page.evaluate(() => document.querySelector("video")!.currentTime);

/** A film of 80 s for each episode of `series()`, with seasons or without. */
export const EPISODES: Record<string, Film> = Object.fromEntries([1, 2, 3].flatMap((n) => [`tt5000:1:${n}`, `tt5000:0:${n}`]).map((id) => [id, { secs: 80 }]));

/** Plays the first episode of `show`. */
export async function playSeries(page: Page, core: Core, show = series()) {
  core.answers.meta = show;
  core.answers.auto_sources = ({ id, exclude }: { id: string; exclude: string[] }) => (exclude.length ? [] : [source(id)]);
  await watch(page, show);
  await expect(pause(page)).toBeVisible();
}

/** To the credits of an episode: 95% of the way (R-LIB-3 counts it as watched). */
export async function toCredits(page: Page) {
  await page.keyboard.press("9");
  await expect.poll(() => position(page)).toBeGreaterThan(71);
  await page.evaluate(() => (document.querySelector("video")!.currentTime = 76));
  await expect.poll(() => position(page)).toBeGreaterThan(76);
}
