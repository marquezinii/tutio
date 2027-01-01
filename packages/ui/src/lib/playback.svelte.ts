import { goto } from "$app/navigation";
import { playerPrefs } from "./playerPrefs.svelte";
import { viewer } from "./session.svelte";
import type { PickedDub } from "./player/audio";
import type { Binge, Candidate, MetaPreview, Progress, SourceMode, Stream, Video } from "./types";
import { locale, t } from "./i18n/index.svelte";
import type { MessageKey } from "./i18n/en";
import { savedObject } from "./saved";

/** What the player page should play next. Set before navigating to /player. */
interface PlaybackRequest {
  /** A specific link (picked by hand or saved). Absent: automatic mode picks one. */
  stream?: Stream;
  /** Addon that served `stream`, so its result counts toward that addon's history. */
  addonUrl?: string;
  addonName?: string;
  /** `stream` was picked by hand in the list, just now: automatic mode learns from it. */
  picked?: boolean;
  /** Start at 0 even if there is saved progress ("Watch" next to "Resume"). */
  fromStart?: boolean;
  /** Playback speed carried over from the previous episode (binge at 1.25×). Default 1. */
  speed?: number;
  /** The link the previous episode played from: automatic mode prefers the same release. */
  binge?: Binge;
  /** The source opened behind the previous episode (player/preload.ts): tried before any other. */
  ready?: Candidate;
  /** The audio track picked by hand in the previous episode: this one's closest is played. */
  dub?: PickedDub;
  /** The address of the title's page, when it is right behind the player in the history. */
  fromTitle?: string;
  meta: MetaPreview;
  video?: Video;
  videoId: string;
}

// A navigation hands one request to the player. Browser history must never replay a previous
// viewer's source or revive a request after the player has consumed it.
let pending: { who: string; request: PlaybackRequest } | null = null;

export function queuePlayback(request: PlaybackRequest) {
  pending = { who: viewer(), request };
}

export function takePlayback(): PlaybackRequest | null {
  const next = pending;
  pending = null;
  return next?.who === viewer() ? next.request : null;
}

/** Settings, Resume and the title page all read the same saved choice. */
export function sourceMode(): SourceMode {
  return playerPrefs.sourceMode === "manual" ? "manual" : "auto";
}

/** Same identity the backend uses (`autopick::source_key`), to skip sources already tried. */
export function streamKey(s: Stream): string {
  // Same order as the player's source(): a debrid link that also names its torrent is the link.
  if (s.url && !s.url.startsWith("magnet:")) return s.url;
  if (s.infoHash) return `${s.infoHash.toLowerCase()}:${s.fileIdx ?? 4294967295}`;
  return s.url ?? "";
}

/**
 * Whether the player streams this link through the torrent engine. As the backend's `source()`:
 * a web address wins, so a debrid link that also names its torrent is a direct link.
 */
export function isTorrentStream(s: Stream): boolean {
  if (s.url && !s.url.startsWith("magnet:")) return false;
  return !!s.infoHash || !!s.url?.startsWith("magnet:");
}

/** Sources that are only a page of another site ("watch it on Netflix"): opened outside Tutio. */
export function isOutsideLink(s: Stream): boolean {
  return !s.url && !s.infoHash && !s.ytId && /^https:\/\//i.test(s.externalUrl ?? "");
}

/**
 * The sources of an add-on's answer worth a line in the list: what the player plays, and pages of
 * other sites, which a kids profile isn't sent to. The rest (YouTube, an odd address) would only
 * fail. The order is the backend's `Stream::source()`.
 */
export function listedStreams(streams: Stream[], kids: boolean): Stream[] {
  return streams.filter((s) => s.url || s.infoHash || (!kids && isOutsideLink(s)));
}

/** The link an episode played from, for the next episode to prefer the same release. */
export function bingeOf(c: Pick<Candidate, "stream" | "addonUrl">): Binge {
  return {
    addonUrl: c.addonUrl,
    bingeGroup: c.stream.behaviorHints?.bingeGroup ?? null,
    infoHash: c.stream.infoHash ?? null,
  };
}

/** Minutes from an add-on's runtime text: "45 min", "1h 30min", "2h", "90". */
export function runtimeMinutes(runtime?: string | null): number | undefined {
  if (!runtime) return undefined;
  const text = runtime.toLowerCase();
  const hours = /(\d+)\s*h/.exec(text);
  const mins = /(\d+)\s*m/.exec(text);
  if (hours || mins) return Number(hours?.[1] ?? 0) * 60 + Number(mins?.[1] ?? 0) || undefined;
  const bare = /^\s*(\d+)\s*$/.exec(text);
  return bare ? Number(bare[1]) || undefined : undefined;
}

/**
 * An add-on's runtime as a title's page says it: "142 min" is "2h 22m" (each language's own
 * short units). Under an hour, or in words this can't read, it stays as it came.
 */
export function runtimeText(runtime: string): string {
  const mins = runtimeMinutes(runtime);
  if (mins === undefined || mins < 60) return runtime;
  const part = (n: number, unit: string) =>
    new Intl.NumberFormat(locale(), { style: "unit", unit, unitDisplay: "narrow" }).format(n);
  return [part(Math.floor(mins / 60), "hour"), mins % 60 ? part(mins % 60, "minute") : ""].filter(Boolean).join(" ");
}

/**
 * Below how many seconds a file can't be the film or episode but a debrid service's
 * "downloading…" or error clip (Torrentio, Comet and MediaFusion answer an uncached file with
 * one), which would otherwise "play", count as a success and end the title in seconds. 0: no
 * file is too short (live channels, short shows with a runtime of a few minutes).
 */
export function placeholderLimit(type: string, runtimeMins?: number): number {
  if (type !== "movie" && type !== "series") return 0;
  if (runtimeMins !== undefined && runtimeMins <= 3) return 0;
  return runtimeMins !== undefined && runtimeMins >= 20 ? 120 : 60;
}

/**
 * Season and episode from an id like "tt0944947:2:5". A Kitsu id ("kitsu:12345:5") is the show,
 * then the episode, with no season.
 */
export function episodeOf(videoId: string): Video | undefined {
  const parts = videoId.split(":");
  if (parts.length < 3) return undefined;
  const season = Number(parts[parts.length - 2]);
  const episode = Number(parts[parts.length - 1]);
  if (!Number.isInteger(episode)) return undefined;
  if (parts[0] === "kitsu") return { id: videoId, episode };
  const plausible = Number.isInteger(season) && season >= 0 && season <= 100;
  return plausible ? { id: videoId, season, episode } : undefined;
}

/** The episode an id names, as the cards say it: "S1 E2", or "Episode 41" without seasons. */
export function episodeLabel(videoId: string): string | null {
  const v = episodeOf(videoId);
  if (!v) return null;
  return v.season == null ? t("detail.episode", { n: v.episode ?? "" }) : t("episode.short", { s: v.season, e: v.episode ?? 0 });
}

/** Start playing right away; the player finds the best source itself. */
export function playAuto(meta: MetaPreview, videoId: string, video?: Video, fromStart = false) {
  queuePlayback({ meta, video: video ?? episodeOf(videoId), videoId, fromStart });
  goto("/player");
}

/**
 * Resume a "continue watching" entry: with the link it was last played from, or (automatic
 * mode, e.g. progress that came from another device) with the best source found now.
 * Returns false when the caller should show the sources list instead.
 */
export function resume(p: Progress): boolean {
  let stream: Stream | undefined;
  if (p.stream) {
    try {
      const saved = savedObject(p.stream);
      if (saved.url || saved.infoHash || saved.ytId || saved.externalUrl) stream = saved as unknown as Stream;
    } catch {
      stream = undefined;
    }
  }
  if (!stream && sourceMode() !== "auto") return false;
  queuePlayback({
    stream,
    meta: { id: p.metaId, type: p.metaType, name: p.name, poster: p.poster, background: p.background, genres: [] },
    // An id that doesn't say which episode is still one: the player needs it to find the next.
    video: episodeOf(p.videoId) ?? (p.videoId !== p.metaId ? { id: p.videoId } : undefined),
    videoId: p.videoId,
  });
  goto("/player");
  return true;
}

export function formatTime(secs: number | null | undefined): string {
  if (secs == null || !Number.isFinite(secs) || secs < 0) return "0:00";
  const s = Math.floor(secs % 60)
    .toString()
    .padStart(2, "0");
  const m = Math.floor((secs / 60) % 60);
  const h = Math.floor(secs / 3600);
  return h > 0 ? `${h}:${m.toString().padStart(2, "0")}:${s}` : `${m}:${s}`;
}

/** How long is left of something, as one plans an evening: "30 min", "1h 3m". */
export const leftText = (secs: number): string => runtimeText(`${Math.max(1, Math.ceil(secs / 60))} min`);

/** The kinds of content the app has its own words for (`type.<kind>` and `type.<kind>.one`). */
const KNOWN_TYPES = new Set(["movie", "series", "channel", "tv"]);

/** An add-on's own type ("anime", "podcasts") as a label: "Anime". */
const capitalized = (type: string) => type.charAt(0).toLocaleUpperCase() + type.slice(1);

/** Plural label for a content type ("Movies"); unknown addon types show as they come, capitalized. */
export function typeLabel(type: string): string {
  return KNOWN_TYPES.has(type) ? t(`type.${type}` as MessageKey) : capitalized(type);
}

/** Singular label for a content type ("Movie"). */
export function typeLabelOne(type: string): string {
  return KNOWN_TYPES.has(type) ? t(`type.${type}.one` as MessageKey) : capitalized(type);
}
