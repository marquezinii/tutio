import { MediaQuery } from "svelte/reactivity";
import { api } from "./api";
import { layout } from "./layout.svelte";
import { editablePrefs } from "./prefs";
import { flag, oneOf, readFields, savedObject, type Readers } from "./saved";

export type PosterSize = "small" | "medium" | "large";

/** Look-and-feel preferences, saved per device under the `ui` setting. */
export interface UiPrefs {
  posterSize: PosterSize;
  /** The home hero moves to the next title by itself. */
  heroAutoplay: boolean;
  /** Fewer transitions and no moving hero, on top of the system setting. */
  reduceMotion: boolean;
  /** Show the way to "Tonight" on the home screen. */
  showTonight: boolean;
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
  /** Leave out of Home's rows and Explore what the profile has seen (R-LIB-12). */
  hideSeen: boolean;
}

const DEFAULTS: UiPrefs = {
  posterSize: "medium",
  heroAutoplay: true,
  reduceMotion: false,
  showTonight: true,
  showContinue: true,
  showReleases: true,
  showGenres: true,
  showMyList: true,
  showTop10: true,
  localizedArt: true,
  hideSeen: false,
};

const READERS: Readers<UiPrefs> = {
  posterSize: oneOf("small", "medium", "large"),
  heroAutoplay: flag,
  reduceMotion: flag,
  showTonight: flag,
  showContinue: flag,
  showReleases: flag,
  showGenres: flag,
  showMyList: flag,
  showTop10: flag,
  localizedArt: flag,
  hideSeen: flag,
};

export const ui = $state<UiPrefs>({ ...DEFAULTS });

const POSTER_W: Record<PosterSize, string> = {
  small: "clamp(118px, 9vw, 150px)",
  medium: "clamp(140px, 11vw, 186px)",
  large: "clamp(170px, 14vw, 236px)",
};
// Phones: about a third of one more poster at the edge, on any of them, so a row is seen to go on.
// (52px: the margin and the three gaps before it.) Held sideways they keep their size.
const POSTER_W_PHONE: Record<PosterSize, string> = {
  small: "clamp(76px, calc((min(100vw, 100vh) - 64px) / 4.3), 104px)",
  medium: "clamp(92px, calc((min(100vw, 100vh) - 52px) / 3.35), 132px)",
  large: "clamp(120px, calc((min(100vw, 100vh) - 40px) / 2.4), 170px)",
};

function apply() {
  if (typeof document === "undefined") return;
  const root = document.documentElement;
  const sizes = layout.mobile ? POSTER_W_PHONE : POSTER_W;
  root.style.setProperty("--poster-w", sizes[ui.posterSize] ?? sizes.medium);
  root.classList.toggle("reduce-motion", ui.reduceMotion);
}

// A browser's window made narrow or wide changes the arrangement on the spot, and the posters'
// size with it (layout.svelte.ts, imported above, hears the window first).
if (typeof window !== "undefined") addEventListener("resize", apply);

const store = editablePrefs(
  ui,
  DEFAULTS,
  async () => readFields(savedObject(await api.setting("ui")), READERS),
  (prefs) => api.setSetting("ui", JSON.stringify(prefs)),
  apply,
);

export const loadUi = store.load;
export const saveUi = store.save;

const lessMotion =
  typeof window !== "undefined" && typeof window.matchMedia === "function"
    ? new MediaQuery("(prefers-reduced-motion: reduce)")
    : null;

/** True when motion should be kept to a minimum (system setting or Tutio's own). What is drawn by
 * it follows the system's setting when that changes. */
export function calm(): boolean {
  return (lessMotion?.current ?? false) || ui.reduceMotion;
}

/**
 * Sharper posters on high-density screens (and with large posters): metahub URLs carry their
 * size in the path (`/poster/small/…`), so ask for the next size up instead of upscaling.
 */
function sharper(url: string | null | undefined): string | undefined {
  if (!url) return undefined;
  const dense = typeof devicePixelRatio !== "undefined" && devicePixelRatio >= 1.5;
  if (!url.includes("metahub.space") || !(dense || ui.posterSize === "large")) return url;
  return url.replace("/poster/small/", "/poster/medium/");
}

/** Up to here metahub's small background (480 px wide) looks as sharp as its large one. */
const SMALL_BACKGROUND_PX = 530;

/** The background of a card `width` CSS pixels wide: metahub's small one where that is enough. */
export function cardBackground(url: string | null | undefined, width: number): string | null | undefined {
  const dense = typeof devicePixelRatio === "undefined" ? 1 : devicePixelRatio;
  if (!url?.includes("metahub.space") || width * dense > SMALL_BACKGROUND_PX) return url;
  return url.replace("/background/medium/", "/background/small/");
}

/** metahub's poster of an IMDb title. */
const knownPoster = (id?: string) =>
  id && /^tt\d+$/.test(id) ? sharper(`https://images.metahub.space/poster/small/${id}/img`) : undefined;

/**
 * Addresses to try for a piece of artwork, best first. metahub answers 404 for a moment while
 * its cache fills (and busy connections drop the odd request), so a failed image gets the other
 * size and then one plain retry before the card falls back to the title.
 */
export function artCandidates(url: string | null | undefined, id?: string): string[] {
  // Some catalog items come without artwork; like Stremio, IMDb titles then use metahub's.
  const known = knownPoster(id);
  const first = sharper(url) ?? known;
  if (!first) return [];
  const list = [first];
  if (first.includes("metahub.space")) {
    list.push(first.includes("/medium/") ? first.replace("/medium/", "/small/") : first.replace("/small/", "/medium/"));
  }
  list.push(`${first}${first.includes("?") ? "&" : "?"}retry=1`);
  // Another service's posters can all go at once (a key that ran out). Last, so one dropped
  // request doesn't swap the poster the person chose for this one.
  if (known && !first.includes("metahub.space")) list.push(known);
  return [...new Set(list)];
}

/** Pause before trying the next address, so a cache that is filling has time to answer. */
export const ART_RETRY_MS = 1500;
