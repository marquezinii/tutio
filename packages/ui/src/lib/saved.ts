// What was saved earlier, read back as something nobody checked: an older or newer version of
// Tutio wrote it, or a backup put it there as it was in the file. One field of the wrong type
// reads as unset, as the core reads the same settings (crates/tutio-core/src/player_prefs.rs);
// taken as it came, it broke the page that used it at every launch.
import type { HomePrefs, PlayerPrefs } from "./types";

/** The object `raw` holds, empty when it holds something else. Throws `SyntaxError` on bad JSON:
 * the stores in prefs.ts tell that apart from a read that failed. */
export function savedObject(raw: string | null | undefined): Record<string, unknown> {
  const value: unknown = JSON.parse(raw || "{}");
  return isObject(value) ? value : {};
}

const isObject = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null && !Array.isArray(value);

/** Takes a saved value as a `T`, or as unset. */
export type Read<T> = (value: unknown) => T | undefined;

export const text: Read<string> = (v) => (typeof v === "string" ? v : undefined);
export const flag: Read<boolean> = (v) => (typeof v === "boolean" ? v : undefined);
export const amount: Read<number> = (v) => (typeof v === "number" && Number.isFinite(v) ? v : undefined);
/** One of the values a choice offers. */
export const oneOf =
  <const T extends string>(...choices: T[]): Read<T> =>
  (v) =>
    choices.find((choice) => choice === v);
/** A list's texts, without whatever else is in it. */
export const texts: Read<string[]> = (v) => (Array.isArray(v) ? v.filter((item) => typeof item === "string") : undefined);

/** How each field of `T` is read: a field added to `T` without its reader doesn't compile. */
export type Readers<T> = { [K in keyof T]-?: Read<NonNullable<T[K]>> };

/** `saved` with its wrong fields left out. Fields `T` doesn't have stay: a newer version of Tutio
 * put them there, and what is read here is saved again whole. */
export function readFields<T>(saved: Record<string, unknown>, readers: Readers<T>): Partial<T> {
  const read: Record<string, unknown> = { ...saved };
  for (const [name, reader] of Object.entries<Read<unknown>>(readers)) {
    const value = Object.hasOwn(saved, name) ? reader(saved[name]) : undefined;
    if (value === undefined) delete read[name];
    else read[name] = value;
  }
  return read as Partial<T>;
}

const PLAYER: Readers<PlayerPrefs> = {
  audioLangs: text,
  subLangs: text,
  subsOff: flag,
  subScale: amount,
  subColor: text,
  subStyle: oneOf("outline", "shadow", "box"),
  subPos: amount,
  subBold: flag,
  hwdec: flag,
  smartHdr: flag,
  matchRate: flag,
  volume: amount,
  normalize: flag,
  soundMode: oneOf("original", "voices", "even", "night"),
  passthrough: flag,
  seekStep: amount,
  startFullscreen: flag,
  autoNext: flag,
  autoSkip: flag,
  torrents: oneOf("allow", "avoid", "never"),
  maxSizeGb: amount,
  hideCam: flag,
  excludeWords: text,
  sourceMode: oneOf("auto", "manual"),
  quality: oneOf("best", "fhd", "hd"),
};

/** What `player_prefs_get` answers. */
export const readPlayerPrefs = (saved: unknown): PlayerPrefs => readFields(isObject(saved) ? saved : {}, PLAYER);

/** The `home` setting. */
export const readHomePrefs = (raw: string | null | undefined): HomePrefs =>
  readFields<HomePrefs>(savedObject(raw), { hidden: texts });
