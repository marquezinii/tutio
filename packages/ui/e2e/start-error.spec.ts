import { devices, expect, test, type Page } from "@playwright/test";
import { askedOf, inApp } from "./app";

// The Android app that couldn't open its data (StartError.svelte): the one screen there is.

const { defaultBrowserType: _, ...phone } = devices["Pixel 7"];
test.use(phone);
test.beforeEach(({ page }) => inApp(page));

const failed = (page: Page) => page.getByRole("alert").filter({ has: page.getByRole("heading", { name: "Tutio couldn't start" }) });
const open = (page: Page, reason: string, update: string) =>
  page.goto(`/?startError=${encodeURIComponent(reason)}&update=${update}`);

test("a full disk isn't told as lost data", async ({ page }) => {
  await open(page, "storage_failed: database or disk is full", "none");
  await expect(failed(page)).toContainText("Check that there's free space");
  await expect(failed(page)).not.toContainText("clearing the app's storage");
  await expect(failed(page)).toContainText("database or disk is full");
});

test("damaged data says how to start fresh", async ({ page }) => {
  await open(page, "storage_damaged: file is not a database", "none");
  await expect(failed(page)).toContainText("clearing the app's storage");
  await expect(failed(page)).not.toContainText("Check that there's free space");
});

// The version that can't open the data has to be able to get the one that can.
test("a newer version can be looked for and installed from there", async ({ page }) => {
  await open(page, "storage_failed: no such column: x", "none");
  await page.getByRole("button", { name: "Check for updates" }).click();
  await expect(page.getByRole("button", { name: "Checking…" })).toBeDisabled();
  await expect(failed(page).getByRole("status")).toHaveText("You're on the latest version");

  await open(page, "storage_failed: no such column: x", "confirm");
  await page.getByRole("button", { name: "Install now" }).click();
  await expect(failed(page).getByRole("status")).toHaveText("Couldn't install right now. Try again in a moment.");
  expect(await askedOf(page, "update_apply")).toHaveLength(1);
});
