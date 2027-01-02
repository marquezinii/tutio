// Every command the backend registers (crates/tutio-shell/src/lib.rs plus each app's own),
// with its arguments and what it returns. `invoke` in api.ts and the browser mock are typed
// from this map. commands.test.ts checks the list against the Rust registrations, and
// commands.contract.ts every argument and answer against the Rust types: a field changed on one
// side only fails `pnpm check`. The browser's worker (crates/tutio-web) answers with types of its
// own: scripts/command-types.test.mjs keeps them the shape of these.
import type { Channel } from "@tauri-apps/api/core";
import type {
  Addon,
  AddonHealth,
  AddonResult,
  AddonsAccess,
  Binge,
  Calendar,
  Candidate,
  CatalogPage,
  CatalogRef,
  CustomList,
  DiscoverCatalog,
  EpisodeRef,
  ImportPreview,
  ImportReport,
  KidsStatus,
  LibraryItem,
  LocalizeItem,
  Localized,
  Meta,
  MetaPreview,
  Mood,
  ForYou,
  Person,
  PlaybackInfo,
  Chapter,
  SkipSegment,
  Profile,
  Progress,
  Saga,
  ScreenInfo,
  SeenMark,
  Stream,
  SyncInfo,
  TasteMark,
  TitleCast,
  Tonight,
  Trailers,
  PickedFor,
  Watched,
  Went,
  TooHeavy,
} from "./types";

/** What the player is doing when it saves a position, for Trakt and SIMKL. */
export type Playback = "playing" | "paused" | "stopped";

/** What was watched since the last save, for the viewing log (crates/tutio-core/src/viewing.rs). */
export interface Played {
  /** Seconds the person spent: without pauses or stalls, and half the film's at 2x. */
  secs: number;
  /** Minutes this device's clock is ahead of UTC, for the person's own day. */
  utcOffset: number;
}

/** The viewing log of the profile in use, as Settings shows it. */
export interface ViewingStatus {
  on: boolean;
  empty: boolean;
  /** This device is in an account, which keeps a copy. */
  account: boolean;
}

export type TrackerService = "trakt" | "simkl";

/** A connected service as Settings shows it (crates/tutio-shell/src/commands/trackers.rs). */
export interface TrackerInfo {
  service: TrackerService;
  connected: boolean;
  /** "Connected as …". */
  user: string | null;
  /** The service refused the connection: connect again. */
  needsReconnect: boolean;
  /** Unix seconds of the last import of its history. */
  importedAt: number | null;
  /** Older items that import left on the service, to keep the account under its sync caps. */
  leftOut: number;
  /** A code already shown that still works: it goes on waiting to be typed. */
  connecting: ConnectCode | null;
}

/** The code to type on the service's site while connecting. */
export interface ConnectCode {
  userCode: string;
  verificationUrl: string;
  /** Seconds between polls. */
  interval: number;
  /** Seconds before the code stops working. */
  expiresIn: number;
}

/** Where a connection attempt stands. */
type Connecting = "pending" | "slowDown" | "connected" | "expired" | "denied";

/** A command that takes no arguments. */
type None = void;
type Cmd<A, R> = { args: A; ret: R };

/** Where the silent updater stands (crates/tutio-shell/src/update.rs). */
export interface UpdateStatus {
  /** This app can update itself. */
  supported: boolean;
  busy: "checking" | "downloading" | null;
  /** Download progress in percent, when the size is known. */
  progress: number | null;
  /** Version downloaded, verified and waiting for its moment to install. */
  ready: string | null;
  /** The last look found nothing newer. */
  upToDate: boolean;
  /** Error code of the last look, if it failed. */
  error: string | null;
  /** Android: what keeps `ready` from installing by itself. `permission`: no install
   * permission; `autoblocker`: no install permission, and Samsung's Auto Blocker is likely why;
   * `confirm`: Android wants a tap to confirm; `retry`: the install failed and can be tried
   * again; `space`: not enough room; `restricted`: a device policy
   * (parental controls, a work profile) forbids installing apps; `incompatible`: this copy was
   * signed by another key; `device`: this phone can't take the build; `unverified`: Android's
   * developer verification blocked it. */
  blocked:
    | "permission"
    | "autoblocker"
    | "restricted"
    | "confirm"
    | "retry"
    | "space"
    | "incompatible"
    | "device"
    | "unverified"
    | null;
  /** Unix seconds of the last finished look. */
  checkedAt: number | null;
}

/** The update notification's words, in the app's language (Android posts it by itself). */
export interface NoticeTexts {
  channel: string;
  title: string;
  install: string;
  allow: string;
  updated: string;
  open: string;
}

interface UpdateNotice {
  /** Tutio was just opened from the update notification: install now. */
  requested: boolean;
  /** Unix ms the ready update has waited for the person (Android), if it does ... */
  waitingSince: number | null;
  /** ... and which version that is (a newer one staged since starts its own count). */
  waitingVersion?: string | null;
}

export interface SearchRow {
  catalog: CatalogRef;
  result: AddonResult<MetaPreview[]>;
}

/** A search (crates/tutio-core/src/search.rs), in the order to show it. */
export interface SearchResults {
  /** The title that stands out: none, one, or a film and a series that answer equally well. */
  top: MetaPreview[];
  /** One per catalog asked, the most relevant first (also the ones that failed or found nothing). */
  rows: SearchRow[];
}

interface Insets {
  top: number;
  bottom: number;
  left: number;
  right: number;
}

/** How the torrent being played is doing (crates/tutio-stream/src/lib.rs). */
export interface LiveStats {
  /** Peers connected now. */
  peers: number;
  /** The download speed, as text. */
  speed: string;
  /** All that was asked of it is here: it takes no more of the connection. */
  done: boolean;
}

/** One thing the player says of the film, by mpv's name for it (apps/desktop/src-tauri/src/stats.rs). */
export interface PlayerStat {
  name: string;
  value: string;
}

export type Commands = {
  addons_list: Cmd<None, Addon[]>;
  addon_install: Cmd<{ url: string }, Addon>;
  addon_remove: Cmd<{ transportUrl: string }, void>;
  addon_set_enabled: Cmd<{ transportUrl: string; enabled: boolean }, void>;
  addons_reorder: Cmd<{ transportUrls: string[] }, void>;
  addons_editable: Cmd<None, AddonsAccess>;
  board: Cmd<None, CatalogRef[]>;
  discover_catalogs: Cmd<None, DiscoverCatalog[]>;
  cache_clear: Cmd<None, number>;
  catalog: Cmd<
    { transportUrl: string; kind: string; id: string; skip: number | null; genre: string | null },
    MetaPreview[]
  >;
  catalog_page: Cmd<
    { transportUrl: string; kind: string; id: string; skip: number | null; genre: string | null },
    CatalogPage
  >;
  meta: Cmd<{ kind: string; id: string }, Meta>;
  open_link: Cmd<{ url: string }, void>;
  app_ready: Cmd<{ stage: string }, void>;
  start_error: Cmd<None, string | null>;
  auto_sources: Cmd<{ kind: string; id: string; exclude: string[] | null; binge: Binge | null; minutes: number | null; beside: Stream | null; ahead: boolean; tooHeavy: TooHeavy | null }, Candidate[]>;
  addons_answer: Cmd<None, boolean>;
  prefetch_sources: Cmd<{ kind: string; id: string }, number>;
  source_report: Cmd<{ source: Candidate; went: Went; ms: number; pickedFor: PickedFor | null }, void>;
  source_ran: Cmd<{ source: Candidate; watched: Watched }, void>;
  source_stats_clear: Cmd<None, void>;
  sources_health: Cmd<{ utcOffset: number }, AddonHealth[]>;
  streams: Cmd<{ kind: string; id: string; onResult: Channel<AddonResult<Stream[]>> }, number>;
  calendar: Cmd<{ retry: boolean }, Calendar>;
  search: Cmd<{ query: string }, SearchResults>;
  localize: Cmd<{ items: LocalizeItem[]; locale: string }, (Localized | null)[]>;
  localize_available: Cmd<None, boolean>;
  trailers: Cmd<{ item: LocalizeItem; locale: string }, Trailers | null>;
  title_cast: Cmd<{ title: LocalizeItem; episode: EpisodeRef | null }, TitleCast | null>;
  person: Cmd<{ name: string; personId: number | null; title: LocalizeItem; locale: string }, Person | null>;
  saga: Cmd<{ title: LocalizeItem; locale: string }, Saga | null>;
  for_you: Cmd<{ refresh: boolean }, ForYou>;
  tonight: Cmd<{ minutes: number | null; mood: Mood | null; evening: number; refresh: boolean }, Tonight>;
  taste_starters: Cmd<None, MetaPreview[]>;
  taste_marks: Cmd<None, TasteMark[]>;
  taste_mark: Cmd<{ mark: TasteMark }, void>;
  taste_unmark: Cmd<{ metaId: string }, void>;
  profiles_list: Cmd<None, { profiles: Profile[]; active: number }>;
  profile_create: Cmd<{ name: string; color: string; avatar: string | null }, Profile>;
  profile_update: Cmd<{ id: number; name: string; color: string; avatar: string | null }, void>;
  profile_delete: Cmd<{ id: number }, void>;
  profile_switch: Cmd<{ id: number; pin: string | null; grownUp: boolean }, void>;
  kids_status: Cmd<None, KidsStatus>;
  watch_history: Cmd<None, LibraryItem[]>;
  forget_title: Cmd<{ uid: string; metaId: string }, void>;
  import_watchlist: Cmd<{ uid: string; items: LibraryItem[] }, number>;
  continue_watching: Cmd<None, Progress[]>;
  progress_get: Cmd<{ videoId: string }, Progress | null>;
  /** `unmoved`: the film is where it was last saved. The row stays as it is; the connected services
   * hear what that changes for them (the apps only: a browser has none, and doesn't ask). */
  progress_save: Cmd<{ progress: Progress; playback?: Playback | null; profile?: string | null; played?: Played | null; unmoved?: boolean | null }, void>;
  progress_remove: Cmd<{ metaId: string }, void>;
  viewing_add: Cmd<{ title: { metaId: string; metaType: string; name: string }; played: Played; profile?: string | null }, void>;
  viewing_status: Cmd<None, ViewingStatus>;
  viewing_set: Cmd<{ on: boolean }, void>;
  viewing_erase: Cmd<None, void>;
  library_list: Cmd<None, LibraryItem[]>;
  library_add: Cmd<{ metaId: string; metaType: string; name: string; poster: string | null }, void>;
  library_remove: Cmd<{ metaId: string }, void>;
  lists_list: Cmd<None, CustomList[]>;
  list_create: Cmd<{ name: string }, CustomList>;
  list_rename: Cmd<{ uid: string; name: string }, void>;
  list_delete: Cmd<{ uid: string }, void>;
  list_items: Cmd<{ uid: string }, LibraryItem[]>;
  lists_with: Cmd<{ metaId: string }, string[]>;
  list_add: Cmd<{ uid: string; metaId: string; metaType: string; name: string; poster: string | null }, void>;
  list_remove: Cmd<{ uid: string; metaId: string }, void>;
  watched_for: Cmd<{ metaId: string }, string[]>;
  watched_set: Cmd<{ items: SeenMark[]; seen: boolean }, void>;
  seen_titles: Cmd<None, string[]>;
  setting_get: Cmd<{ key: string }, string | null>;
  setting_set: Cmd<{ key: string; value: string }, void>;
  screens: Cmd<None, ScreenInfo[]>;
  player_prefs_get: Cmd<None, unknown>;
  player_prefs_set: Cmd<{ changes: unknown }, void>;
  language_get: Cmd<None, string | null>;
  language_set: Cmd<{ language: string }, void>;
  import_origins: Cmd<None, { nuvio: ImportPreview[] | null }>;
  import_nuvio: Cmd<{ separate: boolean }, ImportReport>;
  import_stremio: Cmd<{ email: string | null; password: string | null; authKey: string | null }, ImportReport>;
  backup_export: Cmd<None, string>;
  backup_import: Cmd<{ json: string }, ImportReport>;
  subs_remember: Cmd<{ lang: string | null }, void>;
  play: Cmd<
    { request: { stream: Stream; resumeAt: number | null; kind: string | null; videoId: string | null } },
    PlaybackInfo
  >;
  player_command: Cmd<{ args: string[] }, void>;
  player_set: Cmd<{ name: string; value: string }, void>;
  player_stop: Cmd<None, void>;
  /** Not on Android. */
  player_stats: Cmd<None, PlayerStat[]>;
  preload: Cmd<{ stream: Stream | null; videoId: string; beside: Stream | null }, boolean>;
  /** `null`: no torrent plays, or it isn't live yet (before its metadata arrives). */
  torrent_stats: Cmd<None, LiveStats | null>;
  torrent_rest: Cmd<None, void>;
  torrent_resume: Cmd<None, void>;
  skip_segments: Cmd<{ kind: string; videoId: string; chapters: Chapter[]; duration: number }, SkipSegment[]>;
  sync_status: Cmd<None, SyncInfo>;
  sync_sign_up: Cmd<{ email: string; password: string; locale: string | null }, SyncInfo | null>;
  sync_confirm_sign_up: Cmd<{ email: string; code: string; password: string; locale: string | null }, SyncInfo>;
  sync_sign_in: Cmd<{ email: string; password: string; locale: string | null }, SyncInfo>;
  sync_request_code: Cmd<{ email: string }, void>;
  sync_sign_in_code: Cmd<{ email: string; code: string; locale: string | null }, SyncInfo>;
  sync_request_reset: Cmd<{ email: string }, void>;
  sync_reset_password: Cmd<{ email: string; code: string; password: string; locale: string | null }, SyncInfo>;
  sync_now: Cmd<None, { pulled: number; pushed: number }>;
  sync_sign_out: Cmd<{ defaultName: string | null; force: boolean | null; keep: boolean | null }, boolean>;
  sync_configure: Cmd<{ url: string; key: string }, SyncInfo>;
  trackers_status: Cmd<None, TrackerInfo[]>;
  tracker_connect: Cmd<{ service: TrackerService }, ConnectCode>;
  tracker_poll: Cmd<{ service: TrackerService }, Connecting>;
  tracker_cancel: Cmd<{ service: TrackerService }, void>;
  tracker_import: Cmd<{ service: TrackerService }, { watched: number; progress: number; leftOut: number }>;
  tracker_disconnect: Cmd<{ service: TrackerService }, void>;
  update_status: Cmd<None, UpdateStatus>;
  update_check: Cmd<None, UpdateStatus>;
  update_apply: Cmd<None, void>;
  update_hold: Cmd<{ ms: number }, void>;
  update_notice: Cmd<{ texts: NoticeTexts }, UpdateNotice>;
  // The apps' own commands (apps/*/src-tauri/src/lib.rs).
  device_insets: Cmd<None, Insets>;
  discord_available: Cmd<None, boolean>;
  discord_presence: Cmd<{ now: NowPlaying | null }, void>;
  addon_links_on: Cmd<None, boolean>;
  addon_links_set: Cmd<{ on: boolean }, void>;
  addon_link_take: Cmd<None, string | null>;
  media_controls: Cmd<{ now: MediaPanel | null }, void>;
};

/** What the player tells the desktop's Discord "Watching" (`tutio_core::presence::NowPlaying`). */
export interface NowPlaying {
  title: string;
  season: number | null;
  episode: number | null;
  episodeTitle: string | null;
  poster: string | null;
  positionSecs: number;
  durationSecs: number | null;
  paused: boolean;
}

/** What Windows' media panel shows, and which buttons it has (apps/desktop `media.rs`). */
export interface MediaPanel {
  title: string;
  /** The series, for an episode. */
  show: string | null;
  poster: string | null;
  /** There is a next episode to go to. */
  next: boolean;
  paused: boolean;
}

export type CommandName = keyof Commands;
export type ArgsOf<K extends CommandName> = Commands[K]["args"];
export type RetOf<K extends CommandName> = Commands[K]["ret"];

/** The names at run time, for the test against the Rust registrations. */
const names: { [K in CommandName]: true } = {
  addons_list: true,
  addon_install: true,
  addon_remove: true,
  addon_set_enabled: true,
  addons_reorder: true,
  addons_editable: true,
  board: true,
  discover_catalogs: true,
  cache_clear: true,
  catalog: true,
  catalog_page: true,
  meta: true,
  open_link: true,
  app_ready: true,
  start_error: true,
  auto_sources: true,
  addons_answer: true,
  prefetch_sources: true,
  source_report: true,
  source_ran: true,
  source_stats_clear: true,
  sources_health: true,
  streams: true,
  calendar: true,
  search: true,
  localize: true,
  localize_available: true,
  trailers: true,
  title_cast: true,
  person: true,
  saga: true,
  for_you: true,
  tonight: true,
  taste_starters: true,
  taste_marks: true,
  taste_mark: true,
  taste_unmark: true,
  profiles_list: true,
  profile_create: true,
  profile_update: true,
  profile_delete: true,
  profile_switch: true,
  kids_status: true,
  watch_history: true,
  forget_title: true,
  import_watchlist: true,
  continue_watching: true,
  progress_get: true,
  progress_save: true,
  progress_remove: true,
  viewing_add: true,
  viewing_status: true,
  viewing_set: true,
  viewing_erase: true,
  library_list: true,
  library_add: true,
  library_remove: true,
  lists_list: true,
  list_create: true,
  list_rename: true,
  list_delete: true,
  list_items: true,
  lists_with: true,
  list_add: true,
  list_remove: true,
  watched_for: true,
  watched_set: true,
  seen_titles: true,
  setting_get: true,
  setting_set: true,
  screens: true,
  player_prefs_get: true,
  player_prefs_set: true,
  language_get: true,
  language_set: true,
  import_origins: true,
  import_nuvio: true,
  import_stremio: true,
  backup_export: true,
  backup_import: true,
  subs_remember: true,
  play: true,
  player_command: true,
  player_set: true,
  player_stop: true,
  player_stats: true,
  preload: true,
  torrent_stats: true,
  torrent_rest: true,
  torrent_resume: true,
  skip_segments: true,
  sync_status: true,
  sync_sign_up: true,
  sync_confirm_sign_up: true,
  sync_sign_in: true,
  sync_request_code: true,
  sync_sign_in_code: true,
  sync_request_reset: true,
  sync_reset_password: true,
  sync_now: true,
  sync_sign_out: true,
  sync_configure: true,
  trackers_status: true,
  tracker_connect: true,
  tracker_poll: true,
  tracker_cancel: true,
  tracker_import: true,
  tracker_disconnect: true,
  update_status: true,
  update_check: true,
  update_apply: true,
  update_hold: true,
  update_notice: true,
  device_insets: true,
  discord_available: true,
  discord_presence: true,
  addon_links_on: true,
  addon_links_set: true,
  addon_link_take: true,
  media_controls: true,
};
export const COMMANDS = Object.keys(names) as CommandName[];
