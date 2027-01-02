// Tutio in a browser (app.tutio.online, docs/superpowers/specs/2026-12-20-tutio-no-navegador-design.md):
// the backend is the same core the apps use, built for wasm32 (crates/tutio-web) and running in a
// dedicated worker (apps/web/worker.js), the one place a page can keep a database. Commands go
// to it as messages; what only an app has is answered here (a link opens a tab, a new version
// comes through the service worker: pwa.svelte.ts), and what a browser can't do yet says so
// (`web_unsupported`).
//
// One tab owns the database at a time (a Web Lock in the worker). A second tab shows "open in
// another tab" with a button that takes it over: the first tab then lets go and says the same.
import { setLocale, systemLocale } from "./i18n/index.svelte";
import type { ArgsOf, CommandName, RetOf } from "./commands";
import { forgetViewerStorage, inTab } from "./pageStorage";
import { checkProgram, enterNewVersion, holdProgram, keepProgram, programStatus, watchInstall } from "./pwa.svelte";
import { emitWeb } from "./webEvents";
import { hdrScreen, measureCaps, playerWorker, webCommand, webPlay, webPreload, webSet, webStats, webStop } from "./webPlayer";

export { webListen } from "./webEvents";

/** This interface was built for the browser (apps/web/build.mjs sets VITE_TUTIO_WEB). */
export const inWeb = import.meta.env.VITE_TUTIO_WEB === "1";

/** Where the worker stands: `elsewhere` while another tab has Tutio open. */
export const web = $state({
  status: "starting" as "starting" | "ready" | "elsewhere" | "failed",
  error: "",
  /** Failed because the database kept here doesn't open: starting over is a way out (`startOver`). */
  broken: false,
  /** Failed because the program didn't come whole, or stopped: reloading may be all it takes. */
  program: false,
});

/** What the worker says about why it failed. */
interface Failure {
  error?: string;
  /** The database is there and doesn't open. */
  database?: boolean;
  program?: boolean;
}

type Local = { [K in CommandName]?: (args: ArgsOf<K>) => RetOf<K> | Promise<RetOf<K>> };

/** What the page answers itself: what only an app has, as a browser has it. */
const LOCAL: Local = {
  open_link: ({ url }) => {
    // The web and an email, nothing a page could run (the apps' rule is `link_allowed`).
    if (!/^(https:\/\/|mailto:)/i.test(url)) throw "invalid_url";
    window.open(url, "_blank", "noopener,noreferrer");
  },
  update_status: programStatus,
  update_check: checkProgram,
  update_apply: async () => {
    if (!(await enterNewVersion())) throw "update_failed";
  },
  update_hold: ({ ms }) => holdProgram(ms),
  update_notice: () => ({ requested: false, waitingSince: null }),
  device_insets: () => ({ top: 0, bottom: 0, left: 0, right: 0 }),
  discord_available: () => false,
  // A page knows of no screen but its own, and not how bright that is.
  screens: () => [],
  discord_presence: () => {},
  addon_links_on: () => false,
  addon_links_set: () => {},
  addon_link_take: () => null,
  media_controls: () => {},
  torrent_stats: () => null,
  torrent_rest: () => {},
  torrent_resume: () => {},
  // The video plays in the page itself (webPlayer.ts).
  play: ({ request }) => {
    keepData();
    return webPlay(request.stream, request.resumeAt, request.kind, request.videoId);
  },
  player_command: ({ args }) => webCommand(args),
  player_set: ({ name, value }) => webSet(name, value),
  player_stop: () => webStop(),
  player_stats: () => webStats(),
  // Whether it may is the core's rule.
  preload: ({ stream, beside }) => webPreload(stream, () => askWorker("web_opens_ahead", { stream, beside })),
};

/** Not in a browser: Nuvio's data is another app's files on a disk the page can't read;
 * connecting Trakt or SIMKL needs the apps for now. */
export const UNSUPPORTED: readonly CommandName[] = [
  "import_nuvio",
  "tracker_connect",
  "tracker_poll",
  "tracker_cancel",
  "tracker_import",
  "tracker_disconnect",
];

/** What a person changes that their other devices get (R-SYNC-8): it goes up a few seconds after
 * (`syncSoon`). A position too, once the film is paused or left. Not opinions about titles nor this
 * browser's own settings, which stay here. */
const SENT_SOON: readonly CommandName[] = [
  "library_add",
  "library_remove",
  "import_watchlist",
  "list_create",
  "list_rename",
  "list_delete",
  "list_add",
  "list_remove",
  "watched_set",
  "progress_remove",
  "forget_title",
  "profile_create",
  "profile_update",
  "profile_delete",
  "addon_install",
  "addon_remove",
  "addon_set_enabled",
  "addons_reorder",
  "player_prefs_set",
  "language_set",
  "subs_remember",
  "viewing_set",
  "viewing_erase",
  "backup_import",
  "import_stremio",
];

const goesUpSoon = (cmd: CommandName, args: unknown) =>
  cmd === "progress_save" ? (args as ArgsOf<"progress_save">).playback !== "playing" : SENT_SOON.includes(cmd);

/** The commands the page answers itself (for the test against crates/tutio-web). */
export const LOCAL_COMMANDS = Object.keys(LOCAL) as CommandName[];

type Pending = { resolve: (v: unknown) => void; reject: (e: unknown) => void };

let worker: Worker | null = null;
let closedReason = "web_elsewhere";
let nextId = 1;
const pending = new Map<number, Pending>();
let markOpened!: () => void;
const opened = new Promise<void>((resolve) => (markOpened = resolve));
const channel = typeof BroadcastChannel !== "undefined" ? new BroadcastChannel("tutio-owner") : null;

/** Rejects what is waiting on a worker that is going away. */
function dropPending(reason: string) {
  for (const p of pending.values()) p.reject(reason);
  pending.clear();
}

const tellCaps = () => void send("web_caps", { caps: measureCaps() }).catch(() => {});

function boot(take: boolean) {
  worker = new Worker("/tutio-worker.js", { type: "module" });
  worker.onmessage = ({ data }) => {
    switch (data.type) {
      case "ready":
        web.status = "ready";
        markOpened();
        // What this browser decodes, so automatic mode offers only what plays here.
        tellCaps();
        // The window went to another screen, or HDR was turned on or off.
        hdrScreen().onchange = tellCaps;
        startBackgroundSync();
        void keepProgram();
        return;
      case "busy":
        void close("elsewhere");
        return;
      case "failed":
        void close("failed", { error: String(data.error ?? ""), database: !!data.database, program: !!data.program });
        return;
      case "event": {
        let payload: unknown;
        try {
          payload = data.payload ? JSON.parse(data.payload) : undefined;
        } catch (e) {
          console.warn("malformed worker event payload", data.name, e);
          return;
        }
        emitWeb(data.name, payload);
        return;
      }
      case "result": {
        const p = pending.get(data.id);
        if (!p) return;
        pending.delete(data.id);
        if (!data.ok) {
          p.reject(data.error);
          return;
        }
        try {
          p.resolve(data.value === undefined ? null : JSON.parse(data.value));
        } catch (e) {
          p.reject(String(e));
        }
      }
    }
  };
  // The worker's own script didn't come, or the core stopped on an error nothing caught.
  worker.onerror = (e) => void close("failed", { error: e.message || "worker", program: true });
  worker.postMessage({ type: "start", take });
}

/**
 * This tab's worker is gone for good: only the page opened again gets another. The notice (and the
 * language it is in) comes before the calls fail: what they start would otherwise run on a page
 * that still says it is opening.
 */
async function close(status: "elsewhere" | "failed", failure: Failure = {}) {
  closedReason = status === "elsewhere" ? "web_elsewhere" : failure.error || "web_failed";
  stopBackgroundSync();
  // The tab that has Tutio decides when a new version comes in: it would take that tab over too.
  if (status === "elsewhere") holdProgram(Infinity);
  worker?.terminate();
  worker = null;
  await noDatabase(status, failure);
  dropPending(closedReason);
  markOpened();
}

/** Why this tab has no database, for the notice (WebNotice.svelte). */
async function noDatabase(status: "elsewhere" | "failed", { error = "", database = false, program = false }: Failure) {
  // The language chosen in Settings is in the database too: until it was read, the browser's own.
  if (web.status === "starting") await setLocale(systemLocale()).catch(() => {});
  const broken = database && (await databaseKept());
  Object.assign(web, { status, error, broken, program });
}

/** Set by "Use here", for the page that opens next. */
const TAKE = "tutio.take";

/**
 * No other page has the database. It waits a moment for the lock: right after a reload, the old
 * page's worker may still hold it.
 */
async function alone(): Promise<boolean> {
  if (!navigator.locks) return true;
  return navigator.locks.request("tutio-database", { signal: AbortSignal.timeout(1000) }, () => true).catch(() => false);
}

let starting = false;
async function started() {
  if (starting || typeof Worker === "undefined") return;
  starting = true;
  // A version kept since the last visit comes in now: the page opens again with it. Not while
  // another tab has Tutio open: the new version would take that one over too (R-UPD-4).
  if (await enterNewVersion(alone)) return;
  // In a browser that keeps nothing for the page, the worker finds out and says so.
  const take = inTab.get(TAKE) !== null;
  inTab.remove(TAKE);
  if (take) channel?.postMessage("take");
  boot(take);
}

/**
 * Takes Tutio over from the tab that has it open. The page opens again to do it: what this one
 * holds (the profile, the lists, a film and its place) is from before the other tab's turn.
 */
export function useHere() {
  // Where the page can't leave itself a note, the other tab is told now.
  if (!inTab.set(TAKE, "1")) channel?.postMessage("take");
  location.reload();
}

/** Where the core keeps the database in the browser's private storage: its pool's default folder
 * (crates/tutio-web/src/wasm.rs). */
const DATABASE = ".opfs-sahpool";

/** Whether a database was ever kept here (never, where the browser keeps nothing: a private window). */
async function databaseKept(): Promise<boolean> {
  try {
    await (await navigator.storage.getDirectory()).getDirectoryHandle(DATABASE);
    return true;
  } catch {
    return false;
  }
}

/**
 * Erases the database that doesn't open, and opens the page as on a first visit. Not when another
 * tab opened it after all (the worker's lock, apps/web/worker.js).
 */
export async function startOver() {
  worker?.terminate();
  worker = null;
  await navigator.locks.request("tutio-database", { ifAvailable: true }, async (lock) => {
    // The worker's file handles can outlive it for a moment.
    for (let attempt = 1; lock && attempt <= 20 && (await databaseKept()); attempt++) {
      const root = await navigator.storage.getDirectory();
      await root.removeEntry(DATABASE, { recursive: true }).catch(() => new Promise((r) => setTimeout(r, 150)));
    }
    if (lock && !(await databaseKept())) forgetViewerStorage();
  });
  location.reload();
}

let askedToKeep = false;
/**
 * Asks the browser not to clear the database by itself when space runs short. With the first film
 * and not before: by then there is something to lose, and Firefox puts the question to the person.
 */
function keepData() {
  if (askedToKeep) return;
  askedToKeep = true;
  navigator.storage?.persist?.().catch(() => {});
}

// Installed is there to stay: the same question as with the first film.
if (inWeb) watchInstall(keepData);

// Another tab took Tutio over: let go of the database and say so.
if (channel) {
  channel.onmessage = ({ data }) => {
    if (data === "take" && worker) void close("elsewhere");
  };
}

/**
 * A call for the worker. The arguments travel as JSON text, which the core reads as it is:
 * screens often hold them in `$state`, whose proxies a `postMessage` can't copy (it throws
 * `DataCloneError`, and the call would never reach the worker).
 */
export function callMessage(id: number, cmd: string, args: unknown) {
  return { type: "call" as const, id, cmd, args: JSON.stringify(args ?? {}) };
}

/** Sends one command to the worker once it has the database. While another tab has it, refused:
 * kept for later, it would write over what that tab did, and a new worker could take it back. */
async function send(cmd: string, args: unknown): Promise<unknown> {
  if (web.status === "elsewhere") throw "web_elsewhere";
  if (web.status === "failed") throw web.error || "web_failed";
  started();
  await opened;
  const w = worker;
  if (!w) throw closedReason;
  // What was changed before a sync goes with it.
  if (cmd === "sync_background" || cmd === "sync_now") {
    syncsSent++;
    clearTimeout(syncDue);
    syncDue = undefined;
  }
  const id = nextId++;
  return new Promise((resolve, reject) => {
    pending.set(id, { resolve, reject });
    try {
      w.postMessage(callMessage(id, cmd, args));
    } catch (e) {
      pending.delete(id);
      reject(e);
    }
  });
}

/** A backup handed over as a file to download (a browser has no folder to write into). */
function download(name: string, json: string): string {
  const url = URL.createObjectURL(new Blob([json], { type: "application/json" }));
  const a = Object.assign(document.createElement("a"), { href: url, download: name });
  document.body.append(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(url), 60_000);
  return name;
}

/** `invoke` for the browser: answered here, by the worker, or refused (`web_unsupported`). */
export async function webInvoke<K extends CommandName>(cmd: K, args?: ArgsOf<K>): Promise<RetOf<K>> {
  const local = LOCAL[cmd] as ((a: unknown) => RetOf<K>) | undefined;
  if (local) return local(args);
  if (UNSUPPORTED.includes(cmd)) throw "web_unsupported";
  const before = syncsSent;
  const answer = await send(cmd, args);
  // The place a film stopped at is written as soon as it is asked: the sync that leaving the
  // player sends right behind it has it. An add-on may still be installing when one goes.
  if (goesUpSoon(cmd, args) && !(cmd === "progress_save" && syncsSent > before)) syncSoon();
  if (cmd === "backup_export") {
    const file = answer as { name: string; json: string };
    return download(file.name, file.json) as RetOf<K>;
  }
  return answer as RetOf<K>;
}

/** Asks the worker directly, for the page's own helpers (the player's subtitles). */
export const askWorker = (cmd: string, args: unknown) => send(cmd, args);
playerWorker(askWorker);

/** How often the page syncs while on screen (R-SYNC-1, as the apps do). */
const SYNC_EVERY = 120_000;
let syncStart: ReturnType<typeof setTimeout> | undefined;
let syncing: ReturnType<typeof setInterval> | undefined;

/** How long after a change the page sends it. */
const SYNC_SOON = 4000;
let syncDue: ReturnType<typeof setTimeout> | undefined;
let syncsSent = 0;

/** Sends what was just changed: a tab that closes waits for no sync, and the next one could be the
 * next visit. Not put off by further changes, which go with it. */
function syncSoon() {
  if (syncDue !== undefined || !worker) return;
  syncDue = setTimeout(() => {
    syncDue = undefined;
    send("sync_background", {}).catch(() => {});
  }, SYNC_SOON);
}

function stopBackgroundSync() {
  clearTimeout(syncDue);
  syncDue = undefined;
  if (syncStart !== undefined) {
    clearTimeout(syncStart);
    syncStart = undefined;
  }
  if (syncing !== undefined) {
    clearInterval(syncing);
    syncing = undefined;
  }
}

/** Shortly after opening, then every two minutes while the page is on screen. */
function startBackgroundSync() {
  if (syncing) return;
  const tick = () => {
    if (!document.hidden && worker) send("sync_background", {}).catch(() => {});
  };
  syncStart = setTimeout(() => {
    syncStart = undefined;
    tick();
  }, 3000);
  syncing = setInterval(tick, SYNC_EVERY);
  // Back on the internet: what was done without it goes up now.
  addEventListener("online", tick);
}
