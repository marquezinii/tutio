// Updates run by themselves in the backend (crates/tutio-shell/src/update.rs): a newer build is
// found, downloaded and checked in the background and installs when nobody is using Tutio (on
// the desktop as it closes, on Android once it is in the background). Nothing pops up for it.
// Settings is the only place that shows where updates stand, and lets the person hurry them.
import { api } from "./api";
import type { UpdateStatus } from "./commands";

export type { UpdateStatus };

export const updates = $state<{ status: UpdateStatus | null }>({ status: null });

/** Reads where updates stand. Never throws. */
export async function refreshUpdates(): Promise<UpdateStatus | null> {
  try {
    updates.status = await api.updateStatus();
  } catch (e) {
    console.warn("update status failed", e);
  }
  return updates.status;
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
  await api.updateApply();
  await refreshUpdates();
}
