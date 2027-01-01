// Smart HDR (docs/smart-hdr.md): the words for a film's HDR and for what each screen makes of it. The Windows
// app finds both out (apps/desktop/src-tauri/src/hdr.rs); whether a screen gains from HDR is the core's rule.
import type { MessageKey } from "./i18n/en";
import type { ScreenInfo } from "./types";

const NAMES = { dolbyVision: "Dolby Vision", hdr10Plus: "HDR10+", hdr10: "HDR10", hlg: "HLG" };

/** The player's `hdr` property; `null` for a film without it. */
export interface FilmHdr {
  format: keyof typeof NAMES;
  /** The screen is getting HDR, not the picture adapted to an ordinary one. */
  shown: boolean;
  /** The screen the film is on. */
  screen: ScreenInfo | null;
  /** The screen would show it, if the person lets Tutio turn HDR on. */
  offer: boolean;
}

export const hdrName = (film: FilmHdr) => NAMES[film.format];

/** How the film is being shown, and why it isn't in HDR when it isn't. */
export function hdrShown({ shown, screen }: FilmHdr): MessageKey {
  if (shown) return "hdr.shown";
  if (!screen || screen.on) return "hdr.adapted";
  if (!screen.hdr) return "hdr.adaptedNone";
  return screen.gains ? "hdr.adaptedOff" : "hdr.adaptedDim";
}

/** What a screen does with HDR, for Settings. */
export function screenHdr({ hdr, gains, nits }: ScreenInfo): MessageKey {
  if (!hdr) return "hdr.screenNone";
  if (!gains) return "hdr.screenDim";
  return nits === null ? "hdr.screen" : "hdr.screenNits";
}

/** The brightness those texts name. */
export const nitsOf = (screen: ScreenInfo | null) => ({ nits: Math.round(screen?.nits ?? 0) });
