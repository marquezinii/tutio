import { expect, type Page } from "@playwright/test";

// The page as the installed apps have it: a Tauri whose commands the preview's own backend
// answers (src/lib/mock.ts), and what the system does to it from outside. The test's user agent
// says which app it is (an Android phone's, or a computer's for Windows).

type Callback = (message: unknown) => void;
interface App {
  /** The commands the page asked for, in order. */
  asked: { cmd: string; args: Record<string, unknown> }[];
  /** Android's Back button; how many listened. */
  back: () => number;
  /** An event from the app's Rust side. */
  tell: (event: string, payload: unknown) => void;
}
type AppWindow = { app: App; __tutioPlayer?: Callback };

/** Before the first page: from here on it runs inside an app. */
export const inApp = (page: Page) =>
  page.addInitScript(() => {
    const w = window as unknown as Record<string, unknown> & AppWindow;
    const callbacks = new Map<number, Callback>();
    const backs: { id: number; sent: number }[] = [];
    const heard: { event: string; id: number }[] = [];
    let ids = 0;
    const tell = (event: string, payload: unknown) => {
      for (const h of heard.filter((h) => h.event === event)) callbacks.get(h.id)?.({ event, id: h.id, payload });
    };
    const mock = import(`${location.origin}/src/lib/mock.ts`).then((m) => {
      // Android's player calls the page itself; the desktop's sends events.
      m.mockListen("player", (e: { payload: unknown }) => (w.__tutioPlayer ? w.__tutioPlayer(e.payload) : tell("player", e.payload)));
      m.seedPreview();
      return m;
    });
    const asked: App["asked"] = [];
    w.app = {
      asked,
      tell,
      back: () => {
        for (const l of [...backs]) callbacks.get(l.id)?.({ index: l.sent++, message: { canGoBack: true } });
        return backs.length;
      },
    };
    w.__TAURI_INTERNALS__ = {
      metadata: { currentWindow: { label: "main" }, currentWebview: { label: "main", windowLabel: "main" } },
      transformCallback: (cb: Callback) => (callbacks.set(++ids, cb), ids),
      unregisterCallback: (id: number) => callbacks.delete(id),
      invoke: async (cmd: string, args: Record<string, unknown>) => {
        if (cmd === "plugin:app|register_listener") backs.push({ id: (args.handler as { id: number }).id, sent: 0 });
        if (cmd === "plugin:app|remove_listener") backs.splice(backs.findIndex((l) => l.id === args.channelId), 1);
        if (cmd === "plugin:event|listen") return heard.push({ event: args.event as string, id: args.handler as number }), args.handler;
        if (cmd === "plugin:event|unlisten") heard.splice(heard.findIndex((h) => h.id === args.eventId), 1);
        // A window neither full screen, maximized nor minimized; anything else a plugin is asked, done.
        if (cmd.startsWith("plugin:")) return cmd.includes("|is_") ? false : 1;
        asked.push({ cmd, args });
        return (await mock).mockInvoke(cmd, args);
      },
    };
    w.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: () => {} };
  });

export const androidBack = async (page: Page) =>
  expect(await page.evaluate(() => (window as unknown as AppWindow).app.back())).toBe(1);

/** What the page asked `cmd` with, each time. */
export const askedOf = (page: Page, cmd: string) =>
  page.evaluate((cmd) => (window as unknown as AppWindow).app.asked.filter((a) => a.cmd === cmd).map((a) => a.args), cmd);

/** The values the page gave one of the player's properties, in order. */
export const setTo = async (page: Page, name: string) =>
  (await askedOf(page, "player_set")).filter((a) => a.name === name).map((a) => a.value as string);

export const tell = (page: Page, event: string, payload: unknown) =>
  page.evaluate(([event, payload]) => (window as unknown as AppWindow).app.tell(event as string, payload), [event, payload] as const);

/** A grown-up lets a child out of its profile: the numbers written out, typed in digits (R-PROF-10). */
export async function grownUp(page: Page) {
  const ask = page.getByRole("dialog", { name: "Ask a grown-up for help" });
  const words = (await ask.locator("b").textContent())!.split(", ");
  expect(words).toHaveLength(4);
  const digits = words.map((w) => "one two three four five six seven eight nine".split(" ").indexOf(w) + 1).join("");
  await ask.getByRole("textbox", { name: "The four numbers" }).fill(digits);
  await ask.getByRole("button", { name: "Open" }).click();
  await expect(ask).toHaveCount(0);
}
