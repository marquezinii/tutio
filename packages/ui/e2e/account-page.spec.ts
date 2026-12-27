import { existsSync, readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { expect, test, type Page, type Route } from "@playwright/test";

// The account's web page (site/app) as it is served, over a stand-in for the sync server.
const at = (path: string) => fileURLToPath(new URL(`../../../${path}`, import.meta.url));
const TYPES: Record<string, string> = { html: "text/html", mjs: "text/javascript", css: "text/css", webp: "image/webp", woff2: "font/woff2", png: "image/png" };

const sync = "https://sync.example";

/** Serves the page's own files on https://app.example/account, and the pictures it borrows. */
const servePage = (page: Page) =>
  page.route("https://app.example/**", (route) => {
    const name = new URL(route.request().url()).pathname.slice(1);
    const own = name === "account" ? "account.html" : name;
    const file = /^[\w-]+\.(html|mjs|css)$/.test(own)
      ? at(`site/app/src/${own}`)
      : own.startsWith("avatars/")
        ? at(`packages/ui/static/${own}`)
        : at(own === "mark-dark.png" ? "site/public/img/mark-dark.png" : `site/public/${own}`);
    if (!existsSync(file)) return route.fulfill({ status: 404 });
    const type = own.split(".").pop()!;
    const body = readFileSync(file);
    return route.fulfill({
      contentType: TYPES[type],
      body: type === "html" ? body.toString("utf8").replace("{{SYNC_URL}}", sync).replace("{{SYNC_KEY}}", "public-key") : body,
    });
  });

type Row = Record<string, unknown>;
const profile = (uid: string, name: string, position: number, more: Row = {}): Row => ({
  uid,
  name,
  position,
  color: "#4488cc",
  avatar: `a0${position + 1}`,
  pin: null,
  kids: false,
  updated_at: 5,
  ...more,
});

const DAY = 86_400;
const NOON = Date.UTC(2026, 11, 20, 15) / 1000;

/** The account the server holds; the tests read what the page left in it. */
const household = () => ({
  profiles: [profile("p1", "Ana", 0), profile("p2", "Theo", 1)],
  settings: [
    { key: "account.owner", value: "p1", updated_at: 5 },
    { key: "account.prefs.p1", value: JSON.stringify({ lang: "pt-BR", subScale: 1.2, fromTheFuture: 1 }), updated_at: 9_000_000_000 },
  ] as Row[],
  progress: [
    { profile_uid: "p1", video_id: "tt9:1:3", meta_id: "tt9", meta_type: "series", name: "The Bear", position_secs: 400, duration_secs: 1000, updated_at: NOON },
    { profile_uid: "p1", video_id: "tt2", meta_id: "tt2", meta_type: "movie", name: "=Heat", position_secs: 100, duration_secs: 1000, updated_at: NOON - 3 * DAY },
  ] as Row[],
  watched: [
    { profile_uid: "p1", item_id: "tt9:1:1", meta_id: "tt9", meta_type: "series", name: "The Bear", marked_at: NOON - DAY, updated_at: NOON - DAY },
    { profile_uid: "p1", item_id: "tt9:1:2", meta_id: "tt9", meta_type: "series", name: "The Bear", marked_at: NOON - DAY, updated_at: NOON - DAY },
    { profile_uid: "p1", item_id: "tt3", meta_id: "tt3", meta_type: "movie", name: "Amélie", marked_at: NOON - 2 * DAY, updated_at: NOON - 2 * DAY },
  ] as Row[],
  sessions: [
    { id: "s-tv", seen_at: "2026-12-20T15:00:00Z", user_agent: "Tutio/1.2.2026 (Windows)", current: false },
    { id: "s-old", seen_at: "2026-12-01T15:00:00Z", user_agent: "Tutio/1.1.2026", current: false },
    { id: "s-tab", seen_at: "2026-12-23T15:00:00Z", user_agent: "Mozilla/5.0 (Linux; Android 16) Chrome/143.0 Mobile Safari/537.36", current: true },
  ] as Row[] | null,
  email: "ana@example.com",
  /** What was asked of GoTrue, in order. */
  asked: [] as string[],
  /** How many sessions were opened; the ids of the ones ended from the page. */
  opened: 0,
  ended: [] as unknown[],
});
type Server = ReturnType<typeof household>;

/** Rows a PostgREST address finds: `column=eq.value`, which is all the page filters by. */
function found(rows: Row[], url: URL): Row[] {
  const wanted = [...url.searchParams].filter(([, v]) => v.startsWith("eq.")).map(([k, v]) => [k, v.slice(3)]);
  return rows.filter((r) => wanted.every(([k, v]) => String(r[k] ?? (k === "deleted" ? false : "")) === v));
}

type Answer = { status?: number; json: unknown } | undefined;
async function serveSync(page: Page, server: Server, answers: (url: URL, method: string) => Answer | Promise<Answer> = () => undefined) {
  // The token says which session it is and what opened it, as GoTrue's do.
  const session = (method: string) => {
    const claims = { session_id: `tab-${++server.opened}`, amr: [{ method, timestamp: 1 }] };
    return { access_token: `h.${Buffer.from(JSON.stringify(claims)).toString("base64url")}.s`, refresh_token: "r", expires_in: 3600, user: { id: "u1", email: server.email } };
  };
  await page.route(`${sync}/**`, async (route: Route) => {
    const request = route.request();
    const [url, method] = [new URL(request.url()), request.method()];
    const headers = { "Access-Control-Allow-Origin": "*", "Access-Control-Allow-Headers": "*", "Access-Control-Allow-Methods": "*", "Access-Control-Expose-Headers": "*" };
    if (method === "OPTIONS") return route.fulfill({ status: 204, headers });
    const json = (body: unknown, status = 200) => route.fulfill({ status, headers, json: body });
    const own = await answers(url, method);
    if (own) return json(own.json, own.status);
    const sent = request.postDataJSON() as Row | Row[] | null;
    if (url.pathname.startsWith("/auth/v1/")) server.asked.push(`${method} ${url.pathname.slice(9)}${url.search}`);
    if (url.pathname === "/auth/v1/token") return json(session("password"));
    if (url.pathname === "/auth/v1/user" || url.pathname === "/auth/v1/logout") return json({});
    if (url.pathname === "/auth/v1/verify") {
      const { email, token, type } = sent as { email: string; token: string; type: string };
      if (token !== "12345678") return json({ error_code: "otp_expired", msg: "Token has expired or is invalid" }, 403);
      if (type === "email") return json(session("otp"));
      if (email === server.email) return json({ msg: "Confirmation accepted. Please proceed to confirm the other email" });
      server.email = email;
      return json(session("otp"));
    }
    if (url.pathname === "/rest/v1/rpc/tutio_sessions") return server.sessions ? json(server.sessions) : json({ code: "PGRST202" }, 404);
    if (url.pathname === "/rest/v1/rpc/tutio_end_session") {
      server.ended.push((sent as Row).p_session);
      server.sessions = server.sessions!.filter((s) => s.id !== (sent as Row).p_session);
      return json(null);
    }
    const table = url.pathname.split("/").pop() as "profiles" | "settings" | "progress" | "watched";
    const rows = server[table] as Row[] | undefined;
    if (!rows) return method === "HEAD" ? route.fulfill({ headers: { ...headers, "content-range": "0-0/120" } }) : json([]);
    if (method === "HEAD") return route.fulfill({ headers: { ...headers, "content-range": `0-0/${rows.length}` } });
    if (method === "POST") {
      for (const row of sent as Row[]) {
        const same = rows.find((r) => (table === "settings" ? r.key === row.key : table === "watched" ? r.item_id === row.item_id : r.uid === row.uid));
        if (same) Object.assign(same, row);
        else rows.push({ ...row });
      }
      return json(null, 201);
    }
    const hit = found(rows, url);
    if (method === "PATCH") for (const row of hit) Object.assign(row, sent);
    return json(method === "GET" && url.searchParams.has("offset") ? hit.slice(Number(url.searchParams.get("offset"))) : hit);
  });
}

async function signIn(page: Page, hash = "") {
  await page.goto(`https://app.example/account?lang=en${hash}`);
  await page.getByLabel("Email").fill("ana@example.com");
  await page.getByLabel("Password", { exact: true }).fill("secret-pass");
  await page.getByRole("button", { name: "Sign in", exact: true }).click();
}

const prefsOf = (server: Server, uid: string) => JSON.parse(String(server.settings.find((r) => r.key === `account.prefs.${uid}`)?.value ?? "null"));
const heading = (page: Page) => page.getByRole("heading", { level: 1 });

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

test("each part of the account has its address, and Back goes where it says", async ({ page }) => {
  await servePage(page);
  await serveSync(page, household());
  await signIn(page);
  await expect(heading(page)).toHaveText("Overview");
  const parts = page.getByRole("navigation", { name: "Parts of your account" });
  await parts.getByRole("link", { name: "Profiles" }).click();
  await expect(heading(page)).toHaveText("Profiles");
  await expect(heading(page)).toBeFocused();
  await expect(parts.getByRole("link", { name: "Profiles" })).toHaveAttribute("aria-current", "page");
  await page.getByRole("link", { name: /Theo/ }).click();
  await expect(heading(page)).toHaveText("Theo");
  // The other language opens on the same screen.
  await expect(page.locator("[data-other-lang]")).toHaveAttribute("href", "?lang=pt-BR#profile/p2");
  await page.goBack();
  await expect(heading(page)).toHaveText("Profiles");
  await page.reload();
  await expect(heading(page)).toHaveText("Profiles");
});

test("a person's language and subtitles are changed here, and nothing else they chose is lost", async ({ page }) => {
  const server = household();
  await servePage(page);
  await serveSync(page, server);
  await signIn(page, "#profile/p1");
  const lang = page.getByLabel("Tutio's language");
  await expect(lang).toHaveValue("pt-BR");
  await lang.selectOption("fr");
  await expect(page.getByText("Saved. Your devices get it on their next sync.")).toBeVisible();
  await page.getByLabel("Skip intros and recaps").check();
  await page.getByLabel("Subtitle language").selectOption({ label: "Italiano" });
  await page.getByRole("radio", { name: "Yellow" }).check({ force: true });
  await expect
    .poll(() => prefsOf(server, "p1"))
    .toEqual({ lang: "fr", subScale: 1.2, fromTheFuture: 1, autoSkip: true, subLangs: "it,ita,en,eng", subColor: "#FFE14D" });
  // Dated after the server's copy, even one from a device whose clock runs ahead.
  expect(server.settings.find((r) => r.key === "account.prefs.p1")!.updated_at).toBeGreaterThan(9_000_000_000);
  // Nobody else's.
  expect(prefsOf(server, "p2")).toBeNull();
  await page.reload();
  await expect(page.getByLabel("Tutio's language")).toHaveValue("fr");
  await expect(page.getByLabel("Skip intros and recaps")).toBeChecked();
});

test("a choice that couldn't be saved goes back, and says so", async ({ page }) => {
  await servePage(page);
  await serveSync(page, household(), (url, method) => (method === "POST" && url.pathname === "/rest/v1/settings" ? { status: 500, json: {} } : undefined));
  await signIn(page, "#profile/p1");
  await page.getByLabel("Play the next episode").click();
  await expect(page.getByText("Something went wrong. Try again.")).toBeVisible();
  await expect(page.getByLabel("Play the next episode")).toBeChecked();
  await expect(page.getByLabel("Play the next episode")).toBeFocused();
});

test("the subtitle controls keep the keyboard, and all go back when saving fails", async ({ page }) => {
  const server = household();
  let [failing, saves] = [false, 0];
  await servePage(page);
  await serveSync(page, server, (url, method) => {
    if (method !== "POST" || url.pathname !== "/rest/v1/settings") return undefined;
    saves += 1;
    return failing ? { status: 500, json: {} } : undefined;
  });
  await signIn(page, "#profile/p1");
  const size = page.getByRole("slider", { name: "Size" });
  await size.focus();
  for (let i = 0; i < 4; i++) await page.keyboard.press("ArrowRight");
  await expect(size).toHaveValue("1.6");
  await expect.poll(() => prefsOf(server, "p1").subScale).toBe(1.6);
  await expect(size).toBeFocused();
  // One save for the run of presses, not one for each.
  expect(saves).toBe(1);
  await page.getByRole("radio", { name: "White" }).focus();
  await page.keyboard.press("ArrowRight");
  await page.keyboard.press("ArrowRight");
  const chosen = page.locator('[name="sub-color"]:checked');
  const second = await chosen.inputValue();
  expect(second).not.toBe("#FFFFFF");
  await expect.poll(() => prefsOf(server, "p1").subColor).toBe(second);

  failing = true;
  const sample = page.locator(".sample > span");
  const before = await sample.getAttribute("style");
  await page.keyboard.press("ArrowLeft");
  await expect(page.getByText("Something went wrong. Try again.")).toBeVisible();
  await expect(chosen).toHaveValue(second);
  expect(await sample.getAttribute("style")).toBe(before);
});

test("calling off the password question calls off the change", async ({ page }) => {
  const server = household();
  let release = () => {};
  const held = new Promise<void>((done) => (release = done));
  let asked = 0;
  await page.clock.install();
  await servePage(page);
  await serveSync(page, server, async (url) => {
    if (url.pathname === "/auth/v1/token" && ++asked === 2) await held;
    return undefined;
  });
  await signIn(page, "#profile/p2");
  await expect(heading(page)).toHaveText("Theo");
  await page.clock.fastForward("06:00");
  const kids = page.getByRole("button", { name: "Make it a kids profile" });
  await kids.click();
  await page.getByRole("dialog").getByLabel("Password").fill("secret-pass");
  await page.getByRole("dialog").getByRole("button", { name: "Confirm" }).click();
  await expect.poll(() => asked).toBe(2);
  await page.getByRole("dialog").getByRole("button", { name: "Cancel" }).click();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  const answered = page.waitForResponse((r) => r.url().includes("/auth/v1/token"));
  release();
  await answered;
  await expect(kids).toBeEnabled();
  expect(server.profiles.find((p) => p.uid === "p2")!.kids).toBe(false);
});

test("confirming twice makes the change once", async ({ page }) => {
  const server = household();
  let release = () => {};
  const held = new Promise<void>((done) => (release = done));
  await page.clock.install();
  await servePage(page);
  await serveSync(page, server, async (url, method) => {
    if (method === "POST" && url.pathname === "/rest/v1/profiles") await held;
    return undefined;
  });
  await signIn(page, "#profiles");
  await page.getByRole("button", { name: "Add profile" }).click();
  await page.getByLabel("Name").fill("Bia");
  await page.clock.fastForward("06:00");
  const create = page.getByRole("button", { name: "Create profile" });
  await create.click();
  const dialog = page.getByRole("dialog");
  await dialog.getByLabel("Password").fill("secret-pass");
  await page.keyboard.press("Enter");
  // The question goes as soon as it is answered, and the button that was pressed shows the wait.
  await expect(dialog).toHaveCount(0);
  await expect(create).toBeDisabled();
  await page.keyboard.press("Enter");
  release();
  await expect(page.getByText("Bia can start watching.")).toBeVisible();
  expect(server.profiles.map((p) => p.name)).toEqual(["Ana", "Theo", "Bia"]);
});

test("a session that ended while a screen was read asks to sign in", async ({ page }) => {
  let ended = false;
  await servePage(page);
  await serveSync(page, household(), (url) => (ended && url.pathname.startsWith("/rest/") ? { status: 401, json: { code: "PGRST301", message: "JWT expired" } } : undefined));
  await signIn(page);
  await expect(heading(page)).toHaveText("Overview");
  ended = true;
  await page.getByRole("navigation", { name: "Parts of your account" }).getByRole("link", { name: "Devices" }).click();
  await expect(page.getByText("The session ended. Sign in again.")).toBeVisible();
  await expect(page.getByLabel("Email")).toBeVisible();
});

test("a slow answer never takes somebody off the screen they went to", async ({ page }) => {
  const server = household();
  let release = () => {};
  const held = new Promise<void>((done) => (release = done));
  let changed = false;
  await servePage(page);
  await serveSync(page, server, async (url, method) => {
    if (method === "PATCH") changed = true;
    else if (changed && url.pathname === "/rest/v1/profiles") await held;
    return undefined;
  });
  await signIn(page, "#profile/p2");
  await expect(heading(page)).toHaveText("Theo");
  await page.getByRole("button", { name: "Make it a kids profile" }).click();
  await expect.poll(() => server.profiles.find((p) => p.uid === "p2")!.kids).toBe(true);
  await page.getByRole("navigation", { name: "Parts of your account" }).getByRole("link", { name: "Security" }).click();
  await page.getByRole("button", { name: "Change email" }).click();
  await page.getByLabel("New email").fill("ana@new.example");
  const answered = page.waitForResponse((r) => r.url().includes("/rest/v1/profiles?"));
  release();
  await answered;
  await expect(page.getByText("Theo is now a kids profile")).toBeVisible();
  await expect(page.getByLabel("New email")).toHaveValue("ana@new.example");
  // What came is what the next screen shows.
  await page.getByRole("navigation", { name: "Parts of your account" }).getByRole("link", { name: "Profiles" }).click();
  await expect(page.locator(".profiles > li").filter({ hasText: "Theo" })).toContainText("Kids");
});

test("what was watched: one line per title, taken out one at a time or all at once", async ({ page }) => {
  const server = household();
  await servePage(page);
  await serveSync(page, server);
  await signIn(page, "#profile/p1");
  await page.getByRole("link", { name: "See history" }).click();
  await expect(heading(page)).toHaveText("Ana's history");
  const lines = page.locator(".history > li");
  await expect(lines).toHaveCount(3);
  await expect(lines.nth(0)).toContainText("The Bear");
  await expect(lines.nth(0)).toContainText("2 episodes watched · stopped at 40%");
  await expect(lines.nth(2)).toContainText("stopped at 10%");

  const [file] = await Promise.all([page.waitForEvent("download"), page.getByRole("button", { name: "Download as CSV" }).click()]);
  expect(file.suggestedFilename()).toBe("tutio-history.csv");
  const csv = readFileSync(await file.path(), "utf8");
  expect(csv).toContain('"The Bear","S1 E3","Series","40%"');
  expect(csv).toContain('"\'=Heat"');

  await page.getByRole("button", { name: "Remove The Bear from the history" }).click();
  await expect(page.getByText("The Bear was removed from the history.")).toBeVisible();
  await expect(lines).toHaveCount(2);
  await expect(page.getByRole("button", { name: "Remove Amélie from the history" })).toBeFocused();
  const gone = [...server.progress, ...server.watched].filter((r) => r.deleted);
  // Then the devices are told to forget the time spent on it too (R-LIB-14), and that the one
  // stopped midway isn't watched either, whatever Trakt says (R-TRK-4).
  expect(gone.map((r) => r.item_id ?? r.video_id)).toEqual(["tt9:1:3", "tt9:1:1", "tt9:1:2", "viewing|tt9", "tt9:1:3"]);

  await page.getByRole("button", { name: "Clear the history" }).click();
  await page.getByRole("button", { name: "Clear everything" }).click();
  await expect(page.getByText("Ana's history was cleared.")).toBeVisible();
  await expect(page.getByText("Nothing here yet.")).toBeVisible();
  expect([...server.progress, ...server.watched].every((r) => r.deleted)).toBe(true);
});

test("the devices signed in, each one named, and signed out from here", async ({ page }) => {
  const server = household();
  await servePage(page);
  await serveSync(page, server);
  await signIn(page, "#devices");
  const lines = page.locator(".devices > li");
  await expect(lines).toHaveCount(3);
  await expect(lines.nth(0)).toContainText("Chrome on Android");
  await expect(lines.nth(0)).toContainText("This browser");
  await expect(lines.nth(0).getByRole("button")).toHaveCount(0);
  await expect(lines.nth(1)).toContainText("Tutio on Windows");
  await page.getByRole("button", { name: "Sign out on Tutio on Windows" }).click();
  await expect(page.getByText("Tutio on Windows was signed out.")).toBeVisible();
  await expect(lines).toHaveCount(2);
  await page.getByRole("button", { name: "Sign out everywhere else" }).click();
  await page.getByRole("button", { name: "Confirm" }).click();
  await expect(page.getByText("Your other devices were signed out.")).toBeVisible();
  expect(server.asked).toContain("POST logout?scope=others");
});

test("a tab that was closed is no device any more once somebody signs in again", async ({ page, context }) => {
  const server = household();
  const next = await context.newPage();
  for (const tab of [page, next]) {
    await servePage(tab);
    await serveSync(tab, server);
    await signIn(tab);
    await expect(heading(tab)).toHaveText("Overview");
    if (tab === page) await page.close();
  }
  await expect.poll(() => server.ended).toEqual(["tab-1"]);
});

test("a server that can't list the devices yet still signs them all out", async ({ page }) => {
  await servePage(page);
  await serveSync(page, { ...household(), sessions: null });
  await signIn(page, "#devices");
  await expect(page.getByText("Devices can't be listed yet.")).toBeVisible();
  await expect(page.getByRole("button", { name: "Sign out everywhere else" })).toBeEnabled();
});

test("the email changes once both addresses answer with their code", async ({ page }) => {
  const server = household();
  await servePage(page);
  await serveSync(page, server);
  await signIn(page, "#security");
  await page.getByRole("button", { name: "Change email" }).click();
  await page.getByLabel("New email").fill("ana@new.example");
  await page.getByRole("button", { name: "Send the codes" }).click();
  await page.getByLabel("Code sent to ana@example.com").fill("1234 5678");
  await page.getByLabel("Code sent to ana@new.example").fill("00000000");
  await page.getByRole("button", { name: "Confirm the change" }).click();
  // The first code was good, and works only once: only the other is asked for again.
  await expect(page.getByText("Wrong or expired code.")).toBeVisible();
  await expect(page.getByLabel("Code sent to ana@example.com")).toBeDisabled();
  await page.getByLabel("Code sent to ana@new.example").fill("12345678");
  await page.getByRole("button", { name: "Confirm the change" }).click();
  await expect(page.getByText("Done: you now sign in with ana@new.example.")).toBeVisible();
  await expect(page.getByText("Signed in as ana@new.example")).toBeVisible();
});

test("whoever forgot the password sets another with a code from the email", async ({ page }) => {
  const server = household();
  await page.clock.install();
  await servePage(page);
  await serveSync(page, server);
  await signIn(page, "#security");
  await page.getByRole("button", { name: "Change password" }).click();
  const current = page.getByLabel("Current password");
  await expect(current).toBeFocused();
  const dialog = page.getByRole("dialog");
  const getCode = async () => {
    await page.getByRole("button", { name: "Forgot it? Get a code by email" }).click();
    await expect(dialog.getByText("a code is on its way")).toBeVisible();
    await dialog.getByLabel("Code from the email").fill("1234 5678");
    await dialog.getByRole("button", { name: "Confirm" }).click();
    await expect(dialog).toHaveCount(0);
  };
  await getCode();
  await expect(current).toBeHidden();
  await expect(page.getByText("so the current password isn't needed")).toBeVisible();
  const next = page.getByLabel("New password");
  await expect(next).toBeFocused();
  await next.fill("a brand new one");
  // Left there for longer than a code counts: asked again, and nothing was changed.
  await page.clock.fastForward("06:00");
  await page.getByRole("button", { name: "Save new password" }).click();
  await expect(page.getByText("You signed in more than 5 minutes ago.")).toBeVisible();
  await expect(current).toBeFocused();
  expect(server.asked).not.toContain("PUT user");
  await getCode();
  await expect(next).toHaveValue("a brand new one");
  await page.getByRole("button", { name: "Save new password" }).click();
  await expect(page.getByText("Password changed.")).toBeVisible();
  expect(server.asked.filter((a) => a.startsWith("PUT") || a.includes("password"))).toEqual(["POST token?grant_type=password", "PUT user"]);
});

test("whoever can't sign in for a forgotten password gets a code, and sets another at once", async ({ page }) => {
  const server = household();
  await servePage(page);
  await serveSync(page, server);
  await page.goto("https://app.example/account?lang=en");
  await page.getByLabel("Email").fill("ana@example.com");
  await page.getByRole("button", { name: "Forgot your password?" }).click();
  await expect(page.getByText("It signs you in, and you set a new password right away.")).toBeVisible();
  await expect(page.getByLabel("Email", { exact: true })).toHaveValue("ana@example.com");
  await page.getByRole("button", { name: "Send code" }).click();
  await page.getByLabel("Code from the email").fill("12345678");
  await page.getByRole("button", { name: "Sign in with the code" }).click();
  // Straight to the new password: the code just proved who they are.
  await expect(page.getByLabel("New password")).toBeVisible();
  await expect(page).toHaveURL(/#security$/);
});

test("the overview's shortcuts open what they name", async ({ page }) => {
  await servePage(page);
  await serveSync(page, household());
  await signIn(page);
  await page.getByRole("link", { name: "Change your password" }).click();
  await expect(page.getByLabel("New password")).toBeVisible();
  await expect(page).toHaveURL(/#security$/);
});

test("a choice saved far down a profile's page says so in sight", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 700 });
  await servePage(page);
  await serveSync(page, household());
  await signIn(page, "#profile/p1");
  const bold = page.getByLabel("Bold", { exact: true });
  await bold.scrollIntoViewIfNeeded();
  await bold.click();
  await expect(page.getByText(/^Saved/).locator("visible=true").first()).toBeInViewport();
});

test("a profile is made, renamed and deleted here", async ({ page }) => {
  const server = household();
  await servePage(page);
  await serveSync(page, server);
  await signIn(page, "#profiles");
  await page.getByRole("button", { name: "Add profile" }).click();
  await page.getByLabel("Name").fill("  Bia ");
  await page.getByLabel("Kids profile").check();
  await page.getByRole("button", { name: "Create profile" }).click();
  await expect(heading(page)).toHaveText("Bia");
  await expect(page.getByText("Bia can start watching.")).toBeVisible();
  const bia = server.profiles.at(-1)!;
  expect(bia).toMatchObject({ name: "Bia", kids: true, position: 2, deleted: false });
  expect(bia.uid).toMatch(/^[0-9a-f]{32}$/);
  // It speaks what whoever keeps the house speaks (R-PROF-1).
  expect(prefsOf(server, String(bia.uid))).toEqual({ lang: "pt-BR" });

  await page.getByRole("button", { name: "Edit" }).click();
  await page.getByLabel("Name").fill("Beatriz");
  await page.getByRole("radio", { name: "Avatar 7", exact: true }).check({ force: true });
  await page.getByRole("button", { name: "Save", exact: true }).click();
  await expect(heading(page)).toHaveText("Beatriz");
  expect(bia).toMatchObject({ name: "Beatriz", avatar: "a07" });

  await page.getByRole("button", { name: "Delete profile" }).click();
  await page.getByRole("button", { name: "Delete Beatriz for good" }).click();
  await expect(page.getByText("Beatriz was deleted.")).toBeVisible();
  await expect(heading(page)).toHaveText("Profiles");
  await expect(page.locator(".profiles > li")).toHaveCount(2);
  expect(bia.deleted).toBe(true);
  // The main profile isn't anyone's to delete.
  await page.locator(".profiles").getByRole("link", { name: /Ana/ }).click();
  await expect(page.getByText("The main profile speaks for the household")).toBeVisible();
  await expect(page.getByRole("button", { name: "Delete profile" })).toHaveCount(0);
});

test("a new profile takes a language only if one was chosen, or if it is a child's", async ({ page }) => {
  const server = household();
  server.settings = server.settings.filter((r) => r.key === "account.owner");
  await servePage(page);
  await serveSync(page, server);
  await signIn(page, "#profiles");
  for (const kids of [false, true]) {
    const name = kids ? "Leo" : "Bia";
    await page.getByRole("button", { name: "Add profile" }).click();
    await page.getByLabel("Name").fill(name);
    await page.getByLabel("Kids profile").setChecked(kids);
    await page.getByRole("button", { name: "Create profile" }).click();
    await expect(page.getByText(`${name} can start watching.`)).toBeVisible();
    expect(prefsOf(server, String(server.profiles.at(-1)!.uid))).toEqual(kids ? { lang: "en" } : null);
    await page.getByRole("navigation", { name: "Parts of your account" }).getByRole("link", { name: "Profiles" }).click();
  }
});

test("a kids profile says it is left freely while the main one has no PIN", async ({ page }) => {
  const server = household();
  await servePage(page);
  await serveSync(page, server);
  await signIn(page, "#profile/p2");
  const open = page.getByText("Without a PIN on Ana, Theo can leave this profile and open any other that has none.");
  await expect(page.getByRole("button", { name: "Make it a kids profile" })).toBeVisible();
  await expect(open).toHaveCount(0);
  await page.getByRole("button", { name: "Make it a kids profile" }).click();
  await expect(open).toBeVisible();
  await open.getByRole("link", { name: "Ana" }).click();
  await expect(heading(page)).toHaveText("Ana");
  await page.getByRole("button", { name: "Create PIN" }).click();
  await page.getByLabel("New PIN (4 to 6 digits)").fill("1234");
  await page.getByLabel("Repeat the PIN").fill("1234");
  await page.getByRole("button", { name: "Save PIN" }).click();
  await expect(page.getByText("PIN saved for Ana.")).toBeVisible();
  await page.goBack();
  await expect(heading(page)).toHaveText("Theo");
  await expect(open).toHaveCount(0);
});

test("a profile deleted meanwhile leaves the list, with the reason on the page", async ({ page }) => {
  const server = household();
  await servePage(page);
  // Deleted on another device just before: the change finds no row.
  await serveSync(page, server, (url, method) => {
    if (method === "PATCH" && url.pathname === "/rest/v1/profiles") server.profiles = server.profiles.filter((p) => p.uid !== "p2");
    return undefined;
  });
  await signIn(page, "#profile/p2");
  await page.getByRole("button", { name: "Make it a kids profile" }).click();
  await expect(page.getByText("This profile no longer exists. The list was refreshed.")).toBeVisible();
  await expect(heading(page)).toHaveText("Profiles");
  await expect(page.locator(".profiles > li")).toHaveCount(1);
});

test("on a phone every screen fits its width", async ({ page }) => {
  await page.setViewportSize({ width: 360, height: 740 });
  await servePage(page);
  await serveSync(page, household());
  await signIn(page);
  for (const hash of ["#overview", "#security", "#devices", "#profiles", "#profile/p1", "#profile/p1/history"]) {
    await page.evaluate((to) => (location.hash = to), hash);
    await expect(page.locator("#app > *").first()).toBeVisible();
    expect(await page.evaluate(() => document.documentElement.scrollWidth), hash).toBeLessThanOrEqual(360);
  }
});
