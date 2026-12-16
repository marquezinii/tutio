// Update flow:
//  * On launch (when "Update automatically" is on) ask the release feed for a newer build.
//  * If one exists, offer it: "Update now" downloads, installs and restarts; the X defers it.
//  * A deferred update is applied by itself on the next launch, before the app is used.
import { api, inTauri, listen } from "./api";
import { isAndroid } from "./platform";

export interface UpdateInfo {
  version: string;
  currentVersion: string;
  notes?: string | null;
}

export const updater = $state<{
  offer: UpdateInfo | null;
  installing: boolean;
  progress: number | null;
  error: string | null;
  /** Android: the system installer is open and waits for the person to confirm. */
  handedOff: boolean;
  /** Why the last "Update now" didn't finish; the offer stays up to try again. */
  problem: string | null;
}>({ offer: null, installing: false, progress: null, error: null, handedOff: false, problem: null });

const AUTO_KEY = "auto_update";
const DEFERRED_KEY = "update_deferred";

export async function autoUpdateEnabled(): Promise<boolean> {
  return (await api.setting(AUTO_KEY)) !== "0"; // on by default
}

export async function setAutoUpdate(on: boolean) {
  await api.setSetting(AUTO_KEY, on ? "1" : "0");
}

/** Called once per launch. Never throws: an offline start must not bother anyone. */
export async function startupCheck() {
  if (!inTauri || !(await autoUpdateEnabled())) return;
  try {
    const info = await api.updateCheck();
    const deferred = await api.setting(DEFERRED_KEY);
    if (!info) {
      if (deferred) await api.setSetting(DEFERRED_KEY, "");
      return;
    }
    // On Android installing always needs a tap in the system's window, so it is offered again.
    if (deferred && !isAndroid) {
      // The person said "not now" last time: this launch opens already updated.
      await install();
    } else {
      updater.offer = info;
      // Closing Tutio with the offer still up counts as "not now": the next launch updates.
      if (!isAndroid) await api.setSetting(DEFERRED_KEY, info.version);
    }
  } catch (e) {
    console.warn("update check failed", e);
  }
}

/** Manual "Check for updates" from Settings. Returns whether an update is being offered. */
export async function checkNow(): Promise<boolean> {
  const info = await api.updateCheck();
  updater.offer = info;
  return !!info;
}

export async function deferOffer() {
  const offer = updater.offer;
  updater.offer = null;
  updater.problem = null;
  if (offer && (await autoUpdateEnabled())) await api.setSetting(DEFERRED_KEY, offer.version);
}

export async function install() {
  const offer = updater.offer;
  updater.offer = null;
  updater.installing = true;
  updater.error = null;
  updater.progress = 0;
  const off = await listen<{ downloaded: number; total: number | null }>("update-progress", (e) => {
    const { downloaded, total } = e.payload;
    updater.progress = total ? Math.min(100, Math.round((downloaded / total) * 100)) : null;
  });
  try {
    await api.setSetting(DEFERRED_KEY, "");
    // The desktop installer closes Tutio without its usual exit, so upload first.
    if (!isAndroid) await api.syncNow().catch(() => {});
    await api.updateInstall(); // desktop: installs silently and reopens the app
    // Android: returns once the system installer is open; it replaces the app on confirm.
    updater.installing = false;
    updater.handedOff = true;
  } catch (e) {
    updater.installing = false;
    // Keep the offer up so the person can try again (after allowing installs on Android,
    // or once the connection is back).
    if (offer) {
      updater.offer = offer;
      updater.problem = String(e);
    } else {
      updater.error = String(e);
    }
  } finally {
    off();
  }
}
