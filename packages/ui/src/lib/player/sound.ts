// The sound modes, in Settings and in the player's audio column. What each one does to the sound
// is the core's (`tutio_core::sound`, docs/som.md): the interface only names them.
import type { MessageKey } from "../i18n/en";
import type { PlayerPrefs, SoundMode } from "../types";

export const SOUND_MODES: [SoundMode, MessageKey, MessageKey][] = [
  ["original", "sound.original", "sound.originalHint"],
  ["voices", "sound.voices", "sound.voicesHint"],
  ["even", "sound.even", "sound.evenHint"],
  ["night", "sound.night", "sound.nightHint"],
];

/** The mode in force: the one chosen, else what the old "even out the volume" switch meant
 * (the same rule as `PlayerPrefs::sound` in the core). */
export function soundMode(prefs: Pick<PlayerPrefs, "soundMode" | "normalize">): SoundMode {
  const chosen = SOUND_MODES.find(([mode]) => mode === prefs.soundMode)?.[0];
  return chosen ?? (prefs.normalize === true ? "night" : "original");
}

/** What choosing a mode saves: the old switch goes along, for an older app that reads a backup. One
 * that doesn't know "even" plays Night then, the closest it has. */
export const soundPatch = (mode: SoundMode): Partial<PlayerPrefs> => ({ soundMode: mode, normalize: mode === "night" || mode === "even" });

/** The loudest the volume goes: past 100 % the apps' players amplify and hold back what would
 * distort; a browser's `<video>` stops at 100 %. */
export const maxVolume = (web: boolean) => (web ? 100 : 130);

/** Where a drag that started at `from` may take the volume. Reaching for the top gives the film's
 * own loudness; going past it takes a second drag, so nobody amplifies by accident. */
export const dragCeiling = (from: number, max: number) => (from >= 100 ? max : Math.min(100, max));
