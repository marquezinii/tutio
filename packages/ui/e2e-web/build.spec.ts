import { expect, test, type Page } from "@playwright/test";

// The built browser version opens, answers from its real core and keeps what it is told
// (playwright.web.config.ts). Without the internet: what an add-on or TMDB would say is no part of it.

const guide = (page: Page) => page.getByRole("button", { name: "Skip setup" });
const hideSeen = (page: Page) => page.getByRole("checkbox", { name: /^Hide what I've seen/ });
const nav = (page: Page, name: string) => page.getByRole("link", { name, exact: true }).first().click();

test("the built program opens, and its database is still there after a reload", async ({ page, context }) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.stack ?? String(e)));
  // Refused here too, and not only by the browser's own rule (playwright.web.config.ts).
  await context.route(/^https?:\/\/(?!127\.0\.0\.1[:/])/, (route) => route.abort());

  // A first visit: the core made its database, and nobody has been through the guide yet.
  await page.goto("/");
  await guide(page).click();
  await expect(guide(page)).toHaveCount(0);
  await nav(page, "Settings");
  await expect(hideSeen(page)).not.toBeChecked();
  await hideSeen(page).focus();
  await page.keyboard.press("Space");
  await expect(hideSeen(page)).toBeChecked();
  // The core takes one thing at a time: once it answers this, the switch is written.
  await nav(page, "Library");
  await expect(page.getByText("Your library is empty")).toBeVisible();

  // The page and its worker start over, and read what was said from the browser's storage.
  await page.reload();
  await expect(page.getByText("Your library is empty")).toBeVisible();
  await expect(guide(page)).toHaveCount(0);
  await nav(page, "Settings");
  await expect(hideSeen(page)).toBeChecked();
  expect(errors).toEqual([]);
});
