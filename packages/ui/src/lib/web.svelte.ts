// Tutio in a browser (app.tutio.online, docs/superpowers/specs/2026-12-20-tutio-no-navegador-design.md):
// the backend is the same core the apps use, built for wasm32 (crates/tutio-web) and running in a
// dedicated worker (apps/web/worker.js), the one place a page can keep a database. Commands go
// to it as messages; what only an app has is answered here (a link opens a tab, there is no
// updater), and what a browser can't do yet says so (`web_unsupported`).
//
// One tab owns the database at a time (a Web Lock in the worker). A second tab shows "open in
// another tab" with a button that takes it over: the first tab then lets go and says the same.
import type { ArgsOf, CommandName, RetOf, UpdateStatus } from "./commands";
import { emitWeb } from "./webEvents";
import { measureCaps, playerWorker, webCommand, webPlay, webSet, webStop } from "./webPlayer";

export { webListen } from "./webEvents";

/** This interface was built for the browser (apps/web/build.mjs sets VITE_TUTIO_WEB). */
export const inWeb = import.meta.env.VITE_TUTIO_WEB === "1";

/** Where the worker stands: `elsewhere` while another tab has Tutio open. */
export const web = $state({
  status: "starting" as "starting" | "ready" | "elsewhere" | "failed",
  error: "",
});

const NO_UPDATES: UpdateStatus = {
  supported: false,
  busy: null,
  progress: null,
  ready: null,
  upToDate: true,
  error: null,
  blocked: null,
  checkedAt: null,
};

type Local = { [K in CommandName]?: (args: ArgsOf<K>) => RetOf<K> | Promise<RetOf<K>> };

/** What the page answers itself: what only an app has, as a browser has it. */
const LOCAL: Local = {
  open_link: ({ url }) => {
    window.open(url, "_blank", "noopener,noreferrer");
  },
  // Every deploy is the new version: nothing to download or install.
  update_status: () => NO_UPDATES,
  update_check: () => NO_UPDATES,
  update_apply: () => {},
  update_hold: () => {},
  update_notice: () => ({ requested: false, waitingSince: null }),
  device_insets: () => ({ top: 0, bottom: 0 }),
  discord_available: () => false,
  discord_presence: () => {},
  torrent_stats: () => null,
  // The video plays in the page itself (webPlayer.ts).
  play: ({ request }) => webPlay(request.stream, request.resumeAt, request.kind, request.videoId),
  player_command: ({ args }) => webCommand(args),
  player_set: ({ name, value }) => webSet(name, value),
  player_stop: () => webStop(),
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

/** The commands the page answers itself (for the test against crates/tutio-web). */
export const LOCAL_COMMANDS = Object.keys(LOCAL) as CommandName[];

type Pending = { resolve: (v: unknown) => void; reject: (e: unknown) => void };

let worker: Worker | null = null;
let nextId = 1;
const pending = new Map<number, Pending>();
let opened!: Promise<void>;
let markOpened!: () => void;
const channel = typeof BroadcastChannel !== "undefined" ? new BroadcastChannel("tutio-owner") : null;

function resetOpened() {
  opened = new Promise((resolve) => (markOpened = resolve));
}
resetOpened();

/** Rejects what is waiting on a worker that is going away. */
function dropPending(reason: string) {
  for (const p of pending.values()) p.reject(reason);
  pending.clear();
}

function boot(take: boolean) {
  worker = new Worker("/tutio-worker.js", { type: "module" });
  worker.onmessage = ({ data }) => {
    switch (data.type) {
      case "ready":
        web.status = "ready";
        markOpened();
        // What this browser decodes, so automatic mode offers only what plays here.
        send("web_caps", { caps: measureCaps() }).catch(() => {});
        startBackgroundSync();
        return;
      case "busy":
        web.status = "elsewhere";
        return;
      case "failed":
        web.status = "failed";
        web.error = String(data.error ?? "");
        return;
      case "event":
        emitWeb(data.name, data.payload ? JSON.parse(data.payload) : undefined);
        return;
      case "result": {
        const p = pending.get(data.id);
        if (!p) return;
        pending.delete(data.id);
        if (data.ok) p.resolve(data.value === undefined ? null : JSON.parse(data.value));
        else p.reject(data.error);
      }
    }
  };
  worker.onerror = (e) => {
    web.status = "failed";
    web.error = e.message || "worker";
  };
  worker.postMessage({ type: "start", take });
}

function started() {
  if (!worker && typeof Worker !== "undefined") boot(false);
}

/** Takes Tutio over from the tab that has it open. */
export function useHere() {
  channel?.postMessage("take");
  worker?.terminate();
  worker = null;
  dropPending("web_elsewhere");
  web.status = "starting";
  boot(true);
}

// Another tab took Tutio over: let go of the database and say so.
if (channel) {
  channel.onmessage = ({ data }) => {
    if (data !== "take" || !worker) return;
    worker.terminate();
    worker = null;
    dropPending("web_elsewhere");
    resetOpened();
    web.status = "elsewhere";
  };
}

/** Sends one command to the worker once it has the database. */
/**
 * A call for the worker. The arguments travel as JSON text, which the core reads as it is:
 * screens often hold them in `$state`, whose proxies a `postMessage` can't copy (it throws
 * `DataCloneError`, and the call would never reach the worker).
 */
export function callMessage(id: number, cmd: string, args: unknown) {
  return { type: "call" as const, id, cmd, args: JSON.stringify(args ?? {}) };
}

async function send(cmd: string, args: unknown): Promise<unknown> {
  started();
  await opened;
  const w = worker;
  if (!w) throw "web_elsewhere";
  const id = nextId++;
  return new Promise((resolve, reject) => {
    pending.set(id, { resolve, reject });
    w.postMessage(callMessage(id, cmd, args));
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
  const answer = await send(cmd, args);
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
let syncing: ReturnType<typeof setInterval> | undefined;

/** Shortly after opening, then every two minutes while the page is on screen. */
function startBackgroundSync() {
  if (syncing) return;
  const tick = () => {
    if (!document.hidden) send("sync_background", {}).catch(() => {});
  };
  setTimeout(tick, 3000);
  syncing = setInterval(tick, SYNC_EVERY);
}
