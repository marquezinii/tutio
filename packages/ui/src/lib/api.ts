import { Channel, invoke as tauriInvoke } from "@tauri-apps/api/core";
import { listen as tauriListen, type EventCallback } from "@tauri-apps/api/event";
import { locale } from "./i18n/index.svelte";
import { isAndroid } from "./platform";
import type { ArgsOf, CommandName, RetOf } from "./commands";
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

/** Calls a backend command; its name, arguments and result are checked against `Commands`. */
function invoke<K extends CommandName>(cmd: K, ...args: ArgsOf<K> extends void ? [] : [ArgsOf<K>]): Promise<RetOf<K>> {
  if (mock) return mock.then((m) => m.mockInvoke(cmd, ...args));
  return tauriInvoke<RetOf<K>>(cmd, args[0] as never);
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
  addons: () => invoke("addons_list"),
  installAddon: (url: string) => {
    cache.clear();
    return invoke("addon_install", { url });
  },
  removeAddon: (transportUrl: string) => {
    cache.clear();
    return invoke("addon_remove", { transportUrl });
  },

  setAddonEnabled: (transportUrl: string, enabled: boolean) => {
    cache.clear();
    return invoke("addon_set_enabled", { transportUrl, enabled });
  },
  reorderAddons: (transportUrls: string[]) => {
    cache.clear();
    return invoke("addons_reorder", { transportUrls });
  },

  profiles: () => invoke("profiles_list"),
  createProfile: (name: string, color: string, avatar: string | null) =>
    invoke("profile_create", { name, color, avatar }),
  updateProfile: (id: number, name: string, color: string, avatar: string | null) =>
    invoke("profile_update", { id, name, color, avatar }),
  deleteProfile: (id: number) => invoke("profile_delete", { id }),
  switchProfile: (id: number) => invoke("profile_switch", { id }),

  watchedFor: (metaId: string) => invoke("watched_for", { metaId }),
  setWatched: (items: WatchedItem[], seen: boolean) => invoke("watched_set", { items, seen }),
  removeProgress: (metaId: string) => invoke("progress_remove", { metaId }),

  setting: (key: string) => invoke("setting_get", { key }),
  setSetting: (key: string, value: string) => invoke("setting_set", { key, value }),
  /** The subtitle choice the active profile made in the player: `null` = off, `""` = on (no language known). */
  rememberSubtitles: (lang: string | null) => invoke("subs_remember", { lang }),
  playerPrefs: async () => JSON.parse((await invoke("setting_get", { key: "player" })) ?? "{}") as PlayerPrefs,
  savePlayerPrefs: (p: PlayerPrefs) => invoke("setting_set", { key: "player", value: JSON.stringify(p) }),
  homePrefs: async () => JSON.parse((await invoke("setting_get", { key: "home" })) ?? "{}") as HomePrefs,
  saveHomePrefs: (p: HomePrefs) => invoke("setting_set", { key: "home", value: JSON.stringify(p) }),

  syncStatus: () => invoke("sync_status"),
  /** `null`: a code was emailed, finish with syncConfirmSignUp. Older servers sign in at once. */
  syncSignUp: (email: string, password: string) =>
    invoke("sync_sign_up", { email, password, locale: locale() }),
  syncConfirmSignUp: (email: string, code: string, password: string) =>
    invoke("sync_confirm_sign_up", { email, code, password, locale: locale() }),
  syncSignIn: (email: string, password: string) =>
    invoke("sync_sign_in", { email, password, locale: locale() }),
  syncRequestReset: (email: string) => invoke("sync_request_reset", { email }),
  syncResetPassword: (email: string, code: string, password: string) =>
    invoke("sync_reset_password", { email, code, password, locale: locale() }),
  /** `defaultName`: the profile left on the device. Throws `sync_unsent` unless `force`. */
  syncSignOut: (defaultName: string, force = false) => invoke("sync_sign_out", { defaultName, force }),
  syncNow: () => invoke("sync_now"),
  syncDeleteAccount: () => invoke("sync_delete_account"),
  syncConfigure: (url: string, key: string) => invoke("sync_configure", { url, key }),
  appReady: (stage: string) => invoke("app_ready", { stage }).catch(() => {}),
  /** A web page in the system browser (the app's WebView can't open new windows). */
  openLink: (url: string) => invoke("open_link", { url }),
  updateCheck: () =>
    invoke("update_check"),
  updateInstall: () => invoke("update_install"),

  importSources: () => invoke("import_sources"),
  importNuvio: (separate: boolean) => {
    cache.clear();
    return invoke("import_nuvio", { separate });
  },
  importStremio: (login: { email?: string; password?: string; authKey?: string }) => {
    cache.clear();
    return invoke("import_stremio", {
      email: login.email ?? null,
      password: login.password ?? null,
      authKey: login.authKey ?? null,
    });
  },
  exportBackup: () => invoke("backup_export"),
  importBackup: (json: string) => {
    cache.clear();
    return invoke("backup_import", { json });
  },

  board: () => invoke("board"),
  discoverCatalogs: () => invoke("discover_catalogs"),
  catalog: (c: CatalogRef, skip = 0, genre?: string) =>
    cached(`cat:${c.transportUrl}:${c.type}:${c.id}:${skip}:${genre ?? ""}`, 15 * MIN, () =>
      invoke("catalog", {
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
    return invoke("cache_clear");
  },
  meta: (type: string, id: string) =>
    cached(`meta:${type}:${id}`, 30 * MIN, () => invoke("meta", { kind: type, id })),
  streams: (type: string, id: string, onResult: (r: AddonResult<Stream[]>) => void) => {
    if (!inTauri) return Promise.resolve(0);
    const channel = new Channel<AddonResult<Stream[]>>();
    channel.onmessage = onResult;
    return invoke("streams", { kind: type, id, onResult: channel });
  },
  /** Automatic mode: every addon's links for `id`, best first. */
  autoSources: (type: string, id: string, exclude: string[] = []) =>
    invoke("auto_sources", { kind: type, id, exclude }),
  sourceReport: (addonUrl: string, ok: boolean, ms = 0) =>
    invoke("source_report", { addonUrl, ok, ms: Math.max(0, Math.round(ms)) }).catch(() => {}),
  clearSourceStats: () => invoke("source_stats_clear"),
  addonsAccess: () => invoke("addons_editable"),
  search: (query: string) =>
    invoke("search", { query }),

  continueWatching: () => invoke("continue_watching"),
  progress: (videoId: string) => invoke("progress_get", { videoId }),
  saveProgress: (progress: Progress) => invoke("progress_save", { progress }),
  library: () => invoke("library_list"),
  addToLibrary: (m: MetaPreview) =>
    invoke("library_add", {
      metaId: m.id,
      metaType: m.type,
      name: m.name,
      poster: m.poster ?? null,
    }),
  removeFromLibrary: (metaId: string) => invoke("library_remove", { metaId }),

  play: (stream: Stream, resumeAt?: number, kind?: string, videoId?: string) =>
    invoke("play", { request: { stream, resumeAt: resumeAt ?? null, kind: kind ?? null, videoId: videoId ?? null } }),
  playerCommand: (...args: (string | number)[]) =>
    invoke("player_command", { args: args.map(String) }),
  playerSet: (name: string, value: string | number | boolean) =>
    invoke("player_set", {
      name,
      value: typeof value === "boolean" ? (value ? "yes" : "no") : String(value),
    }),
  playerStop: () => invoke("player_stop"),
  deviceInsets: () =>
    invoke("device_insets"),
  torrentStats: () => invoke("torrent_stats"),
};
