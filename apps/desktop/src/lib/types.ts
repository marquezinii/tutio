// Mirrors of the Rust types in crates/tutio-core (serde camelCase).

export interface Manifest {
  id: string;
  version: string;
  name: string;
  description?: string | null;
  logo?: string | null;
  types: string[];
  catalogs: { type: string; id: string; name?: string | null }[];
  behaviorHints: { adult: boolean; p2p: boolean; configurable: boolean };
}

export interface Addon {
  transportUrl: string;
  manifest: Manifest;
  enabled: boolean;
}

export interface CatalogRef {
  transportUrl: string;
  addonName: string;
  type: string;
  id: string;
  name: string;
}

export interface MetaPreview {
  id: string;
  type: string;
  name: string;
  poster?: string | null;
  posterShape?: string | null;
  background?: string | null;
  logo?: string | null;
  description?: string | null;
  releaseInfo?: string | null;
  imdbRating?: string | null;
  genres: string[];
}

export interface Video {
  id: string;
  title?: string | null;
  released?: string | null;
  season?: number | null;
  episode?: number | null;
  thumbnail?: string | null;
  overview?: string | null;
}

export interface Meta extends MetaPreview {
  runtime?: string | null;
  cast: string[];
  director: string[];
  videos: Video[];
}

export interface Subtitle {
  id?: string | null;
  url: string;
  lang: string;
}

export interface Stream {
  url?: string | null;
  ytId?: string | null;
  infoHash?: string | null;
  fileIdx?: number | null;
  externalUrl?: string | null;
  name?: string | null;
  title?: string | null;
  description?: string | null;
  sources: string[];
  subtitles: Subtitle[];
  behaviorHints: {
    notWebReady: boolean;
    bingeGroup?: string | null;
    filename?: string | null;
    videoSize?: number | null;
  };
}

export type AddonResult<T> = { addonId: string; addonName: string; addonUrl?: string } & (
  | { status: "ok"; data: T }
  | { status: "err"; message: string }
);

export interface Progress {
  videoId: string;
  metaId: string;
  metaType: string;
  name: string;
  poster?: string | null;
  background?: string | null;
  positionSecs: number;
  durationSecs: number;
  updatedAt: number;
  /** JSON of the last stream played (local only), for one-click resume. */
  stream?: string | null;
}

export interface LibraryItem {
  metaId: string;
  metaType: string;
  name: string;
  poster?: string | null;
  addedAt: number;
}

export interface PlaybackInfo {
  url: string;
  infoHash?: string | null;
  fileName?: string | null;
}

export type PlayerEvent =
  | { type: "fileLoaded" }
  | { type: "playbackRestart" }
  | { type: "endFile"; reason: string; error?: string | null }
  | { type: "property"; name: string; value: unknown }
  | { type: "shutdown" };

export interface Profile {
  id: number;
  uid: string;
  name: string;
  color: string;
  avatar?: string | null;
  position: number;
}

export interface WatchedItem {
  itemId: string;
  metaId: string;
  metaType: string;
  name: string;
  markedAt?: number;
}

export interface ImportPreview {
  name: string;
  addons: number;
  library: number;
  progress: number;
  watched: number;
}

export interface ImportReport {
  profiles: { name: string; library: number; progress: number; watched: number }[];
  addonsAdded: number;
  addonsFailed: string[];
}

export type SourceMode = "auto" | "manual";
export type QualityPref = "best" | "fhd" | "hd";

export interface PlayerPrefs {
  audioLangs?: string;
  subLangs?: string;
  subScale?: number;
  hwdec?: boolean;
  /** How a source is chosen when the person presses Watch. Default: auto. */
  sourceMode?: SourceMode;
  /** Picture the automatic mode aims for. Default: fhd (up to 1080p). */
  quality?: QualityPref;
}

/** A ranked stream from automatic mode. */
export interface Candidate {
  stream: Stream;
  addonUrl: string;
  addonName: string;
  score: number;
  resolution: number;
}

export interface AddonsAccess {
  editable: boolean;
  locked: boolean;
  isOwner: boolean;
  ownerName: string;
}

export interface HomePrefs {
  /** Catalog keys (`transportUrl|type|id`) hidden from the home screen. */
  hidden?: string[];
}

export interface SyncInfo {
  available: boolean;
  email?: string | null;
  lastSync?: number | null;
  error?: string | null;
  customUrl?: string | null;
}
