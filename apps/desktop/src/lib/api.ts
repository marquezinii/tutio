import { Channel, invoke } from "@tauri-apps/api/core";
import type {
  Addon,
  AddonResult,
  CatalogRef,
  LibraryItem,
  Meta,
  MetaPreview,
  PlaybackInfo,
  Progress,
  Stream,
} from "./types";

// Small in-memory cache so moving between pages feels instant.
const cache = new Map<string, { at: number; value: Promise<unknown> }>();
function cached<T>(key: string, ttlMs: number, load: () => Promise<T>): Promise<T> {
  const hit = cache.get(key);
  if (hit && Date.now() - hit.at < ttlMs) return hit.value as Promise<T>;
  const value = load().catch((e) => {
    cache.delete(key);
    throw e;
  });
  cache.set(key, { at: Date.now(), value });
  return value;
}

const MIN = 60_000;

export const api = {
  addons: () => invoke<Addon[]>("addons_list"),
  installAddon: (url: string) => {
    cache.clear();
    return invoke<Addon>("addon_install", { url });
  },
  removeAddon: (transportUrl: string) => {
    cache.clear();
    return invoke<void>("addon_remove", { transportUrl });
  },

  board: () => invoke<CatalogRef[]>("board"),
  catalog: (c: CatalogRef, skip = 0) =>
    cached(`cat:${c.transportUrl}:${c.type}:${c.id}:${skip}`, 15 * MIN, () =>
      invoke<MetaPreview[]>("catalog", {
        transportUrl: c.transportUrl,
        kind: c.type,
        id: c.id,
        skip,
      }),
    ),
  meta: (type: string, id: string) =>
    cached(`meta:${type}:${id}`, 30 * MIN, () => invoke<Meta>("meta", { kind: type, id })),
  streams: (type: string, id: string, onResult: (r: AddonResult<Stream[]>) => void) => {
    const channel = new Channel<AddonResult<Stream[]>>();
    channel.onmessage = onResult;
    return invoke<number>("streams", { kind: type, id, onResult: channel });
  },
  search: (query: string) =>
    invoke<{ catalog: CatalogRef; result: AddonResult<MetaPreview[]> }[]>("search", { query }),

  continueWatching: () => invoke<Progress[]>("continue_watching"),
  progress: (videoId: string) => invoke<Progress | null>("progress_get", { videoId }),
  saveProgress: (progress: Progress) => invoke<void>("progress_save", { progress }),
  library: () => invoke<LibraryItem[]>("library_list"),
  addToLibrary: (m: MetaPreview) =>
    invoke<void>("library_add", {
      metaId: m.id,
      metaType: m.type,
      name: m.name,
      poster: m.poster ?? null,
    }),
  removeFromLibrary: (metaId: string) => invoke<void>("library_remove", { metaId }),

  play: (stream: Stream, resumeAt?: number) =>
    invoke<PlaybackInfo>("play", { request: { stream, resumeAt: resumeAt ?? null } }),
  playerCommand: (...args: (string | number)[]) =>
    invoke<void>("player_command", { args: args.map(String) }),
  playerSet: (name: string, value: string | number | boolean) =>
    invoke<void>("player_set", {
      name,
      value: typeof value === "boolean" ? (value ? "yes" : "no") : String(value),
    }),
  playerStop: () => invoke<void>("player_stop"),
  torrentStats: () => invoke<Record<string, unknown> | null>("torrent_stats"),
};
