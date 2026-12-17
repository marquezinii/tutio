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

/**
 * Android: an update can be ready but held back by the system (Tutio may not install apps
 * yet, or Android 7-11 wants a tap). Nothing pops up for it; Settings in the bottom bar just
 * gets a small dot. Reads the status now and then; returns the cleanup.
 */
export function watchUpdates(): () => void {
  const first = setTimeout(refreshUpdates, 90_000); // after the first background look
  const every = setInterval(refreshUpdates, 30 * 60_000);
  return () => {
    clearTimeout(first);
    clearInterval(every);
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
  updates.status = await pending;
  return updates.status;
}

/** Installs the ready update now (desktop: restarts into it; Android: installs, or opens the
 * switch Tutio needs first). */
export async function applyNow() {
  await api.updateApply();
  await refreshUpdates();
}
