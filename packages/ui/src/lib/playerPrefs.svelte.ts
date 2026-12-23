// The player preferences, one copy for every page (Settings edits them, the player and the
// source choice read them). Saved as the `player` setting; read by the backend too.
import { api } from "./api";
import { settledStore } from "./prefs";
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
  maxSizeGb: 0,
};

export const playerPrefs: PlayerPrefs = $state({ ...PLAYER_DEFAULTS });

// Nothing is saved before the saved copy was read: a quick tap would reset the others.
const store = settledStore(api.playerPrefs, api.savePlayerPrefs);

/** The preferences as last read or saved. */
let kept: PlayerPrefs = { ...PLAYER_DEFAULTS };

function adopt(saved: Partial<PlayerPrefs>) {
  for (const k of Object.keys(playerPrefs)) delete playerPrefs[k as keyof PlayerPrefs];
  Object.assign(playerPrefs, PLAYER_DEFAULTS, saved);
  kept = $state.snapshot(playerPrefs) as PlayerPrefs;
}

/** Read the saved preferences (unreadable ones count as unset). */
export async function loadPlayerPrefs(): Promise<PlayerPrefs> {
  adopt(await store.load().catch(() => ({})));
  return playerPrefs;
}

/**
 * Change some preferences and save them all. When the saved copy hasn't been read yet (still
 * loading, or the app didn't answer the first time) it is read first, so the change lands on
 * it and not on the defaults; false (nothing saved) when it still can't be read.
 */
export async function savePlayerPrefs(patch: Partial<PlayerPrefs>): Promise<boolean> {
  if (!store.settled) {
    const saved = await store.load().catch(() => (store.settled ? {} : null));
    if (saved) adopt(saved);
  }
  Object.assign(playerPrefs, patch);
  const now = $state.snapshot(playerPrefs) as PlayerPrefs;
  const saved = await store.save(now);
  if (saved) kept = now;
  return saved;
}

/** Puts back what `patch` changed and couldn't be saved, unless it was changed again meanwhile:
 * a screen that kept showing it would save it with the next change. */
export function undoPlayerPrefs(patch: Partial<PlayerPrefs>) {
  for (const k of Object.keys(patch) as (keyof PlayerPrefs)[]) {
    if (playerPrefs[k] === patch[k]) Object.assign(playerPrefs, { [k]: kept[k] });
  }
}
