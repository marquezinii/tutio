import { Channel, invoke as tauriInvoke } from "@tauri-apps/api/core";
import { listen as tauriListen, type EventCallback } from "@tauri-apps/api/event";
import { linkOpened } from "./accountPage";
import { locale } from "./i18n/index.svelte";
import { isAndroid } from "./platform";
import { askWorker, inWeb, webInvoke, webListen } from "./web.svelte";
import { forgetViewerStorage } from "./pageStorage";
import { cacheClear, cached, cacheExpire, listMs } from "./cache";
import { readHomePrefs, readPlayerPrefs } from "./saved";
import type { ArgsOf, CommandName, MediaPanel, NoticeTexts, NowPlaying, Playback, Played, RetOf, TrackerService } from "./commands";
import type {
  Binge,
  Chapter,
  HomePrefs,
  PlayerPrefs,
  PlayerProperty,
  SettingKey,
  SeenMark,
  AddonResult,
  CatalogRef,
  EpisodeRef,
  LibraryItem,
  LocalizeItem,
  MetaPreview,
  Mood,
  Progress,
  Stream,
  TasteMark,
  Candidate,
  PickedFor,
  Watched,
  Went,
  TooHeavy,
} from "./types";

/** True inside the desktop app; false when the UI is opened in a plain browser (dev preview). */
export const inTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

/** The web version (app.tutio.online): the backend is the core in a worker (lib/web.svelte.ts). */
export { inWeb };

// In dev, a plain browser gets a Cinemeta-backed mock so screens can be reviewed without
// the desktop shell. `import.meta.env.DEV` keeps the mock out of production bundles; the web
// version has a real backend of its own.
const mock = !inTauri && !inWeb && import.meta.env.DEV ? import("./mock") : null;
if (mock && typeof location !== "undefined" && location.search.includes("seed")) {
  mock.then((m) => m.seedPreview());
}

/** Calls a backend command; its name, arguments and result are checked against `Commands`. */
function invoke<K extends CommandName>(cmd: K, ...args: ArgsOf<K> extends void ? [] : [ArgsOf<K>]): Promise<RetOf<K>> {
  if (mock) return mock.then((m) => m.mockInvoke(cmd, ...args));
  if (inWeb) return webInvoke(cmd, args[0] as ArgsOf<K>);
  return tauriInvoke<RetOf<K>>(cmd, args[0] as never);
}

/** Subscribes to a backend event; outside the desktop app only the mock's player talks. */
export function listen<T>(event: string, cb: EventCallback<T>): Promise<() => void> {
  if (mock) return mock.then((m) => m.mockListen(event, cb as EventCallback<unknown>));
  if (inWeb) return webListen(event, cb);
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

const MIN = 60_000;

/** How long a trip to another app the page sent the person on (a link, a file picker) holds
 * quiet updates back. */
export const AWAY_MS = 10 * 60 * 1000;

function holdUpdates(ms: number) {
  void invoke("update_hold", { ms }).catch(() => {});
}

/** An add-on's sources; `onlyInApp`: how many more it sent that play only in the apps (a browser). */
type OnStreams = (r: AddonResult<Stream[]>, onlyInApp?: number) => void;

let streamsAsked = 0;
/**
 * The manual list in a browser: the worker sends each add-on's sources (only those this
 * browser plays) as a `streams` event under this request's own channel, like the apps' Channel.
 */
async function webStreams(kind: string, id: string, onResult: OnStreams): Promise<number> {
  const channel = `s${++streamsAsked}`;
  const off = await webListen<{ channel: string; result: AddonResult<Stream[]>; onlyInApp?: number }>("streams", (e) => {
    if (e.payload?.channel === channel) onResult(e.payload.result, e.payload.onlyInApp);
  });
  try {
    return (await askWorker("streams", { kind, id, channel })) as number;
  } finally {
    off();
  }
}

export const api = {
  addons: () => invoke("addons_list"),
  installAddon: (url: string) => invoke("addon_install", { url }).finally(cacheClear),
  removeAddon: (transportUrl: string) => invoke("addon_remove", { transportUrl }).finally(cacheClear),

  setAddonEnabled: (transportUrl: string, enabled: boolean) => invoke("addon_set_enabled", { transportUrl, enabled }).finally(cacheClear),
  reorderAddons: (transportUrls: string[]) => invoke("addons_reorder", { transportUrls }).finally(cacheClear),

  profiles: () => invoke("profiles_list"),
  createProfile: (name: string, color: string, avatar: string | null) =>
    invoke("profile_create", { name, color, avatar }),
  updateProfile: (id: number, name: string, color: string, avatar: string | null) =>
    invoke("profile_update", { id, name, color, avatar }),
  deleteProfile: (id: number) => invoke("profile_delete", { id }),
  switchProfile: (id: number, pin: string | null = null, grownUp = false) => invoke("profile_switch", { id, pin, grownUp }),
  kidsStatus: () => invoke("kids_status"),

  watchedFor: (metaId: string) => invoke("watched_for", { metaId }),
  setWatched: (items: SeenMark[], seen: boolean) => invoke("watched_set", { items, seen }),
  /** The ids of the films and whole series the profile has seen (lib/seenTitles.svelte.ts). */
  seenTitles: () => invoke("seen_titles"),
  removeProgress: (metaId: string) => invoke("progress_remove", { metaId }),

  setting: (key: SettingKey) => invoke("setting_get", { key }),
  setSetting: (key: SettingKey, value: string) => invoke("setting_set", { key, value }),
  /** The subtitle choice the active profile made in the player: `null` = off, `""` = on (no language known). */
  rememberSubtitles: (lang: string | null) => invoke("subs_remember", { lang }),
  /** The player's preferences: this device's and the active profile's in one object. The core
   * decides where each one lives (R-SET-6). */
  playerPrefs: async () => readPlayerPrefs(await invoke("player_prefs_get")),
  /** Saves only what changed; `null` puts one back to its default. */
  savePlayerPrefs: (changes: { [K in keyof PlayerPrefs]: PlayerPrefs[K] | null }) => invoke("player_prefs_set", { changes }),
  /** The language of whoever is using Tutio: it follows their profile to every device. */
  language: () => invoke("language_get"),
  setLanguage: (language: string) => invoke("language_set", { language }),
  homePrefs: async () => readHomePrefs(await invoke("setting_get", { key: "home" })),
  saveHomePrefs: (p: HomePrefs) => invoke("setting_set", { key: "home", value: JSON.stringify(p) }),

  syncStatus: () => invoke("sync_status"),
  // Settings › Connected services (Trakt, SIMKL), for the active profile.
  trackersStatus: () => invoke("trackers_status"),
  trackerConnect: (service: TrackerService) => invoke("tracker_connect", { service }),
  trackerPoll: (service: TrackerService) => invoke("tracker_poll", { service }),
  trackerCancel: (service: TrackerService) => invoke("tracker_cancel", { service }),
  trackerImport: (service: TrackerService) => invoke("tracker_import", { service }),
  trackerDisconnect: (service: TrackerService) => invoke("tracker_disconnect", { service }),
  /** `null`: a code was emailed, finish with syncConfirmSignUp. Older servers sign in at once. */
  syncSignUp: (email: string, password: string) =>
    invoke("sync_sign_up", { email, password, locale: locale() }),
  syncConfirmSignUp: (email: string, code: string, password: string) =>
    invoke("sync_confirm_sign_up", { email, code, password, locale: locale() }),
  syncSignIn: (email: string, password: string) =>
    invoke("sync_sign_in", { email, password, locale: locale() }),
  syncRequestReset: (email: string) => invoke("sync_request_reset", { email }),
  /** "Get a code by email instead" (R-SYNC-12): the same answer whether or not the address has an account. */
  syncRequestCode: (email: string) => invoke("sync_request_code", { email }),
  syncSignInCode: (email: string, code: string) => invoke("sync_sign_in_code", { email, code, locale: locale() }),
  syncResetPassword: (email: string, code: string, password: string) =>
    invoke("sync_reset_password", { email, code, password, locale: locale() }),
  /** `defaultName`: the profile left on the device. Throws `sync_unsent` unless `force`. `keep`: the
   * account was deleted, so what is here stays (R-SYNC-6). True when it did. */
  syncSignOut: (defaultName: string, { force = false, keep = false } = {}) =>
    invoke("sync_sign_out", { defaultName, force, keep }).then((kept) => {
      if (!kept) {
        forgetViewerStorage();
        cacheClear();
      }
      return kept;
    }),
  syncNow: () => invoke("sync_now"),
  syncConfigure: (url: string, key: string) => invoke("sync_configure", { url, key }),
  appReady: (stage: string) => invoke("app_ready", { stage }).catch(() => {}),
  /** Why the app couldn't start (Android), else null. */
  startError: () => invoke("start_error").catch(() => null),
  /** A web page in the system browser (the app's WebView can't open new windows). The person
   * is sent away on purpose: Android doesn't swap in an update while they're there. */
  openLink: (url: string) => {
    holdUpdates(AWAY_MS);
    linkOpened(url);
    return invoke("open_link", { url });
  },
  updateStatus: () => invoke("update_status"),
  updateCheck: () => invoke("update_check"),
  updateApply: () => invoke("update_apply"),
  updateNotice: (texts: NoticeTexts) => invoke("update_notice", { texts }),
  /** No quiet install (Android) for `ms`: the page sends the person to another app and wants
   * to find them where they were. 0 lets go. */
  holdUpdates,

  importOrigins: () => invoke("import_origins"),
  importNuvio: (separate: boolean) => invoke("import_nuvio", { separate }).finally(cacheClear),
  importStremio: (login: { email?: string; password?: string; authKey?: string }) => {
    return invoke("import_stremio", {
      email: login.email ?? null,
      password: login.password ?? null,
      authKey: login.authKey ?? null,
    }).finally(cacheClear);
  },
  /** Older Android asks where to keep the file, on a screen of the system's. */
  exportBackup: () => {
    holdUpdates(AWAY_MS);
    return invoke("backup_export");
  },
  importBackup: (json: string) => invoke("backup_import", { json }).finally(cacheClear),

  board: () => invoke("board"),
  discoverCatalogs: () => invoke("discover_catalogs"),
  /** Kept here only long enough for one screen's requests to share an answer. The database keeps
   * the lists: its last copy comes at once, maybe old, and the fresh one is there by the next look. */
  catalog: (c: CatalogRef, genre?: string) =>
    cached(JSON.stringify(["cat", c.transportUrl, c.type, c.id, genre ?? ""]), listMs(2 * MIN), () =>
      invoke("catalog", {
        transportUrl: c.transportUrl,
        kind: c.type,
        id: c.id,
        skip: 0,
        genre: genre || null,
      }),
    ),
  /** One page of a catalog for Discover (not cached here: each page is asked once). */
  catalogPage: (c: CatalogRef, skip = 0, genre?: string) =>
    invoke("catalog_page", { transportUrl: c.transportUrl, kind: c.type, id: c.id, skip, genre: genre || null }),
  /** Forget cached catalogs and title pages (memory and disk). */
  clearCache: () => invoke("cache_clear").finally(cacheClear),
  meta: (type: string, id: string) =>
    cached(JSON.stringify(["meta", type, id]), 3 * MIN, () => invoke("meta", { kind: type, id })),
  streams: (type: string, id: string, onResult: OnStreams) => {
    if (inWeb) return webStreams(type, id, onResult);
    if (!inTauri) return Promise.resolve(0);
    const channel = new Channel<AddonResult<Stream[]>>();
    channel.onmessage = (r) => onResult(r);
    return invoke("streams", { kind: type, id, onResult: channel });
  },
  /** The followed series' episodes of the last week and the next month (lib/calendar.ts). With
   * `retry` (the person asked again), series that couldn't be loaded a moment ago too. */
  calendar: (retry = false) => invoke("calendar", { retry }),
  /**
   * Automatic mode: every addon's links for `id`, best first, without the ones in `exclude`
   * (already tried). `binge`: the link the previous episode played from. `minutes`: how long the
   * title lasts, when its page said. `beside`: the source playing meanwhile, when this only finds
   * who could take over from it (`player/failover.ts`). `tooHeavy`: what this device didn't keep up
   * with, so that only lighter ones come.
   */
  autoSources: (type: string, id: string, exclude: string[] = [], binge: Binge | null = null, minutes: number | null = null, beside: Stream | null = null, ahead = false, tooHeavy: TooHeavy | null = null) =>
    invoke("auto_sources", { kind: type, id, exclude, binge, minutes, beside, ahead, tooHeavy }),
  /** Whether anything answers out there; a check that can't be made says yes (nobody waits on it). */
  addonsAnswer: () => invoke("addons_answer").catch(() => true),
  /** Gather `id`'s links ahead of time (the title whose page is open, or the next episode during
   * the credits): a play meanwhile joins in. */
  prefetchSources: (type: string, id: string) =>
    invoke("prefetch_sources", { kind: type, id }).catch(() => 0),
  /**
   * How an attempt went, so automatic mode learns (`tutio_core::autopick::learn`). `ms`: time to
   * picture, when it played. `pickedFor`: the title, when the person picked this source by hand.
   */
  sourceReport: (source: Candidate, went: Went, ms = 0, pickedFor: PickedFor | null = null) =>
    invoke("source_report", { source, went, ms: Math.max(0, Math.round(ms)), pickedFor }).catch(() => {}),
  /** How a source that played went on until it was left (`player/run.ts`). */
  sourceRan: (source: Candidate, watched: Watched) => invoke("source_ran", { source, watched }).catch(() => {}),
  clearSourceStats: () => invoke("source_stats_clear"),
  /** How each add-on that gives sources has been doing on this device (R-ADD-12). */
  sourcesHealth: () => invoke("sources_health", { utcOffset: -new Date().getTimezoneOffset() }),
  addonsAccess: () => invoke("addons_editable"),
  search: (query: string) =>
    invoke("search", { query }),
  /** Official titles and art in `locale` for these titles (TMDB), in order; null = ask later. */
  localize: (items: LocalizeItem[], locale: string) => invoke("localize", { items, locale }),
  localizeAvailable: () => invoke("localize_available"),
  trailers: (item: LocalizeItem, locale: string) => invoke("trailers", { item, locale }),
  /** Who is in `title`, or in one episode of it (TMDB): null when there is nobody to show. */
  titleCast: (title: LocalizeItem, episode: EpisodeRef | null = null) => invoke("title_cast", { title, episode }),
  /**
   * `name`'s page as credited on `title` (TMDB): null when it can't be had now. `personId`:
   * TMDB's id for them, when the cast gave it.
   */
  person: (name: string, title: LocalizeItem, locale: string, personId: number | null = null) =>
    invoke("person", { name, personId, title, locale }),
  /** The saga a film is part of, named in `locale` (TMDB): null when there is none to show. */
  saga: (title: LocalizeItem, locale: string) => invoke("saga", { title, locale }),
  /** The "For you" page: from this device at once, or (`refresh`) asking for new titles. */
  forYou: (refresh: boolean) => invoke("for_you", { refresh }),
  /** Tonight's answers, up to `minutes` and in a `mood` (null: any), in the same two steps. */
  tonight: (minutes: number | null, mood: Mood | null, evening: number, refresh: boolean) =>
    invoke("tonight", { minutes, mood, evening, refresh }),
  tasteStarters: () => invoke("taste_starters"),
  tasteMarks: () => invoke("taste_marks"),
  tasteMark: (m: MetaPreview, opinion: TasteMark["opinion"]) =>
    invoke("taste_mark", {
      mark: { metaId: m.id, metaType: m.type, name: m.name, poster: m.poster ?? null, opinion, markedAt: 0 },
    }),
  tasteUnmark: (metaId: string) => invoke("taste_unmark", { metaId }),

  watchHistory: () => invoke("watch_history"),
  forgetTitle: (uid: string, metaId: string) => invoke("forget_title", { uid, metaId }).then(cacheExpire),
  importWatchlist: (uid: string, items: LibraryItem[]) => invoke("import_watchlist", { uid, items }).finally(cacheExpire),
  continueWatching: () => invoke("continue_watching"),
  progress: (videoId: string) => invoke("progress_get", { videoId }),
  /** `profile`: the uid of whoever is watching, for a save that may come after a switch. */
  saveProgress: (progress: Progress, playback: Playback | null = null, profile: string | null = null, played: Played | null = null, unmoved: boolean | null = null) =>
    invoke("progress_save", { progress, playback, profile, played, unmoved }),
  /** Time watched with no place to save (a live channel). `profile` as in `saveProgress`. */
  addViewing: (m: MetaPreview, played: Played, profile: string | null = null) =>
    invoke("viewing_add", { title: { metaId: m.id, metaType: m.type, name: m.name }, played, profile }),
  /** The time the profile in use has watched (R-LIB-14): whether it is kept, and there is any. */
  viewingStatus: () => invoke("viewing_status"),
  setViewing: (on: boolean) => invoke("viewing_set", { on }),
  eraseViewing: () => invoke("viewing_erase"),
  library: () => invoke("library_list"),
  addToLibrary: (m: MetaPreview) =>
    invoke("library_add", {
      metaId: m.id,
      metaType: m.type,
      name: m.name,
      poster: m.poster ?? null,
    }),
  removeFromLibrary: (metaId: string) => invoke("library_remove", { metaId }),
  /** The profile's own lists (R-LIB-8). */
  lists: () => invoke("lists_list"),
  createList: (name: string) => invoke("list_create", { name }),
  renameList: (uid: string, name: string) => invoke("list_rename", { uid, name }),
  deleteList: (uid: string) => invoke("list_delete", { uid }),
  listItems: (uid: string) => invoke("list_items", { uid }),
  listsWith: (metaId: string) => invoke("lists_with", { metaId }),
  addToList: (uid: string, m: MetaPreview) =>
    invoke("list_add", { uid, metaId: m.id, metaType: m.type, name: m.name, poster: m.poster ?? null }),
  removeFromList: (uid: string, metaId: string) => invoke("list_remove", { uid, metaId }),

  play: (stream: Stream, resumeAt?: number, kind?: string, videoId?: string) =>
    invoke("play", { request: { stream, resumeAt: resumeAt ?? null, kind: kind ?? null, videoId: videoId ?? null } }),
  /** Predictive Preloading: opens the next episode's source behind the one playing, for its `play` to
   * start at once; with no source, lets go of the one opened. `beside`: the source playing, while it
   * still needs its server. False: it has to wait. */
  preload: (stream: Stream | null, videoId: string, beside: Stream | null) => invoke("preload", { stream, videoId, beside }),
  playerCommand: (...args: (string | number)[]) =>
    invoke("player_command", { args: args.map(String) }),
  playerSet: (name: PlayerProperty, value: string | number | boolean) =>
    invoke("player_set", {
      name,
      value: typeof value === "boolean" ? (value ? "yes" : "no") : String(value),
    }),
  playerStop: () => invoke("player_stop"),
  /** What the technical panel shows of the film, now. */
  playerStats: () => invoke("player_stats"),
  deviceInsets: () =>
    invoke("device_insets"),
  /** Desktop: whether this build can show "Watching" on Discord (an app ID is built in). */
  discordAvailable: () => invoke("discord_available"),
  /** Windows app: this computer's screens, the one Tutio is on first. */
  screens: () => invoke("screens"),
  /** Desktop: what plays now (`null`: nothing). The backend decides whether Discord hears it. */
  discordPresence: (now: NowPlaying | null) => invoke("discord_presence", { now }),
  /** Windows app: whether the "Install" buttons of add-on pages (stremio:// links) open Tutio. */
  addonLinksOn: () => invoke("addon_links_on"),
  setAddonLinks: (on: boolean) => invoke("addon_links_set", { on }),
  /** Windows app: the address such a link asked to install, once. Refused under the family lock. */
  takeAddonLink: () => invoke("addon_link_take"),
  mediaControls: (now: MediaPanel | null) => invoke("media_controls", { now }),
  torrentStats: () => invoke("torrent_stats"),
  torrentRest: () => invoke("torrent_rest"),
  torrentResume: () => invoke("torrent_resume"),
  /** "Skip intro / recap / credits": the file's chapters and the community's times (AniSkip, IntroDB). */
  skipSegments: (kind: string, videoId: string, chapters: Chapter[], duration: number) =>
    invoke("skip_segments", { kind, videoId, chapters, duration }),
};
