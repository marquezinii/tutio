// Updates run by themselves in the backend (crates/tutio-shell/src/update.rs): a newer build is
// found, downloaded and checked in the background and installs when nobody is using Tutio (on
// the desktop as it closes, on Android once it is in the background). Settings shows where
// updates stand and lets the person hurry them. Only when Android can't install one without the
// person does Tutio speak up: a notification when the app is left (UpdatePlugin.kt), a dot on
// Settings, and after a few days a small notice on the home page (UpdateNotice.svelte).
import { goto } from "$app/navigation";
import { api } from "./api";
import type { UpdateStatus } from "./commands";
import { t } from "./i18n/index.svelte";

export type { UpdateStatus };

/** The home page's notice comes this long after the update got ready (the notification first). */
const NOTICE_AFTER_MS = 3 * 86_400_000;
/** "Later" on the notice hides it this long, for that version. */
const SNOOZE_MS = 7 * 86_400_000;
const SNOOZE_KEY = "tutio.updateNoticeLater";

type Snooze = { version: string; at: number };

function readSnooze(): Snooze | null {
  try {
    return JSON.parse(localStorage.getItem(SNOOZE_KEY) ?? "null") as Snooze | null;
  } catch {
    return null;
  }
}

export const updates = $state<{
  status: UpdateStatus | null;
  waitingSince: number | null;
  snooze: Snooze | null;
  /** An install the person asked for is starting (Settings, the notice, the notification). */
  applying: boolean;
}>({
  status: null,
  waitingSince: null,
  applying: false,
  snooze: typeof localStorage !== "undefined" ? readSnooze() : null,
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
 * Android: an update can be ready but held back by the system (Tutio may not install apps
 * yet, or Android 7-11 wants a tap). Nothing pops up for it; Settings in the bottom bar just
 * gets a small dot. Reads the status now and then; returns the cleanup.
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

/** What only the person can do for the ready update: tap Android's "Install", or turn on
 * Tutio's install switch. Null when it installs by itself, or a tap wouldn't help. */
export function updateNeedsTap(): "install" | "allow" | null {
  const s = updates.status;
  if (!s?.ready) return null;
  if (s.blocked === "confirm") return "install";
  if (s.blocked === "permission" || s.blocked === "autoblocker") return "allow";
  return null;
}

/** The home page's notice: the update has waited for a tap for days and wasn't put off. */
export function noticeDue(now = Date.now()): boolean {
  const s = updates.status;
  const since = updates.waitingSince;
  if (!s?.ready || !updateNeedsTap() || since === null || now - since < NOTICE_AFTER_MS) return false;
  const later = updates.snooze;
  return !(later && later.version === s.ready && now - later.at < SNOOZE_MS);
}

export function snoozeNotice() {
  const version = updates.status?.ready;
  if (!version) return;
  updates.snooze = { version, at: Date.now() };
  try {
    localStorage.setItem(SNOOZE_KEY, JSON.stringify(updates.snooze));
  } catch {
    // Private storage unavailable: it stays hidden until the app restarts.
  }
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
  if (notice.requested) await installFromNotice();
}

async function installFromNotice() {
  await goto("/settings");
  // Opened cold: the backend may still be picking up the update an earlier run left ready.
  for (let i = 0; i < 10; i++) {
    const s = await refreshUpdates();
    if (s?.ready) {
      try {
        await applyNow();
      } catch (e) {
        console.warn("update from the notification failed", e);
      }
      return;
    }
    await new Promise((r) => setTimeout(r, 500));
  }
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
  updates.status = await pending;
  return updates.status;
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
  }
  await refreshUpdates();
}
