// The player preferences, one copy for every page (Settings edits them, the player and the
// source choice read them). Part of them is the profile's and follows it to every device, the
// rest stays on this one: the backend keeps each where it lives (R-SET-6).
import { api } from "./api";
import { editablePrefs } from "./prefs";
import type { PlayerPrefs } from "./types";

/** What an unset preference means (the backend and the player use the same). */
export const PLAYER_DEFAULTS: PlayerPrefs = {
  hwdec: true,
  subScale: 1,
  subColor: "#FFFFFF",
  subStyle: "outline",
  subPos: 100,
  volume: 100,
  seekStep: 10,
  autoNext: true,
  torrents: "allow",
  hideCam: true,
  maxSizeGb: 0,
};

export const playerPrefs: PlayerPrefs = $state({ ...PLAYER_DEFAULTS });

/** Only what changed goes out: the profile's part syncs, and sending all of it again would
 * write this device's older copy over a change made on another one. */
function changes(next: PlayerPrefs, saved: PlayerPrefs) {
  const changed: Record<string, unknown> = {};
  for (const key of new Set([...Object.keys(next), ...Object.keys(saved)]) as Set<keyof PlayerPrefs>)
    if (next[key] !== saved[key]) changed[key] = next[key] ?? null;
  return changed;
}

const store = editablePrefs(playerPrefs, PLAYER_DEFAULTS, api.playerPrefs, (next, saved) =>
  api.savePlayerPrefs(changes(next, saved)),
);

/** Read the saved preferences: at the start, when somebody else watches, after a sync. */
export async function loadPlayerPrefs(): Promise<PlayerPrefs> {
  await store.load();
  return playerPrefs;
}

/**
 * Change some preferences and save those, in order. When the saved copy hasn't been read yet
 * (still loading, or the app didn't answer the first time) it is read first, so the change lands
 * on it and not on the defaults; false (nothing saved) when it still can't be read. A change
 * that couldn't be saved goes back to what is, and the error is thrown.
 */
export const savePlayerPrefs = store.save;
