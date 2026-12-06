import type { MetaPreview, Stream, Video } from "./types";
  import { t } from "./i18n/index.svelte";
import type { MessageKey } from "./i18n/en";

/** What the player page should play next. Set by the detail page before navigating. */
export interface PlaybackRequest {
  stream: Stream;
  meta: MetaPreview;
  video?: Video;
  videoId: string;
}

export const playback = $state<{ request: PlaybackRequest | null }>({ request: null });

export function formatTime(secs: number | null | undefined): string {
  if (secs == null || !Number.isFinite(secs) || secs < 0) return "0:00";
  const s = Math.floor(secs % 60)
    .toString()
    .padStart(2, "0");
  const m = Math.floor((secs / 60) % 60);
  const h = Math.floor(secs / 3600);
  return h > 0 ? `${h}:${m.toString().padStart(2, "0")}:${s}` : `${m}:${s}`;
}

const KNOWN_TYPES = ["movie", "series", "channel", "tv"] as const;

/** Plural label for a content type ("Movies"); unknown addon types show as-is. */
export function typeLabel(type: string): string {
  return (KNOWN_TYPES as readonly string[]).includes(type) ? t(`type.${type}` as MessageKey) : type;
}

/** Singular label for a content type ("Movie"). */
export function typeLabelOne(type: string): string {
  return (KNOWN_TYPES as readonly string[]).includes(type) ? t(`type.${type}.one` as MessageKey) : type;
}
