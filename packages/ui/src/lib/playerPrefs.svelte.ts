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

/** Read the saved preferences (unreadable ones count as unset). */
export async function loadPlayerPrefs(): Promise<PlayerPrefs> {
  const saved = await store.load().catch(() => ({}) as PlayerPrefs);
  for (const k of Object.keys(playerPrefs)) delete playerPrefs[k as keyof PlayerPrefs];
  Object.assign(playerPrefs, PLAYER_DEFAULTS, saved);
  return playerPrefs;
}

/** Change some preferences and save them all; false (nothing saved) before they loaded. */
export function savePlayerPrefs(patch: Partial<PlayerPrefs> = {}): Promise<boolean> {
  Object.assign(playerPrefs, patch);
  return store.save($state.snapshot(playerPrefs) as PlayerPrefs);
}
