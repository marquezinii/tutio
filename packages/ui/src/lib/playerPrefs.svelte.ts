// The player preferences, one copy for every page (Settings edits them, the player and the
// source choice read them). Saved as the `player` setting; read by the backend too.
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
  maxSizeGb: 0,
};

export const playerPrefs: PlayerPrefs = $state({ ...PLAYER_DEFAULTS });

const store = editablePrefs(playerPrefs, PLAYER_DEFAULTS, api.playerPrefs, api.savePlayerPrefs);

/** Read the saved preferences (unreadable ones count as unset). */
export async function loadPlayerPrefs(): Promise<PlayerPrefs> {
  await store.load();
  return playerPrefs;
}

/**
 * Change some preferences and save them all, in order. When the saved copy hasn't been read yet
 * (still loading, or the app didn't answer the first time) it is read first, so the change lands
 * on it and not on the defaults; false (nothing saved) when it still can't be read. A change
 * that couldn't be saved goes back to what is, and the error is thrown.
 */
export const savePlayerPrefs = store.save;
