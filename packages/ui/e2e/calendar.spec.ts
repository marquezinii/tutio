import { expect, test, type Page } from "@playwright/test";

// The calendar of the followed series when something is off: the same series under two ids, and
// series that couldn't be loaded. The mock follows the three first series of a fixed Cinemeta
// (as in smoke.spec.ts); `?calendar=` says what goes wrong.
const shows = [1, 2, 3].map((n) => ({ id: `tt200${n}`, type: "series", name: `Show ${n}` }));

async function openCalendar(page: Page, wrong: string) {
  await page.route(/^https?:\/\/(?!127\.0\.0\.1|localhost)/, async (route) => {
    const url = new URL(route.request().url());
    if (url.hostname !== "v3-cinemeta.strem.io") return route.abort();
    if (url.pathname.endsWith("/manifest.json"))
      return route.fulfill({
        json: {
          id: "com.linvo.cinemeta",
          version: "3.0.0",
          name: "Cinemeta",
          resources: ["catalog", "meta"],
          types: ["movie", "series"],
          idPrefixes: ["tt"],
          catalogs: [{ type: "series", id: "top", name: "Popular" }],
        },
      });
    return route.fulfill({ json: url.pathname.includes("/catalog/series/") ? { metas: shows } : { metas: [] } });
  });
  await page.goto(`/?seed&calendar=${wrong}`);
  await page.getByRole("dialog", { name: "Who's watching?" }).getByRole("button", { name: /Felipe/ }).click();
  await page.getByRole("link", { name: "Library", exact: true }).first().click();
  await page.getByRole("link", { name: "Calendar" }).click();
}

const partial = "Some of your series couldn't be loaded, so episodes may be missing here.";

test("a series followed under two ids has its episodes on the calendar", async ({ page }) => {
  await openCalendar(page, "twice");
  await expect(page.getByRole("heading", { name: "Coming up" })).toBeVisible();
  await expect(page.getByRole("link", { name: /Show 1 S1 E5/ })).toHaveCount(2);
  await expect(page.getByText(partial)).toHaveCount(0);
});

test("series that couldn't be loaded aren't taken for no series, and can be asked for again", async ({ page }) => {
  await openCalendar(page, "down");
  await expect(page.getByText("Couldn't load the calendar.")).toBeVisible();
  await expect(page.getByText("No series to follow yet")).toHaveCount(0);
  await page.getByRole("button", { name: "Try again" }).click();
  await expect(page.getByRole("link", { name: /Show 1 S1 E5/ })).toBeVisible();
  await expect(page.getByText("Couldn't load the calendar.")).toHaveCount(0);
});

test("a calendar with some series missing says so next to the others", async ({ page }) => {
  await openCalendar(page, "partial");
  await expect(page.getByText(partial)).toBeVisible();
  await expect(page.getByRole("link", { name: /Show 2 S1 E5/ })).toBeVisible();
  await expect(page.getByRole("link", { name: /Show 1 / })).toHaveCount(0);
  await page.getByRole("button", { name: "Try again" }).click();
  await expect(page.getByRole("link", { name: /Show 1 S1 E5/ })).toBeVisible();
  await expect(page.getByText(partial)).toHaveCount(0);
});

test("a calendar left open overnight goes on to the new day", async ({ page }) => {
  await page.clock.install();
  await openCalendar(page, "");
  const tomorrow = page.getByRole("heading", { name: "Tomorrow" }).locator("time");
  const day = (await tomorrow.getAttribute("datetime"))!;
  await page.clock.fastForward("24:00:00");
  await expect(tomorrow).not.toHaveAttribute("datetime", day);
  await expect(page.getByRole("link", { name: /Show 1 S1 E5/ })).toBeVisible();
});
