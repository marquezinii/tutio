// Tutio kept and installed in a browser (app.tutio.online): the service worker that keeps the
// program (apps/web/sw.js), so it opens at once and without internet, how a newer version comes
// in (as in the apps: by itself, when nobody is using Tutio), and the browser's own install.
import { goto } from "$app/navigation";
import type { UpdateStatus } from "./commands";

/** Chromium's event for a page it can install, kept until the person asks for it. */
type InstallPrompt = Event & { prompt: () => Promise<unknown> };
type LaunchQueue = { setConsumer: (take: (launch: { targetURL?: string }) => void) => void };

export const pwa = $state({
  /** This page runs in a window of its own: installed. */
  installed: false,
  /** How this browser installs it: by asking (`install`), or by hand from its own menu (on an
   * iPhone or iPad, in Safari on a Mac). Null: it can't, or it already did. */
  offer: null as "ask" | "ios" | "mac" | null,
});

// ---- installing -------------------------------------------------------------------------

let prompt: InstallPrompt | null = null;

/** Safari installs only by hand, and tells the page nothing: which steps to show, by the device. */
export function byHand(agent: string, touchPoints: number): "ios" | "mac" | null {
  // An iPad says it is a Mac; no Mac has a touch screen.
  if (/iPhone|iPad|iPod/.test(agent) || (/Macintosh/.test(agent) && touchPoints > 1)) return "ios";
  return /Macintosh/.test(agent) && /Version\/[\d.]+ Safari/.test(agent) ? "mac" : null;
}

/** Listens for the browser's offer. As the page loads: it comes once, and early. */
export function watchInstall(oninstalled: () => void) {
  if (typeof window === "undefined") return;
  const standalone = (navigator as Navigator & { standalone?: boolean }).standalone;
  pwa.installed = !!standalone || !!window.matchMedia?.("(display-mode: standalone)").matches;
  if (!pwa.installed) pwa.offer = byHand(navigator.userAgent, navigator.maxTouchPoints);
  addEventListener("beforeinstallprompt", (e) => {
    // Offered in Tutio's own places instead of the browser's banner.
    e.preventDefault();
    prompt = e as InstallPrompt;
    pwa.offer = "ask";
  });
  addEventListener("appinstalled", () => {
    prompt = null;
    pwa.offer = null;
    oninstalled();
  });
  // The manifest brings back the window there is (one at a time has the database) instead of
  // opening another: a link that would have opened one goes where it points in this one.
  (window as { launchQueue?: LaunchQueue }).launchQueue?.setConsumer(({ targetURL }) => {
    const to = targetURL && new URL(targetURL);
    if (to && to.origin === location.origin && to.pathname !== "/" && to.href !== location.href) {
      goto(to.pathname + to.search).catch(() => {});
    }
  });
}

/** The browser's own question. It can be asked once: a no takes the offer away until the browser
 * makes it again. */
export async function install() {
  const asked = prompt;
  prompt = null;
  pwa.offer = null;
  await asked?.prompt();
}

const HINT_KEY = "tutio.installHint";
/** Home's suggestion to install was put away on this browser. */
export const hint = $state({ dismissed: false });
try {
  hint.dismissed = localStorage.getItem(HINT_KEY) === "off";
} catch {
  // No storage for the page (or no page: a test): not put away.
}
export function dismissHint() {
  hint.dismissed = true;
  try {
    localStorage.setItem(HINT_KEY, "off");
  } catch {
    // Nothing kept for the page: it shows again next time, where it can be put away again.
  }
}

// ---- the program's versions -------------------------------------------------------------

/** Away this long, with no film open, a version that waits comes in. */
const QUIET_MS = 60_000;
/** Coming back to a page left open looks for a newer version at most this often. */
const LOOK_EVERY_MS = 3_600_000;

let registration: ServiceWorkerRegistration | undefined;
let checkedAt = 0;
let checking = false;
let failed = false;
let heldUntil = 0;
let quiet: ReturnType<typeof setTimeout> | undefined;

/** Keeps the program in this browser, and follows its versions from here on. Once Tutio is open,
 * whose own download comes first. A browser that has no service workers goes on without. */
export async function keepProgram() {
  if (typeof navigator === "undefined" || !navigator.serviceWorker || registration) return;
  registration = await navigator.serviceWorker.register("/sw.js", { updateViaCache: "none" }).catch(() => undefined);
  if (!registration) return;
  // Registering looks for a newer version too.
  checkedAt = Date.now();
  document.addEventListener("visibilitychange", () => {
    clearTimeout(quiet);
    if (document.hidden) quiet = setTimeout(enterQuietly, QUIET_MS);
    else if (Date.now() - checkedAt > LOOK_EVERY_MS) void checkProgram();
  });
}

function enterQuietly() {
  const writing = document.activeElement?.matches("input, textarea");
  if (location.pathname.startsWith("/player") || writing || Date.now() < heldUntil) return;
  void enterNewVersion();
}

/** Nothing comes in for this long: the person went to their email for a code, or picks a file. */
export function holdProgram(ms: number) {
  heldUntil = Math.max(heldUntil, Date.now() + ms);
}

/**
 * Lets in the version that waits, and opens the page again with it. False: none waits, `may` said
 * no, or it didn't come in. Asked as the page starts too, before anything of this version is on.
 */
export async function enterNewVersion(may: () => Promise<boolean> | boolean = () => true): Promise<boolean> {
  const workers = typeof navigator === "undefined" ? undefined : navigator.serviceWorker;
  // Without one in force here (a forced reload), the page is already the server's newest.
  if (!workers?.controller) return false;
  const waiting = (registration ?? (await workers.getRegistration().catch(() => undefined)))?.waiting;
  if (!waiting || !(await may())) return false;
  const inForce = new Promise<boolean>((done) => {
    workers.addEventListener("controllerchange", () => done(true), { once: true });
    setTimeout(() => done(false), 5000);
  });
  waiting.postMessage("enter");
  if (!(await inForce)) return false;
  location.reload();
  return true;
}

/** Looks for a newer version now, and waits until it is kept. */
export async function checkProgram(): Promise<UpdateStatus> {
  if (!registration || checking) return programStatus();
  checking = true;
  try {
    await registration.update();
    const coming = registration.installing;
    if (coming) {
      await new Promise<void>((done) => {
        coming.addEventListener("statechange", () => coming.state !== "installing" && done());
      });
    }
    failed = coming?.state === "redundant";
  } catch {
    failed = true;
  }
  checking = false;
  checkedAt = Date.now();
  return programStatus();
}

/** Where the versions stand, as Settings reads an app's updater. */
export function programStatus(): UpdateStatus {
  const waiting = !!registration?.waiting;
  // The first time there is nothing older: it only finishes being kept.
  const coming = !!registration?.installing && !!registration.active;
  return {
    supported: !!registration,
    busy: coming ? "downloading" : checking ? "checking" : null,
    progress: null,
    // A page has no version numbers of its own to tell: only that a newer one is there.
    ready: waiting ? "new" : null,
    upToDate: !waiting && !coming,
    error: failed && !waiting ? "update_failed" : null,
    blocked: null,
    checkedAt: checkedAt || null,
  };
}
