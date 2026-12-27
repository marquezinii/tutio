// The site's pictures of the app (public/img), taken from today's interface in each language.
// Run it when what they show has changed, then look at them: the titles are whatever is popular
// that day.
//   pnpm --filter @tutio/ui dev     (the preview; leave it running)
//   node site/shots.mjs             (PLAYWRIGHT_BROWSERS_PATH as for the e2e flows)
import { mkdirSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { join } from "node:path";

const { chromium } = createRequire(new URL("../packages/ui/package.json", import.meta.url))("@playwright/test");
const out = join(import.meta.dirname, "public/img");
const app = process.env.TUTIO_PREVIEW ?? "http://localhost:1420";

// The preview has no TMDB token, which is where the app gets these from.
const IN_PORTUGUESE = {
  tt18270542: {
    description:
      "Em Metropia, cidade gigantesca de um futuro alternativo, o detetive Raymond Gunn se envolve num caso com alienígenas, assassinato e a estrela Venus Nova.",
  },
  tt1160419: { name: "Duna" },
  tt15239678: { name: "Duna: Parte Dois" },
  tt31378509: { name: "Duna: Parte Três" },
  tt21357150: { name: "Vingadores: Doutor Destino" },
  tt33764258: { name: "A Odisseia" },
  tt4154796: { name: "Vingadores: Ultimato" },
  tt0099785: { name: "Esqueceram de Mim" },
  tt22084616: { name: "Homem-Aranha: Um Novo Dia" },
  tt0314331: { name: "Simplesmente Amor" },
  tt0097958: { name: "Férias Frustradas de Natal" },
};

/** What Felipe is in the middle of: [id, name, season, episode, how far, out of how many minutes]. */
const WATCHING = [
  ["tt11691774", "Only Murders in the Building", 3, 4, 21, 34],
  ["tt14688458", "Silo", 2, 6, 38, 50],
  ["tt5875444", "Slow Horses", 4, 2, 12, 47],
  ["tt4574334", "Stranger Things", 5, 1, 44, 71],
  ["tt0944947", "Game of Thrones", 1, 9, 9, 57],
];

const LANGUAGES = { pt: "pt-BR", en: "en-US" };
const DESKTOP = { viewport: { width: 1280, height: 800 }, deviceScaleFactor: 1.25 };
const PHONE = { viewport: { width: 390, height: 844 }, deviceScaleFactor: 2, isMobile: true, hasTouch: true };
// What a link to the site shows: just wide enough for the bar to say "Tutio".
const CARD = { viewport: { width: 1080, height: 567 }, deviceScaleFactor: 1.25 };

mkdirSync(out, { recursive: true });
const browser = await chromium.launch();
try {
  const encoder = await (await browser.newContext()).newPage();
  /** Writes a capture as `file`, `width` pixels wide. */
  async function save(file, png, width) {
    const type = file.endsWith(".jpg") ? "image/jpeg" : "image/webp";
    const data = await encoder.evaluate(
      async ([png, width, type]) => {
        const picture = await createImageBitmap(await (await fetch(`data:image/png;base64,${png}`)).blob());
        const canvas = document.createElement("canvas");
        canvas.width = width;
        canvas.height = Math.round((picture.height * width) / picture.width);
        const draw = canvas.getContext("2d");
        draw.imageSmoothingQuality = "high";
        draw.drawImage(picture, 0, 0, canvas.width, canvas.height);
        return canvas.toDataURL(type, 0.84).split(",")[1];
      },
      [png.toString("base64"), width, type],
    );
    writeFileSync(join(out, file), Buffer.from(data, "base64"));
  }

  /** The preview in `locale`, on "Who's watching?". */
  async function open(locale, screen, flags = "") {
    const context = await browser.newContext({ locale, reducedMotion: "reduce", ...screen });
    const page = await context.newPage();
    if (locale === "pt-BR")
      await page.route(/^https:\/\/[\w-]*cinemeta[\w-]*\.strem\.io\/.*\.json/, async (route) => {
        const response = await route.fetch();
        const body = await response.json();
        for (const meta of [...(body.metas ?? []), ...(body.meta ? [body.meta] : [])]) Object.assign(meta, IN_PORTUGUESE[meta.id]);
        await route.fulfill({ response, json: body });
      });
    await page.goto(`${app}/?seed${flags}`);
    await page.getByRole("button", { name: /^Felipe/ }).first().waitFor();
    await settled(page);
    return page;
  }

  /** Every picture in sight has arrived, and nothing more is on its way. */
  async function settled(page) {
    await page.waitForLoadState("networkidle", { timeout: 15_000 }).catch(() => {});
    await page.waitForFunction(() =>
      [...document.images].every((i) => {
        const at = i.getBoundingClientRect();
        // A title's logo shows once its pixels were read (TitleLogo).
        const seen = i.complete && (!i.closest(".logo") || i.classList.contains("shown"));
        return seen || at.bottom < 0 || at.top > innerHeight || at.left > innerWidth || !at.width;
      }),
    );
    await page.waitForTimeout(700);
  }

  /** Home, as somebody who has used Tutio for a while finds it. */
  async function home(page) {
    await page.getByRole("button", { name: /^Felipe/ }).first().click();
    await page.locator("a.card").first().waitFor();
    await page.evaluate(async (watching) => {
      const { mockInvoke } = await import("/src/lib/mock.ts");
      for (const p of await mockInvoke("continue_watching", {})) await mockInvoke("progress_remove", { metaId: p.metaId });
      const now = Math.floor(Date.now() / 1000);
      for (const [i, [id, name, season, episode, at, of]] of watching.entries()) {
        const art = (kind) => `https://images.metahub.space/${kind}/medium/${id}/img`;
        const progress = { videoId: `${id}:${season}:${episode}`, metaId: id, metaType: "series", name, poster: art("poster"), background: art("background"), positionSecs: at * 60, durationSecs: of * 60, updatedAt: now - i * 3600 };
        await mockInvoke("progress_save", { progress, playback: null, profile: null, played: null, unmoved: null });
      }
      // The preview gives every series an episode 1:4 out yesterday: only Silo's is still new.
      const seen = watching.filter(([, name]) => name !== "Silo").map(([id, name]) => ({ itemId: `${id}:1:4`, metaId: id, metaType: "series", name }));
      await mockInvoke("watched_set", { items: seen, seen: true });
      dispatchEvent(new CustomEvent("mock:sync-changed", { detail: null }));
    }, WATCHING);
    await page.locator("a.card", { hasText: WATCHING[0][1] }).first().waitFor();
    await page.mouse.move(0, 0);
    await settled(page);
  }

  const take = async ([lang, locale]) => {
    const shoot = async (page, name) => {
      const png = await page.screenshot();
      await save(`${name}-${lang}.webp`, png, 1600);
      await save(`${name}-${lang}-800.webp`, png, 800);
    };
    const page = await open(locale, DESKTOP);
    await shoot(page, "profiles");
    await home(page);
    await shoot(page, "home");

    // From the row of this year's films on: its heading under the bar.
    await page.evaluate(() => {
      const heading = [...document.querySelectorAll(".rows h2")].find((h) => /20\d\d/.test(h.textContent));
      scrollTo(0, scrollY + heading.getBoundingClientRect().top - 92);
    });
    await settled(page);
    await shoot(page, "rows");

    await page.locator('a[href="/for-you"]').first().click();
    await page.waitForURL(/\/for-you$/);
    await page.locator('main a[href="/discover"]').first().click();
    await page.waitForURL(/\/discover$/);
    await page.locator("a.card").first().waitFor();
    await page.mouse.move(0, 0);
    await settled(page);
    await shoot(page, "explore");
    await page.context().close();

    const phone = await open(locale, PHONE, "&mobile");
    await home(phone);
    await save(`phone-home-${lang}.webp`, await phone.screenshot(), 780);
    await phone.context().close();

    const card = await open(locale, CARD);
    await home(card);
    await save(`og-${lang}.jpg`, await card.screenshot(), 1200);
    await card.context().close();
    console.log(`${lang}: done`);
  };
  await Promise.all(Object.entries(LANGUAGES).map(take));
} finally {
  await browser.close();
}
