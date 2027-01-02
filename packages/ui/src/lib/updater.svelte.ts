// Updates run by themselves in the backend (crates/tutio-shell/src/update.rs): a newer build is
// found, downloaded and checked in the background and installs when nobody is using Tutio (on
// the desktop as it closes, on Android once it is in the background). Settings shows where
// updates stand and lets the person hurry them. Only when one can't install without the person
// does Tutio speak up, with a small notice on the home page (UpdateNotice.svelte): on Windows
// once the quiet installs gave up, on Android after a few days of a notification when the app is
// left (UpdatePlugin.kt) and a dot on Settings.
import { goto } from "$app/navigation";
import { api } from "./api";
import type { UpdateStatus } from "./commands";
import { t } from "./i18n/index.svelte";
import { busyWhileOpen } from "./idle.svelte";
import { onDevice } from "./pageStorage";
import { isDesktopApp } from "./platform";
import { amount, savedObject, text } from "./saved";

/** Android: the home page's notice comes this long after the update got ready (the notification first). */
const NOTICE_AFTER_MS = 3 * 86_400_000;
/** "Later" on the notice hides it this long, for that version. */
const SNOOZE_MS = 7 * 86_400_000;
const SNOOZE_KEY = "tutio.updateNoticeLater";

type Snooze = { version: string; at: number };

function readSnooze(): Snooze | null {
  try {
    const saved = savedObject(onDevice.get(SNOOZE_KEY));
    const [version, at] = [text(saved.version), amount(saved.at)];
    return version !== undefined && at !== undefined ? { version, at } : null;
  } catch {
    return null;
  }
}

export const updates = $state<{
  status: UpdateStatus | null;
  waitingSince: number | null;
  /** The version `waitingSince` is about. */
  waitingVersion: string | null;
  snooze: Snooze | null;
  /** An install the person asked for is starting (Settings, the notice, the notification). */
  applying: boolean;
}>({
  status: null,
  waitingSince: null,
  waitingVersion: null,
  applying: false,
  snooze: readSnooze(),
});

/** Reads where updates stand. Never throws. */
export async function refreshUpdates(): Promise<UpdateStatus | null> {
  try {
    updates.status = await api.updateStatus();
  } catch (e) {
    console.warn("update status failed", e);
  }
  return updates.status;
}

/**
 * An update can be ready but held back: by Android (Tutio may not install apps yet, or Android
 * 7-11 wants a tap), or on Windows by quiet installs that kept failing. Nothing pops up for it:
 * Android's bottom bar gets a small dot on Settings, and Home a notice (see noticeDue). Reads
 * the status now and then; returns the cleanup.
 */
export function watchUpdates(): () => void {
  const soon = setTimeout(refreshUpdates, 3_000); // what an earlier run left ready
  const first = setTimeout(refreshUpdates, 90_000); // after the first background look
  const every = setInterval(refreshUpdates, 30 * 60_000);
  // Back in the app: maybe from the update notification, maybe after allowing installs.
  const onVisible = () => {
    if (document.hidden) return;
    void syncNotice();
    void refreshUpdates();
  };
  document.addEventListener("visibilitychange", onVisible);
  return () => {
    clearTimeout(soon);
    clearTimeout(first);
    clearInterval(every);
    document.removeEventListener("visibilitychange", onVisible);
  };
}

/** What only the person can do for the ready update: tap Android's "Install" (also after quiet
 * installs kept failing: Android then says why), or turn on Tutio's install switch. Null when it
 * installs by itself, or a tap wouldn't help. */
export function updateNeedsTap(): "install" | "allow" | null {
  const s = updates.status;
  if (!s?.ready) return null;
  if (s.blocked === "confirm" || s.blocked === "retry") return "install";
  if (s.blocked === "permission" || s.blocked === "autoblocker") return "allow";
  return null;
}

/** The home page's notice: the update waits for the person, and wasn't put off. */
export function noticeDue(now = Date.now()): boolean {
  const s = updates.status;
  if (!s?.ready || !updateNeedsTap()) return false;
  // Windows only waits after failing on several closes (`MAX_ATTEMPTS`, installs.rs): no days on top.
  if (!isDesktopApp) {
    const since = updates.waitingSince;
    if (since === null || now - since < NOTICE_AFTER_MS) return false;
    // Android counted for another version (a newer one was staged since): not this one's days.
    if (updates.waitingVersion && updates.waitingVersion !== s.ready) return false;
  }
  const later = updates.snooze;
  // A "later" from the future (the clock was put back) has run out.
  return !(later && later.version === s.ready && now >= later.at && now - later.at < SNOOZE_MS);
}

export function snoozeNotice() {
  const version = updates.status?.ready;
  if (!version) return;
  updates.snooze = { version, at: Date.now() };
  onDevice.set(SNOOZE_KEY, JSON.stringify(updates.snooze));
}

/**
 * Android: hands the update notification its words in the app's language, and learns whether
 * the person just opened Tutio from it (then installs, as Settings' button does). Never throws.
 */
export async function syncNotice() {
  let notice;
  try {
    notice = await api.updateNotice({
      channel: t("update.noticeChannel"),
      title: t("update.noticeTitle"),
      install: t("update.noticeInstall"),
      allow: t("update.noticeAllow"),
      updated: t("update.noticeUpdated"),
      open: t("update.noticeOpen"),
    });
  } catch (e) {
    console.warn("update notice failed", e);
    return;
  }
  updates.waitingSince = notice.waitingSince;
  updates.waitingVersion = notice.waitingVersion ?? null;
  if (notice.requested) await installFromNotice();
}

/** How long a tap on the notification waits for the backend to say what is ready (opened cold,
 * it picks up what an earlier run left a moment later). */
const REQUEST_WAIT_MS = 30_000;

async function installFromNotice() {
  // Never with a video open: installing closes it. The tap came from a notification left over
  // from before; the dot and Settings still offer the update.
  if (typeof location !== "undefined" && location.pathname.startsWith("/player")) return;
  await goto("/settings#sobre").catch((e) => console.warn("Settings not opened for the update", e));
  for (let waited = 0; waited < REQUEST_WAIT_MS; waited += 500) {
    const s = await refreshUpdates();
    if (s?.ready) {
      await applyNow().catch((e) => console.warn("update from the notification failed", e));
      return;
    }
    await new Promise((r) => setTimeout(r, 500));
  }
}

/**
 * For a screen that sends the person to their email for a code: an update must not restart the
 * app under it meanwhile (Android), nor "who's watching?" take its place. Holds quiet updates now and renews the hold while the screen
 * stays open. The cleanup it returns only stops renewing: the hold runs out by itself instead of
 * being lifted, which would also lift one a link just set.
 */
export function holdUpdatesWhileOpen(): () => void {
  const renew = () => api.holdUpdates(15 * 60_000);
  renew();
  const timer = setInterval(renew, 10 * 60_000);
  const close = busyWhileOpen();
  return () => {
    clearInterval(timer);
    close();
  };
}

/** A ready update waits for something only the person can do (see watchUpdates). */
export function updateNeedsPerson(): boolean {
  const s = updates.status;
  return !!s?.ready && !!s.blocked;
}

/** "Check for updates": looks now and downloads what it finds. */
export async function checkNow(): Promise<UpdateStatus> {
  const pending = api.updateCheck();
  // The look takes a moment: show it as running meanwhile.
  if (updates.status) updates.status = { ...updates.status, busy: "checking", error: null };
  try {
    updates.status = await pending;
    return updates.status;
  } catch (e) {
    if (updates.status?.busy === "checking") {
      updates.status = { ...updates.status, busy: null };
    }
    throw e;
  }
}

/** Installs the ready update now (desktop: restarts into it; Android: installs, or opens the
 * switch Tutio needs first). */
export async function applyNow() {
  if (updates.applying) return;
  updates.applying = true;
  try {
    await api.updateApply();
  } finally {
    updates.applying = false;
    // Whatever happened (an install that couldn't start, nothing staged any more): show it.
    await refreshUpdates();
  }
}
