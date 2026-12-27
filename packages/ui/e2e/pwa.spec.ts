import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import type { AddressInfo, Socket } from "node:net";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { expect, test as base, type Page } from "@playwright/test";
import { stampWorker } from "../../../apps/web/build.mjs";
import { serve } from "../../../apps/web/serve.mjs";
import { MOVIE, webVersion } from "./web";

// Tutio kept and installed in the browser. First its service worker (apps/web/sw.js), the real one
// in a real browser, over a small build served as app.tutio.online serves the big one: a page, its
// script, the "core" and a portrait. Then what the interface does of it (src/lib/pwa.svelte.ts).

interface Site {
  url: string;
  /** Puts version `n` of the build in place; `core`: what its core says. */
  deploy: (n: number, core?: string) => void;
  /** Changes one file without stamping the build again. */
  write: (path: string, data: string) => void;
  /** The server goes away, and comes back at the same address. */
  down: () => Promise<void>;
  up: () => Promise<void>;
  /** Addresses asked of the server so far. */
  asked: string[];
}

const test = base.extend<{ site: Site }>({
  site: async ({}, use) => {
    const dir = mkdtempSync(join(tmpdir(), "tutio-pwa-"));
    const asked: string[] = [];
    const open = new Set<Socket>();
    const server = serve(dir);
    server.on("request", (r) => asked.push(r.url!));
    server.on("connection", (s) => (open.add(s), s.on("close", () => open.delete(s))));
    let port = 0;
    const up = () => new Promise<void>((done) => server.listen(port, "127.0.0.1", () => ((port = (server.address() as AddressInfo).port), done())));
    const down = () =>
      new Promise<void>((done) => {
        server.close(() => done());
        for (const s of open) s.destroy();
      });
    const write = (path: string, data: string) => {
      mkdirSync(dirname(join(dir, path)), { recursive: true });
      writeFileSync(join(dir, path), data);
    };
    const deploy = (n: number, core = `core ${n}`) => {
      rmSync(join(dir, "_app"), { recursive: true, force: true });
      write("index.html", `<title>Tutio</title><h1>version ${n}</h1><script type="module" src="/_app/immutable/entry/start.v${n}.js"></script>`);
      write(`_app/immutable/entry/start.v${n}.js`, "navigator.serviceWorker.register('/sw.js');");
      write("pkg/tutio_web_bg.wasm", core);
      write("avatars/a01.webp", "portrait");
      write("account.html", "<h1>account</h1>");
      stampWorker(dir);
    };
    await up();
    await use({ url: `http://127.0.0.1:${port}`, deploy, write, down, up, asked });
    if (server.listening) await down();
    rmSync(dir, { recursive: true, force: true });
  },
});

const version = (page: Page, n: number) => expect(page.getByRole("heading", { name: `version ${n}` })).toBeVisible();
/** What the page gets for one of the program's files. */
const file = (page: Page, path: string) => page.evaluate((p) => fetch(p).then((r) => r.text(), () => "nothing"), path);
/** Once the version being kept is whole. */
const kept = (page: Page) => page.evaluate(() => navigator.serviceWorker.ready.then(() => {}));
const waits = (page: Page) =>
  expect.poll(() => page.evaluate(async () => !!(await navigator.serviceWorker.getRegistration())?.waiting)).toBe(true);
const look = (page: Page) => page.evaluate(async () => void (await (await navigator.serviceWorker.getRegistration())!.update().catch(() => {})));
/** As pwa.svelte.ts lets a version in. */
const enter = (page: Page) =>
  page.evaluate(async () => {
    const taken = new Promise((done) => navigator.serviceWorker.addEventListener("controllerchange", done, { once: true }));
    (await navigator.serviceWorker.getRegistration())!.waiting!.postMessage("enter");
    await taken;
  });

test("once kept, any of its pages opens without internet, whole", async ({ page, site }) => {
  site.deploy(1);
  await page.goto(site.url);
  await kept(page);
  await page.reload();
  // A portrait is kept once used.
  expect(await file(page, "/avatars/a01.webp")).toBe("portrait");
  await site.down();
  await page.goto(`${site.url}/detail/movie/tt0111161?video=tt0111161`);
  await version(page, 1);
  expect(await file(page, "/pkg/tutio_web_bg.wasm")).toBe("core 1");
  await expect.poll(() => file(page, "/avatars/a01.webp")).toBe("portrait");
});

test("the account page and what isn't the program always come from the server", async ({ page, site }) => {
  site.deploy(1);
  await page.goto(site.url);
  await kept(page);
  await page.reload();
  await page.goto(`${site.url}/account.html`);
  await expect(page.getByRole("heading", { name: "account" })).toBeVisible();
  await page.goto(site.url);
  site.write("other.txt", "one");
  expect(await file(page, "/other.txt")).toBe("one");
  site.write("other.txt", "two");
  expect(await file(page, "/other.txt")).toBe("two");
});

test("a new version waits its turn, comes in whole, and only downloads what changed", async ({ page, site }) => {
  site.deploy(1, "the same core");
  await page.goto(site.url);
  await kept(page);
  await page.reload();
  site.deploy(2, "the same core");
  const from = site.asked.length;
  await look(page);
  await waits(page);
  expect(site.asked.slice(from)).toContain("/_app/immutable/entry/start.v2.js");
  expect(site.asked.slice(from)).not.toContain("/pkg/tutio_web_bg.wasm");
  // Opened again meanwhile, it is still the version it was, scripts included.
  await page.reload();
  await version(page, 1);
  expect(await file(page, "/_app/immutable/entry/start.v1.js")).toContain("register");
  await enter(page);
  await page.reload();
  await version(page, 2);
  // Nothing of the old one stays behind.
  const left = await page.evaluate(async () => (await (await caches.open("tutio")).keys()).map((r) => r.url));
  expect(left.filter((u) => u.includes("start.v1"))).toEqual([]);
  await site.down();
  await page.reload();
  await version(page, 2);
  expect(await file(page, "/pkg/tutio_web_bg.wasm")).toBe("the same core");
});

test("files of two versions never mix: a half deployed one doesn't come in, and does once it is whole", async ({ page, site }) => {
  site.deploy(1);
  await page.goto(site.url);
  await kept(page);
  await page.reload();
  site.deploy(2);
  // The host still answers with an old file for a moment.
  site.write("pkg/tutio_web_bg.wasm", "core 1");
  await look(page);
  await expect
    .poll(() => page.evaluate(async () => (await navigator.serviceWorker.getRegistration())!.installing === null))
    .toBe(true);
  expect(await page.evaluate(async () => (await navigator.serviceWorker.getRegistration())!.waiting)).toBeNull();
  await page.reload();
  await version(page, 1);
  expect(await file(page, "/pkg/tutio_web_bg.wasm")).toBe("core 1");
  site.write("pkg/tutio_web_bg.wasm", "core 2");
  await look(page);
  await waits(page);
  await enter(page);
  await page.reload();
  await version(page, 2);
  expect(await file(page, "/pkg/tutio_web_bg.wasm")).toBe("core 2");
});

test("without internet it says so, and what didn't open does by itself once there is", async ({ page, context }) => {
  const core = await webVersion(context);
  core.answers.meta = () => {
    throw "request to https://addon.example/meta failed: error sending request";
  };
  await page.goto(`/detail/movie/${MOVIE.id}`);
  await expect(page.getByRole("heading", { name: "Couldn't open this title" })).toBeVisible();
  // In words, not the request's own error.
  await expect(page.getByText("addon.example")).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Try again" })).toBeVisible();
  const notice = page.getByText("You're offline. Your library is still here.");
  await expect(notice).toHaveCount(0);
  await context.setOffline(true);
  await expect(notice).toBeVisible();
  core.answers.meta = MOVIE;
  await context.setOffline(false);
  await expect(page.getByRole("heading", { name: MOVIE.name, level: 1 })).toBeVisible();
  await expect(notice).toHaveCount(0);
});

test("Home offers to install to who already watches here, until it is put away", async ({ page, context }) => {
  const core = await webVersion(context);
  core.answers.addons_list = [{ transportUrl: "https://addon.example/manifest.json", manifest: { id: "films", name: "Films", resources: ["stream"], types: ["movie"], catalogs: [] }, enabled: true }];
  // The browser's offer, which a test's browser doesn't make.
  const offer = () =>
    page.evaluate(() => {
      const event = Object.assign(new Event("beforeinstallprompt", { cancelable: true }), {
        prompt: async () => void ((window as unknown as { asked: boolean }).asked = true),
      });
      dispatchEvent(event);
    });
  const hint = page.getByRole("complementary", { name: "Install Tutio" });
  await page.goto("/");
  await expect(page.getByRole("link", { name: /Long Film/ }).first()).toBeVisible();
  await offer();
  await expect(hint).toHaveCount(0);
  core.answers.continue_watching = [{ metaId: MOVIE.id, metaType: MOVIE.type, videoId: MOVIE.id, name: MOVIE.name, positionSecs: 600, durationSecs: 6000, updatedAt: 1 }];
  await page.reload();
  await expect(page.getByText("Continue watching")).toBeVisible();
  await offer();
  await hint.getByRole("button", { name: "Install" }).click();
  expect(await page.evaluate(() => (window as unknown as { asked: boolean }).asked)).toBe(true);
  await expect(hint).toHaveCount(0);
  await offer();
  await hint.getByRole("button", { name: "Dismiss" }).click();
  await page.reload();
  await expect(page.getByText("Continue watching")).toBeVisible();
  await offer();
  await expect(hint).toHaveCount(0);
  // Still in Settings.
  await page.goto("/settings");
  const updates = page.locator("#atualizacoes");
  await expect(updates).toBeVisible();
  await offer();
  await expect(updates.getByRole("button", { name: "Install" })).toBeVisible();
});
