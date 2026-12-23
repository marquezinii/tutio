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

export async function loadPlayerPrefs(): Promise<PlayerPrefs> {
  await store.load();
  return playerPrefs;
}

export const savePlayerPrefs = store.save;
