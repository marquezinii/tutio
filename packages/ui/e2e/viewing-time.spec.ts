import { expect, test, type Page } from "@playwright/test";
import { MOVIE, pause, saved, watch, webVersion, type Core } from "./web";

// The viewing log (R-LIB-14), in the web version (e2e/web.ts): what the player says was watched,
// and the few things Settings lets a person do about it.

type Played = { secs: number; utcOffset: number };
const played = (core: Core, cmd: string) => core.asked.filter((a) => a.cmd === cmd && a.args.played).map((a) => a.args.played as Played);
const total = (list: Played[]) => list.reduce((sum, p) => sum + p.secs, 0);
const leave = (page: Page) => page.getByRole("button", { name: "Back", exact: true }).click();
/** How long the film really ran, by the clock, as the page tells it: `playing` to `pause`. */
async function stopwatch(page: Page) {
  await page.evaluate(() => {
    const video = document.querySelector("video")!;
    const w = window as unknown as { ran: number; since: number | null };
    w.ran = 0;
    w.since = performance.now();
    video.addEventListener("pause", () => {
      if (w.since !== null) w.ran += performance.now() - w.since;
      w.since = null;
    });
    video.addEventListener("playing", () => (w.since ??= performance.now()));
  });
  return () =>
    page.evaluate(() => {
      const w = window as unknown as { ran: number; since: number | null };
      return (w.ran + (w.since === null ? 0 : performance.now() - w.since)) / 1000;
    });
}

test("a save says how long was watched: not the pause, not what a jump skipped", async ({ page, context }) => {
  const core = await webVersion(context, { "a.wav": {} });
  await watch(page);
  await expect(pause(page)).toBeVisible();
  const ran = await stopwatch(page);
  await page.waitForTimeout(3000);
  await page.keyboard.press("k");
  await page.waitForTimeout(3000);
  await page.keyboard.press("k");
  await expect(pause(page)).toBeVisible();
  // To the middle of the film, and on at another speed.
  await page.keyboard.press("5");
  await page.keyboard.press("Shift+>");
  await page.waitForTimeout(3000);
  const watched = await ran();
  await leave(page);
  await expect(page).toHaveURL(/\/detail\//);
  const list = played(core, "progress_save");
  expect(list.length, "every save says it").toBe(saved(core).length);
  expect(total(list)).toBeGreaterThan(watched - 2.5);
  expect(total(list)).toBeLessThan(watched + 1.5);
  expect(list.every((p) => Number.isInteger(p.secs) && p.utcOffset === -new Date().getTimezoneOffset())).toBe(true);
  expect(played(core, "viewing_add")).toEqual([]);
});

test("a live channel has no place to save: only the time goes", async ({ page, context }) => {
  const core = await webVersion(context, { "a.wav": {} });
  const channel = { ...MOVIE, id: "news", type: "tv", name: "News" };
  core.answers.meta = channel;
  await watch(page, channel);
  await expect(pause(page)).toBeVisible();
  await page.waitForTimeout(3000);
  await leave(page);
  await expect.poll(() => total(played(core, "viewing_add"))).toBeGreaterThan(1);
  expect(core.asked.find((a) => a.cmd === "viewing_add")!.args).toMatchObject({
    title: { metaId: "news", metaType: "tv", name: "News" },
    profile: "a",
  });
  expect(saved(core)).toEqual([]);
});

/** Settings › Time watched over a log of its own. */
async function settings(page: Page, core: Core, log = { on: true, empty: false, account: false }) {
  core.answers.viewing_status = () => log;
  core.answers.viewing_set = ({ on }: { on: boolean }) => void (log.on = on);
  core.answers.viewing_erase = () => void (log.empty = true);
  await page.goto("/settings#tempo");
  const card = page.locator("#tempo");
  await expect(card.getByRole("heading", { name: "Time watched" })).toBeVisible();
  return { log, card, keep: card.getByRole("checkbox", { name: "Keep the time watched" }), erase: card.getByRole("button", { name: "Erase", exact: true }) };
}

test("settings say what is kept and where, and switch it off", async ({ page, context }) => {
  const core = await webVersion(context);
  const { log, card, keep } = await settings(page, core);
  await expect(card).toContainText("how long Felipe watches each title");
  await expect(card).toContainText("stays on this device and goes to nobody else");
  await expect(keep).toBeChecked();
  await card.getByText("Keep the time watched").click();
  await expect(keep).not.toBeChecked();
  expect(log.on).toBe(false);
  await page.reload();
  await expect(keep).not.toBeChecked();
});

test("in an account they say that too", async ({ page, context }) => {
  const core = await webVersion(context);
  const { card } = await settings(page, core, { on: true, empty: false, account: true });
  await expect(card).toContainText("stays in your account and on its devices");
  await expect(card).toContainText("For this profile, on every device.");
});

test("a switch that couldn't be saved goes back and says so", async ({ page, context }) => {
  const core = await webVersion(context);
  const { card, keep } = await settings(page, core);
  core.answers.viewing_set = () => {
    throw new Error("disk full");
  };
  await expect(keep).toBeEnabled();
  await card.getByText("Keep the time watched").click();
  await expect(page.getByRole("status").filter({ hasText: "Couldn't save that change" })).toBeVisible();
  await expect(keep).toBeChecked();
});

test("erasing asks once more, and leaves nothing to erase", async ({ page, context }) => {
  const core = await webVersion(context);
  const { log, card, erase } = await settings(page, core);
  await expect(card).toContainText("For this profile. Progress and seen marks stay.");
  await erase.click();
  await expect(card).toContainText("Press Erase again to confirm.");
  expect(log.empty).toBe(false);
  await erase.click();
  await expect(page.getByRole("status").filter({ hasText: "Time watched erased." })).toBeVisible();
  await expect(card).toContainText("Nothing has been kept yet.");
  await expect(erase).toBeDisabled();
});
