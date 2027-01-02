import { expect, test, type BrowserContext, type Page } from "@playwright/test";
import { EPISODES, pause, playSeries, position, tell, watch, webVersion } from "./web";

// The web version's tab (src/lib/web.svelte.ts, apps/web/worker.js): one tab at a time has the
// database, a tab takes it over from another, and what happens when it doesn't open.

const elsewhere = (page: Page) => page.getByRole("heading", { name: "Tutio is open in another tab" });
const useHere = (page: Page) => page.getByRole("button", { name: "Use here" });
const home = (page: Page) => page.getByRole("link", { name: /Long Film/ }).first();

/** Another tab, which takes Tutio over from the ones open. */
async function takeOver(context: BrowserContext): Promise<Page> {
  const page = await context.newPage();
  await page.goto("/");
  await expect(elsewhere(page)).toBeVisible();
  await useHere(page).click();
  await expect(elsewhere(page)).toHaveCount(0);
  return page;
}

const PROFILES = [
  { id: 1, uid: "a", name: "Felipe", color: "#8CB476", avatar: "a02", position: 0 },
  { id: 2, uid: "b", name: "Ana", color: "#C88CB4", avatar: "a14", position: 1, locked: true },
];

test("a tab taken back shows who the other one left in use, not who it had", async ({ page, context }) => {
  const core = await webVersion(context);
  core.answers.profiles_list = { profiles: PROFILES, active: 1 };
  await page.goto("/");
  const gate = (p: Page) => p.getByRole("dialog", { name: "Who's watching?" });
  await gate(page).getByRole("button", { name: /Felipe/ }).click();
  await expect(home(page)).toBeVisible();
  const other = await takeOver(context);
  await expect(gate(other)).toBeVisible();
  await expect(elsewhere(page)).toBeVisible();
  // There, Ana came in with her PIN.
  core.answers.profiles_list = { profiles: PROFILES, active: 2 };
  await useHere(page).click();
  // Nobody chose her here: her films wait behind the question, and her PIN.
  await expect(gate(page)).toBeVisible();
  await expect(home(page)).toHaveCount(0);
});

test("a film that was open in a tab taken back doesn't undo the place another tab saved", async ({ page, context }) => {
  const core = await webVersion(context, { "a.wav": {} });
  await watch(page);
  await expect(pause(page)).toBeVisible();
  await expect.poll(() => position(page)).toBeGreaterThan(1);
  const other = await takeOver(context);
  await expect(home(other)).toBeVisible();
  await expect(elsewhere(page)).toBeVisible();
  const from = core.asked.length;
  await useHere(page).click();
  await expect.poll(() => core.asked.slice(from).map((a) => a.cmd)).toContain("web_caps");
  await page.waitForTimeout(500);
  expect(core.asked.slice(from).filter((a) => a.cmd === "progress_save")).toEqual([]);
  await expect(home(page)).toBeVisible();
  await expect(elsewhere(other)).toBeVisible();
});

test("a tab that let go doesn't reach for the database again by itself", async ({ page, context }) => {
  const core = await webVersion(context);
  await page.goto("/");
  await expect(home(page)).toBeVisible();
  // As another tab does, a moment before its worker asks for the database.
  await page.evaluate(() => {
    const other = new BroadcastChannel("tutio-owner");
    other.postMessage("take");
  });
  await expect(elsewhere(page)).toBeVisible();
  // Coming back to the tab syncs: a command like any other the page may still send.
  const from = core.asked.length;
  await page.evaluate(() => document.dispatchEvent(new Event("visibilitychange")));
  await page.waitForTimeout(1500);
  expect(core.asked.slice(from)).toEqual([]);
  expect(page.workers()).toHaveLength(0);
  await expect(elsewhere(page)).toBeVisible();
});

test("the browser is asked to keep the data once a film plays, and once only", async ({ page, context }) => {
  const core = await webVersion(context, EPISODES);
  await page.addInitScript(() => {
    const asked = Object.assign(window, { asked: 0 });
    navigator.storage.persist = async () => !!++asked.asked;
  });
  const times = () => page.evaluate(() => (window as unknown as { asked: number }).asked);
  await page.goto("/");
  await expect(home(page)).toBeVisible();
  expect(await times()).toBe(0);
  await playSeries(page, core);
  expect(await times()).toBe(1);
  await page.getByRole("button", { name: "Next episode", exact: true }).click();
  await expect(page).toHaveURL(/v=tt5000%3A1%3A2/);
  await expect(pause(page)).toBeVisible();
  expect(await times()).toBe(1);
});

test.describe("a database that doesn't open", () => {
  const failed = (page: Page) => page.getByRole("alert").getByRole("heading", { name: "Tutio couldn't start" });
  const startOver = (page: Page) => page.getByRole("button", { name: /start over/i });

  /** The folder the core keeps it in, as a visit before this one left it. */
  async function leaveDatabase(page: Page) {
    await page.goto("/src/app.css");
    await page.evaluate(async () => {
      const dir = await (await navigator.storage.getDirectory()).getDirectoryHandle(".opfs-sahpool", { create: true });
      await dir.getFileHandle("0", { create: true });
    });
  }
  const databases = (page: Page) =>
    page.evaluate(async () => {
      const names: string[] = [];
      for await (const name of (await navigator.storage.getDirectory()).keys()) names.push(name);
      return names;
    });

  test("can be started over, asked twice", async ({ page, context }) => {
    const core = await webVersion(context);
    let broken = true;
    core.answers.start = () => {
      if (broken) throw "storage_damaged: database disk image is malformed";
    };
    await leaveDatabase(page);
    await page.goto("/");
    await expect(failed(page)).toBeVisible();
    await expect(page.getByText("Check that there's free space")).toHaveCount(0);
    await startOver(page).click();
    expect(await databases(page)).toEqual([".opfs-sahpool"]);
    broken = false;
    await page.getByRole("button", { name: "Press again to erase it all" }).click();
    await expect(home(page)).toBeVisible();
    expect(await databases(page)).toEqual([]);
  });

  test("says to look at the space first when it isn't damaged", async ({ page, context }) => {
    const core = await webVersion(context);
    core.answers.start = () => {
      throw "storage_failed: disk I/O error";
    };
    await leaveDatabase(page);
    await page.goto("/");
    await expect(failed(page)).toBeVisible();
    await expect(page.getByText("Check that there's free space")).toBeVisible();
    // A lasting failure would leave no way in without it (R-SYNC-14).
    await expect(startOver(page)).toBeVisible();
  });

  test("isn't offered up when it was the program that didn't come", async ({ page, context }) => {
    await webVersion(context);
    await context.route("**/pkg/tutio_web.js", (route) =>
      route.fulfill({ contentType: "text/javascript", body: `export default async () => { throw new TypeError("Failed to fetch"); }; export const start = 0, call = 0;` }),
    );
    await leaveDatabase(page);
    await page.goto("/");
    await expect(failed(page)).toBeVisible();
    // Nor is the browser's storage blamed for it: reloading is what may help.
    await expect(page.getByText("Tutio didn't finish loading.")).toBeVisible();
    await page.waitForTimeout(300);
    await expect(startOver(page)).toHaveCount(0);
  });

  test("nor when not even the worker came", async ({ page, context }) => {
    await webVersion(context);
    await context.route("**/tutio-worker.js", (route) => route.abort());
    await page.goto("/");
    await expect(failed(page)).toBeVisible();
    await expect(page.getByText("Tutio didn't finish loading.")).toBeVisible();
    await expect(startOver(page)).toHaveCount(0);
  });

  test("nor when this browser keeps none", async ({ page, context }) => {
    const core = await webVersion(context);
    core.answers.start = () => {
      throw "SecurityError";
    };
    await page.goto("/");
    await expect(failed(page)).toBeVisible();
    await expect(page.getByText("This browser won't let Tutio keep its data.")).toBeVisible();
    await page.waitForTimeout(300);
    await expect(startOver(page)).toHaveCount(0);
  });
});

test.describe("in the browser's own language", () => {
  test.use({ locale: "pt-BR" });

  test("a tab says that another one has Tutio, before it can read the language chosen", async ({ page, context }) => {
    await webVersion(context);
    await page.goto("/");
    await expect(home(page)).toBeVisible();
    const other = await context.newPage();
    await other.goto("/");
    await expect(other.getByRole("heading", { name: "O Tutio está aberto em outra aba" })).toBeVisible();
  });

  test("and that it couldn't start", async ({ page, context }) => {
    const core = await webVersion(context);
    core.answers.start = () => {
      throw "SecurityError";
    };
    await page.goto("/");
    await expect(page.getByRole("heading", { name: "O Tutio não conseguiu abrir" })).toBeVisible();
  });
});

// Tapped in a browser, a link that opens a site: the test only wants to know which.
const opened = (page: Page) =>
  page.evaluate(() => {
    const w = window as unknown as { opened: string[] };
    w.opened = [];
    window.open = (url) => (w.opened.push(String(url)), null);
  });

test("an add-on that needs setting up says so and opens the page where that is done", async ({ context, page }) => {
  const core = await webVersion(context);
  core.answers.addon_install = () => {
    throw "addon_needs_setup";
  };
  await page.goto("/addons");
  await opened(page);
  await page.getByLabel("Add-on address").fill("addon.example/manifest.json");
  await page.getByRole("button", { name: "Install", exact: true }).first().click();
  await expect(page.getByRole("alert")).toHaveText(/has to be set up first/);
  // What was typed stays, and so does the way to the add-on's page.
  await expect(page.getByLabel("Add-on address")).toHaveValue("addon.example/manifest.json");
  await page.getByRole("button", { name: "Configure" }).click();
  expect(await page.evaluate(() => (window as unknown as { opened: string[] }).opened)).toEqual(["https://addon.example/configure"]);
});

const installed = (id: string, name: string) => ({
  transportUrl: `https://${id}.example/manifest.json`,
  enabled: true,
  manifest: { id, name, version: "1", description: null, logo: null, types: ["movie"], catalogs: [], resources: [], idPrefixes: null, behaviorHints: { configurable: false, configurationRequired: false, adult: false, p2p: false } },
});

// The ones Tutio installs by itself on the first launch (R-ADD-1) arrive while the page is open.
test("the Add-ons page shows what arrives by itself, and keeps an order still being saved", async ({ context, page }) => {
  const core = await webVersion(context);
  core.answers.addons_list = [];
  await page.goto("/addons");
  await expect(page.getByText("No add-ons yet.")).toBeVisible();
  core.answers.addons_list = [installed("one", "One"), installed("two", "Two")];
  await tell(page, "addons-changed");
  const names = page.locator("li .name");
  await expect(names).toHaveText([/^One/, /^Two/]);
  await expect(page.getByText("No add-ons yet.")).toHaveCount(0);

  // Another change comes in while the new order is on its way to the database.
  let saved = () => {};
  core.answers.addons_reorder = () => new Promise<void>((r) => (saved = r));
  await page.getByRole("button", { name: "Move Two up" }).click();
  await expect(names).toHaveText([/^Two/, /^One/]);
  const from = core.asked.length;
  await tell(page, "addons-changed");
  await expect.poll(() => core.asked.slice(from).map((a) => a.cmd)).toContain("addons_list");
  await page.waitForTimeout(300);
  await expect(names).toHaveText([/^Two/, /^One/]);
  core.answers.addons_list = [installed("two", "Two"), installed("one", "One"), installed("three", "Three")];
  saved();
  await expect(names).toHaveText([/^Two/, /^One/, /^Three/]);
});

// A touch screen shows no tooltip: the words asking for the second tap are on the page (R-ADD-5).
test("removing an add-on says that a second press removes it", async ({ context, page }) => {
  const core = await webVersion(context);
  core.answers.addons_list = [installed("one", "One")];
  await page.goto("/addons");
  await page.getByRole("button", { name: "Remove One" }).click();
  await expect(page.getByText("Press again to remove One")).toBeVisible();
  expect(core.asked.map((a) => a.cmd)).not.toContain("addon_remove");
  await page.getByRole("button", { name: "Press again to remove One" }).click();
  await expect.poll(() => core.asked.map((a) => a.cmd)).toContain("addon_remove");
  await expect(page.getByText("Press again to remove One")).toHaveCount(0);
});

// R-SET-3: what a restore says stays to be read, and names what the family lock kept out.
test("a restore says it is running, then what it brought and what stayed out", async ({ context, page }) => {
  const core = await webVersion(context);
  let done = () => {};
  const restored = new Promise<void>((r) => (done = r));
  core.answers.backup_import = async () => {
    await restored;
    return { profiles: [{ name: "Felipe", library: 1, progress: 0, watched: 0, lists: 0, listsLeftOut: 0 }], addonsAdded: 0, addonsFailed: [], addonsLocked: 3 };
  };
  await page.goto("/settings");
  const data = page.locator("#dados");
  const file = (text: string) => ({ name: "backup.json", mimeType: "application/json", buffer: Buffer.from(text) });
  await data.locator('input[type="file"]').setInputFiles(file("{}"));
  await expect(data.getByText("Restoring…")).toBeVisible();
  done();
  const said = data.getByRole("status");
  await expect(said).toHaveText("Backup restored: 1 profile, 0 add-ons. 3 add-ons were left out: only the main profile can change add-ons.");
  await expect(data.getByText("Restoring…")).toHaveCount(0);

  core.answers.backup_import = () => {
    throw "backup_wrong_format";
  };
  await data.locator('input[type="file"]').setInputFiles(file("{}"));
  await expect(said).toHaveText("This file isn't a Tutio backup.");
  // A passing note is gone after 3 seconds: too short for a sentence, and for a folder's path.
  await page.waitForTimeout(3500);
  await expect(said).toHaveText("This file isn't a Tutio backup.");
});

// Nuvio is read from a folder on the computer, which a page can't open (J-1).
test("importing in a browser is from Stremio or a list, never from Nuvio", async ({ context, page }) => {
  const core = await webVersion(context);
  core.answers.import_origins = { nuvio: null };
  await page.goto("/settings");
  await page.getByRole("link", { name: "Import from Stremio", exact: true }).click();
  await expect(page.getByRole("heading", { name: "Sign in with your Stremio account" })).toBeVisible();
  await expect(page.getByText("Nuvio")).toHaveCount(0);
  await page.getByRole("button", { name: /IMDb CSV/ }).click();
  await expect(page.getByLabel("Or paste a list here")).toBeVisible();
});

// What is done here is in this browser alone until there is an account: the account section says so.
test("without an account, Settings says where what you do here is kept", async ({ context, page }) => {
  await webVersion(context);
  await page.goto("/settings");
  await expect(page.locator("#sync")).toContainText("stays only in this browser");
  await expect(page.locator("#sync")).toContainText("is lost if you clear its data");
});

// What the account says of itself is a whole sentence here: beside the button, on a phone, it was
// a column of single words with the button over it.
test("on a phone an account whose sign-in expired says so in lines that can be read", async ({ context, page }) => {
  await page.setViewportSize({ width: 360, height: 740 });
  const core = await webVersion(context);
  core.answers.sync_status = { available: true, email: "ana@example.com", lastSync: 1, error: null, needsSignIn: true };
  await page.goto("/settings#conta");
  const account = page.locator("#sync .account");
  await expect(account.getByText("This device's sign-in has expired")).toBeVisible();
  const said = (await account.locator(".who").boundingBox())!;
  const now = (await account.getByRole("button", { name: "Sync now" }).boundingBox())!;
  expect(said.width).toBeGreaterThan(180);
  expect(now.y).toBeGreaterThanOrEqual(said.y + said.height);
});

// The browser keeps no safety backup (R-SYNC-14): the warning says so, and how to make one.
test("signing out with changes the account doesn't have says they would be lost", async ({ context, page }) => {
  const core = await webVersion(context);
  core.answers.sync_status = { available: true, email: "ana@example.com", lastSync: 1, error: null, needsSignIn: false };
  core.answers.sync_sign_out = () => {
    throw "sync_unsent";
  };
  await page.goto("/settings");
  await page.getByRole("button", { name: "Sign out", exact: true }).click();
  await page.getByRole("button", { name: "Sign out of this device" }).click();
  const warning = page.getByText("Some changes haven't reached your account yet");
  await expect(warning).toContainText("they are lost");
  await expect(warning).toContainText("Export backup");
  await expect(warning).not.toContainText("Restore backup");
});
