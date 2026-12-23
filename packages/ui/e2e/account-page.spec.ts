import { readFileSync } from "node:fs";
import { expect, test, type Page } from "@playwright/test";

// The account's web page (site/app) as it is served, over a stand-in for the sync server.
const file = (name: string) => readFileSync(new URL(`../../../site/app/src/${name}`, import.meta.url), "utf8");
const TYPES: Record<string, string> = { html: "text/html", mjs: "text/javascript", css: "text/css" };

const sync = "https://sync.example";

/** Serves the page's own files on https://app.example/account. */
const servePage = (page: Page) =>
  page.route("https://app.example/**", (route) => {
    const name = new URL(route.request().url()).pathname.slice(1);
    const body = name === "account" ? "account.html" : name;
    if (!/^(account\.(html|mjs|css)|ui\.mjs|strings\.mjs)$/.test(body)) return route.fulfill({ status: 404 });
    return route.fulfill({
      contentType: TYPES[body.split(".").pop()!],
      body: file(body).replace("{{SYNC_URL}}", sync).replace("{{SYNC_KEY}}", "public-key"),
    });
  });

for (const has of ["denies", "lacks"]) {
  test(`a browser that ${has} the tab's storage still shows the sign-in`, async ({ page }) => {
    await page.addInitScript((has) => {
      Object.defineProperty(window, "sessionStorage", {
        get() {
          if (has === "lacks") return null;
          throw new DOMException("denied", "SecurityError");
        },
      });
    }, has);
    await servePage(page);
    await page.goto("https://app.example/account?lang=en");
    await expect(page.getByLabel("Email")).toBeVisible();
  });
}

test("a profile deleted meanwhile leaves the list, with the reason on the page", async ({ page }) => {
  const row = (uid: string, name: string, position: number) => ({ uid, name, position, color: "#4488cc", avatar: "a01", pin: null, kids: false });
  let profiles = [row("p1", "Ana", 0), row("p2", "Theo", 1)];
  await servePage(page);
  await page.route(`${sync}/**`, (route) => {
    const url = new URL(route.request().url());
    const headers = { "Access-Control-Allow-Origin": "*", "Access-Control-Allow-Headers": "*", "Access-Control-Allow-Methods": "*" };
    if (route.request().method() === "OPTIONS") return route.fulfill({ status: 204, headers });
    const json = (body: unknown) => route.fulfill({ headers, json: body });
    if (url.pathname === "/auth/v1/token") {
      return json({ access_token: "a", refresh_token: "r", expires_in: 3600, user: { id: "u1", email: "ana@example.com" } });
    }
    if (url.pathname === "/rest/v1/profiles") {
      // Deleted on another device just before: the change finds no row.
      if (route.request().method() === "PATCH") {
        profiles = profiles.filter((p) => p.uid !== "p2");
        return json([]);
      }
      return json(profiles);
    }
    return json([]);
  });

  await page.goto("https://app.example/account?lang=en");
  await page.getByLabel("Email").fill("ana@example.com");
  await page.getByLabel("Password", { exact: true }).fill("secret-pass");
  await page.getByRole("button", { name: "Sign in", exact: true }).click();
  const list = page.locator(".profiles > li");
  await expect(list).toHaveCount(2);
  await list.filter({ hasText: "Theo" }).getByRole("button", { name: /kids/i }).click();
  await expect(list).toHaveCount(1);
  await expect(page.getByText("This profile no longer exists. The list was refreshed.")).toBeVisible();
});
