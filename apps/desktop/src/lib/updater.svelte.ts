// Update flow:
//  * On launch (when "Update automatically" is on) ask the release feed for a newer build.
//  * If one exists, offer it: "Update now" downloads, installs and restarts; the X defers it.
//  * A deferred update is applied by itself on the next launch, before the app is used.
import { api, inTauri, listen } from "./api";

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
}>({ offer: null, installing: false, progress: null, error: null });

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
    if (deferred) {
      // The person said "not now" last time: this launch opens already updated.
      await install();
    } else {
      updater.offer = info;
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
  if (offer && (await autoUpdateEnabled())) await api.setSetting(DEFERRED_KEY, offer.version);
}

export async function install() {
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
    await api.updateInstall(); // restarts the app on success
  } catch (e) {
    updater.error = String(e);
    updater.installing = false;
  } finally {
    off();
  }
}
