import { Channel, invoke as tauriInvoke } from "@tauri-apps/api/core";
import { listen as tauriListen, type EventCallback } from "@tauri-apps/api/event";
import { locale } from "./i18n/index.svelte";
import { isAndroid } from "./platform";
import type {
  Addon,
  AddonsAccess,
  Candidate,
  SyncInfo,
  HomePrefs,
  ImportPreview,
  ImportReport,
  PlayerPrefs,
  Profile,
  WatchedItem,
  AddonResult,
  CatalogRef,
  DiscoverCatalog,
  LibraryItem,
  Meta,
  MetaPreview,
  PlaybackInfo,
  Progress,
  Stream,
} from "./types";

/** True inside the desktop app; false when the UI is opened in a plain browser (dev preview). */
export const inTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

// In dev, a plain browser gets a Cinemeta-backed mock so screens can be reviewed without
// the desktop shell. `import.meta.env.DEV` keeps the mock out of production bundles.
const mock = !inTauri && import.meta.env.DEV ? import("./mock") : null;
if (mock && typeof location !== "undefined" && location.search.includes("seed")) {
  mock.then((m) => m.seedPreview());
}

function invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  if (mock) return mock.then((m) => m.mockInvoke(cmd, args) as Promise<T>);
  return tauriInvoke<T>(cmd, args as never);
}

/** Subscribes to a backend event; a no-op outside the desktop app. */
export function listen<T>(event: string, cb: EventCallback<T>): Promise<() => void> {
  if (!inTauri) return Promise.resolve(() => {});
  if (isAndroid && event === "player") {
    // Android's player plugin calls the page directly (no event bus round trip per tick).
    const w = window as unknown as { __tutioPlayer?: (payload: T) => void };
    const handler = (payload: T) => cb({ event, id: 0, payload });
    w.__tutioPlayer = handler;
    return Promise.resolve(() => {
      if (w.__tutioPlayer === handler) delete w.__tutioPlayer;
    });
  }
  return tauriListen<T>(event, cb);
}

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

  setAddonEnabled: (transportUrl: string, enabled: boolean) => {
    cache.clear();
    return invoke<void>("addon_set_enabled", { transportUrl, enabled });
  },
  reorderAddons: (transportUrls: string[]) => {
    cache.clear();
    return invoke<void>("addons_reorder", { transportUrls });
  },

  profiles: () => invoke<{ profiles: Profile[]; active: number }>("profiles_list"),
  createProfile: (name: string, color: string, avatar: string | null) =>
    invoke<Profile>("profile_create", { name, color, avatar }),
  updateProfile: (id: number, name: string, color: string, avatar: string | null) =>
    invoke<void>("profile_update", { id, name, color, avatar }),
  deleteProfile: (id: number) => invoke<void>("profile_delete", { id }),
  switchProfile: (id: number) => invoke<void>("profile_switch", { id }),

  watchedFor: (metaId: string) => invoke<string[]>("watched_for", { metaId }),
  setWatched: (items: WatchedItem[], seen: boolean) => invoke<void>("watched_set", { items, seen }),
  removeProgress: (metaId: string) => invoke<void>("progress_remove", { metaId }),

  setting: (key: string) => invoke<string | null>("setting_get", { key }),
  setSetting: (key: string, value: string) => invoke<void>("setting_set", { key, value }),
  /** The subtitle choice the active profile made in the player: `null` = off, `""` = on (no language known). */
  rememberSubtitles: (lang: string | null) => invoke<void>("subs_remember", { lang }),
  playerPrefs: async () => JSON.parse((await invoke<string | null>("setting_get", { key: "player" })) ?? "{}") as PlayerPrefs,
  savePlayerPrefs: (p: PlayerPrefs) => invoke<void>("setting_set", { key: "player", value: JSON.stringify(p) }),
  homePrefs: async () => JSON.parse((await invoke<string | null>("setting_get", { key: "home" })) ?? "{}") as HomePrefs,
  saveHomePrefs: (p: HomePrefs) => invoke<void>("setting_set", { key: "home", value: JSON.stringify(p) }),

  syncStatus: () => invoke<SyncInfo>("sync_status"),
  /** `null`: a code was emailed, finish with syncConfirmSignUp. Older servers sign in at once. */
  syncSignUp: (email: string, password: string) =>
    invoke<SyncInfo | null>("sync_sign_up", { email, password, locale: locale() }),
  syncConfirmSignUp: (email: string, code: string, password: string) =>
    invoke<SyncInfo>("sync_confirm_sign_up", { email, code, password, locale: locale() }),
  syncSignIn: (email: string, password: string) =>
    invoke<SyncInfo>("sync_sign_in", { email, password, locale: locale() }),
  syncRequestReset: (email: string) => invoke<void>("sync_request_reset", { email }),
  syncResetPassword: (email: string, code: string, password: string) =>
    invoke<SyncInfo>("sync_reset_password", { email, code, password, locale: locale() }),
  /** `defaultName`: the profile left on the device. Throws `sync_unsent` unless `force`. */
  syncSignOut: (defaultName: string, force = false) => invoke<void>("sync_sign_out", { defaultName, force }),
  syncNow: () => invoke<{ pulled: number; pushed: number }>("sync_now"),
  syncDeleteAccount: () => invoke<void>("sync_delete_account"),
  syncConfigure: (url: string, key: string) => invoke<SyncInfo>("sync_configure", { url, key }),
  appReady: (stage: string) => invoke<void>("app_ready", { stage }).catch(() => {}),
  /** A web page in the system browser (the app's WebView can't open new windows). */
  openLink: (url: string) => invoke<void>("open_link", { url }),
  updateCheck: () =>
    invoke<{ version: string; currentVersion: string; notes?: string | null } | null>("update_check"),
  updateInstall: () => invoke<void>("update_install"),

  importSources: () => invoke<{ nuvio: ImportPreview[] | null }>("import_sources"),
  importNuvio: (separate: boolean) => {
    cache.clear();
    return invoke<ImportReport>("import_nuvio", { separate });
  },
  importStremio: (login: { email?: string; password?: string; authKey?: string }) => {
    cache.clear();
    return invoke<ImportReport>("import_stremio", {
      email: login.email ?? null,
      password: login.password ?? null,
      authKey: login.authKey ?? null,
    });
  },
  exportBackup: () => invoke<string>("backup_export"),
  importBackup: (json: string) => {
    cache.clear();
    return invoke<ImportReport>("backup_import", { json });
  },

  board: () => invoke<CatalogRef[]>("board"),
  discoverCatalogs: () => invoke<DiscoverCatalog[]>("discover_catalogs"),
  catalog: (c: CatalogRef, skip = 0, genre?: string) =>
    cached(`cat:${c.transportUrl}:${c.type}:${c.id}:${skip}:${genre ?? ""}`, 15 * MIN, () =>
      invoke<MetaPreview[]>("catalog", {
        transportUrl: c.transportUrl,
        kind: c.type,
        id: c.id,
        skip,
        genre: genre || null,
      }),
    ),
  /** Forget cached catalogs and title pages (memory and disk). */
  clearCache: () => {
    cache.clear();
    return invoke<number>("cache_clear");
  },
  meta: (type: string, id: string) =>
    cached(`meta:${type}:${id}`, 30 * MIN, () => invoke<Meta>("meta", { kind: type, id })),
  streams: (type: string, id: string, onResult: (r: AddonResult<Stream[]>) => void) => {
    if (!inTauri) return invoke<number>("streams");
    const channel = new Channel<AddonResult<Stream[]>>();
    channel.onmessage = onResult;
    return invoke<number>("streams", { kind: type, id, onResult: channel });
  },
  /** Automatic mode: every addon's links for `id`, best first. */
  autoSources: (type: string, id: string, exclude: string[] = []) =>
    invoke<Candidate[]>("auto_sources", { kind: type, id, exclude }),
  sourceReport: (addonUrl: string, ok: boolean, ms = 0) =>
    invoke<void>("source_report", { addonUrl, ok, ms: Math.max(0, Math.round(ms)) }).catch(() => {}),
  clearSourceStats: () => invoke<void>("source_stats_clear"),
  addonsAccess: () => invoke<AddonsAccess>("addons_editable"),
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

  play: (stream: Stream, resumeAt?: number, kind?: string, videoId?: string) =>
    invoke<PlaybackInfo>("play", { request: { stream, resumeAt: resumeAt ?? null, kind: kind ?? null, videoId: videoId ?? null } }),
  playerCommand: (...args: (string | number)[]) =>
    invoke<void>("player_command", { args: args.map(String) }),
  playerSet: (name: string, value: string | number | boolean) =>
    invoke<void>("player_set", {
      name,
      value: typeof value === "boolean" ? (value ? "yes" : "no") : String(value),
    }),
  playerStop: () => invoke<void>("player_stop"),
  deviceInsets: () =>
    invoke<{ top: number; bottom: number; left?: number; right?: number }>("device_insets"),
  torrentStats: () => invoke<Record<string, unknown> | null>("torrent_stats"),
};
