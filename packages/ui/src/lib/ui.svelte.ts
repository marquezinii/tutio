import { api } from "./api";
import { settledStore } from "./prefs";

export type PosterSize = "small" | "medium" | "large";

/** Look-and-feel preferences, saved per device under the `ui` setting. */
export interface UiPrefs {
  posterSize: PosterSize;
  /** The home hero moves to the next title by itself. */
  heroAutoplay: boolean;
  /** Fewer transitions and no moving hero, on top of the system setting. */
  reduceMotion: boolean;
  /** Show the "Continue watching" row on the home screen. */
  showContinue: boolean;
  /** "New in <year>" rows for movies and series. */
  showReleases: boolean;
  /** One row per popular genre (Action, Comedy…). */
  showGenres: boolean;
  /** A row with the titles saved to the library. */
  showMyList: boolean;
  /** Ranked "Top 10" rows with big numbers, from the popular movies and series. */
  showTop10: boolean;
  /** Titles, synopses, posters and logos in the app's language when an official one exists. */
  localizedArt: boolean;
}

const DEFAULTS: UiPrefs = {
  posterSize: "medium",
  heroAutoplay: true,
  reduceMotion: false,
  showContinue: true,
  showReleases: true,
  showGenres: true,
  showMyList: true,
  showTop10: true,
  localizedArt: true,
};

export const ui = $state<UiPrefs>({ ...DEFAULTS });

const POSTER_W: Record<PosterSize, string> = {
  small: "clamp(118px, 9vw, 150px)",
  medium: "clamp(140px, 11vw, 186px)",
  large: "clamp(170px, 14vw, 236px)",
};
// Phones: about three and a half posters across a row, as in the streaming apps.
const POSTER_W_PHONE: Record<PosterSize, string> = {
  small: "96px",
  medium: "112px",
  large: "132px",
};

function apply() {
  if (typeof document === "undefined") return;
  const root = document.documentElement;
  const sizes = root.classList.contains("mobile") ? POSTER_W_PHONE : POSTER_W;
  root.style.setProperty("--poster-w", sizes[ui.posterSize] ?? sizes.medium);
  root.classList.toggle("reduce-motion", ui.reduceMotion);
}

// Nothing is saved before the saved copy was read: one change would reset all the others.
const store = settledStore<Partial<UiPrefs>>(
  async () => {
    const raw = await api.setting("ui");
    return raw ? (JSON.parse(raw) as Partial<UiPrefs>) : {};
  },
  (prefs) => api.setSetting("ui", JSON.stringify(prefs)),
);

function adopt(saved: Partial<UiPrefs>) {
  Object.assign(ui, DEFAULTS, saved);
}

export async function loadUi() {
  // Unreadable or unanswered: the defaults, for now.
  adopt(await store.load().catch(() => ({})));
  apply();
}

/**
 * Change some preferences and save them all. When the saved copy hasn't been read yet (the app
 * didn't answer at launch) it is read first, so the change lands on it; nothing is saved while
 * it still can't be read. True once saved. Not saved (false) or failed (thrown): the change is
 * put back, unless a newer change to the same preference was made meanwhile.
 */
export async function saveUi(patch: Partial<UiPrefs>): Promise<boolean> {
  if (!store.settled) {
    const saved = await store.load().catch(() => (store.settled ? {} : null));
    if (saved) adopt(saved);
  }
  const before: Partial<UiPrefs> = {};
  for (const k of Object.keys(patch) as (keyof UiPrefs)[]) Object.assign(before, { [k]: ui[k] });
  Object.assign(ui, patch);
  apply();
  const putBack = () => {
    for (const k of Object.keys(patch) as (keyof UiPrefs)[]) {
      if (ui[k] === patch[k]) Object.assign(ui, { [k]: before[k] });
    }
    apply();
  };
  try {
    if (await store.save({ ...ui })) return true;
  } catch (e) {
    putBack();
    throw e;
  }
  putBack();
  return false;
}

/** True when motion should be kept to a minimum (system setting or Tutio's own). */
export function calm(): boolean {
  const system = typeof matchMedia !== "undefined" && matchMedia("(prefers-reduced-motion: reduce)").matches;
  return system || ui.reduceMotion;
}

/**
 * Sharper posters on high-density screens (and with large posters): metahub URLs carry their
 * size in the path (`/poster/small/…`), so ask for the next size up instead of upscaling.
 */
export function sharper(url: string | null | undefined): string | undefined {
  if (!url) return undefined;
  const dense = typeof devicePixelRatio !== "undefined" && devicePixelRatio >= 1.5;
  if (!url.includes("metahub.space") || !(dense || ui.posterSize === "large")) return url;
  return url.replace("/poster/small/", "/poster/medium/");
}

/**
 * Addresses to try for a piece of artwork, best first. metahub answers 404 for a moment while
 * its cache fills (and busy connections drop the odd request), so a failed image gets the other
 * size and then one plain retry before the card falls back to the title.
 */
export function artCandidates(url: string | null | undefined, id?: string): string[] {
  // Some catalog items come without artwork; like Stremio, IMDb titles then use metahub's.
  const first = sharper(url ?? (id && /^tt\d+$/.test(id) ? `https://images.metahub.space/poster/small/${id}/img` : null));
  if (!first) return [];
  const list = [first];
  if (first.includes("metahub.space")) {
    list.push(first.includes("/medium/") ? first.replace("/medium/", "/small/") : first.replace("/small/", "/medium/"));
  }
  list.push(`${first}${first.includes("?") ? "&" : "?"}retry=1`);
  return [...new Set(list)];
}

/** Pause before trying the next address, so a cache that is filling has time to answer. */
export const ART_RETRY_MS = 1500;
