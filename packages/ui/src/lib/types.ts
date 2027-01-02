// Mirrors of the Rust types in crates/tutio-core (serde camelCase).

export interface Manifest {
  id: string;
  version: string;
  name: string;
  description?: string | null;
  logo?: string | null;
  types: string[];
  catalogs: { type: string; id: string; name?: string | null }[];
  resources?: unknown[];
  idPrefixes?: string[] | null;
  behaviorHints: { adult: boolean; p2p: boolean; configurable: boolean; configurationRequired?: boolean };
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

/** A catalog the Explore page can browse, with its genre (or year) filter. */
export interface DiscoverCatalog extends CatalogRef {
  genres: string[];
  genreRequired: boolean;
  paged: boolean;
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
  /** TMDB's id, when the add-on sends it (Cinemeta does). */
  moviedbId?: string | null;
}

/** A title's official name, synopsis, poster and logo in the app's language (TMDB). */
export interface Localized {
  name?: string | null;
  description?: string | null;
  poster?: string | null;
  logo?: string | null;
}

/** A title's trailers from TMDB (YouTube video ids), best first. */
export interface Trailers {
  /** In the app's language (dubbed or subtitled). */
  local: string[];
  /** In English, for titles whose add-on sends none. */
  other: string[];
}

/** One title to localize: its kind, id, and TMDB id when known. */
export interface LocalizeItem {
  kind: string;
  id: string;
  tmdbId?: string | null;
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

/** Someone in a title's cast, from TMDB (crates/tutio-core/src/tmdb.rs). */
export interface CastMember {
  /** TMDB's id for the person. */
  id: number;
  name: string;
  /** As TMDB writes it; none for people playing themselves. */
  character?: string | null;
  photo?: string | null;
}

/** Who is in a movie, a series or one of its episodes: never who is on screen right now. */
export interface TitleCast {
  /** This very episode's guests. */
  guests: CastMember[];
  /** Everyone else, the leads first. */
  cast: CastMember[];
  /** Whose cast `cast` is: the title's (a movie, a whole series) or the episode's season's. */
  of: "title" | "season";
}

/** The saga a film is part of, as the profile may see it (crates/tutio-core/src/saga.rs). */
export interface Saga {
  /** TMDB's name for it, in the app's language when it has one. */
  name: string;
  /** Its films in the order they came out: two or more. */
  parts: MetaPreview[];
  /** The film asked about, by its id in `parts` (not always the id the page knows it by). */
  current?: string | null;
  /** The ids in `parts` the profile has seen. */
  seen: string[];
  /** The one to watch next. */
  next?: string | null;
}

/** An episode as the add-on numbers and dates it. */
export interface EpisodeRef {
  season: number;
  episode: number;
  released?: string | null;
}

/** A person's page (cast and directors) from TMDB (crates/tutio-core/src/tmdb.rs). */
export interface Person {
  id: number;
  name: string;
  photo?: string | null;
  /** In the app's language when TMDB has it, else in English. */
  bio?: string | null;
  /** TMDB's department: `Acting`, `Directing`… */
  department?: string | null;
  birthday?: string | null;
  deathday?: string | null;
  placeOfBirth?: string | null;
  credits: PersonCredit[];
}

/** One title of a person's filmography, known by its IMDb id (the add-ons' id). */
export interface PersonCredit {
  id: string;
  kind: string;
  tmdbId: number;
  name: string;
  poster?: string | null;
  year?: string | null;
}

/** One episode on the calendar of the followed series (crates/tutio-core/src/episodes.rs). */
export interface CalendarEpisode {
  metaId: string;
  metaType: string;
  /** The series' name and poster. */
  name: string;
  poster?: string | null;
  videoId: string;
  season?: number | null;
  episode?: number | null;
  title?: string | null;
  /** As the add-on wrote it. */
  released: string;
  /** Unix seconds. */
  releasedAt: number;
  seen: boolean;
}

/** The last week's and the next month's episodes of the series the profile follows. */
export interface Calendar {
  episodes: CalendarEpisode[];
  /** How many series the profile follows: 0 means there is nothing to follow yet. */
  followed: number;
  /** How many of them couldn't be loaded: asking again may bring their episodes. */
  missing: number;
  /** The followed series with a new episode (R-DESC-2): their cards carry a mark. */
  newEpisodes: string[];
}

export interface Meta extends MetaPreview {
  runtime?: string | null;
  cast: string[];
  director: string[];
  videos: Video[];
  /** Trailers the add-on offers (YouTube ids or links). */
  trailerStreams: Stream[];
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
    /** Headers some links need, as the add-on wrote them: only the core reads them. */
    proxyHeaders?: unknown;
  };
}

export type AddonResult<T> = { addonName: string; addonUrl?: string } & (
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

/** A part of the file playing to offer skipping, or a scene after its credits
 * (crates/tutio-core/src/skip.rs), in seconds. */
export interface SkipSegment {
  kind: "intro" | "recap" | "credits" | "scene";
  start: number;
  end: number;
  /** Certain enough to skip without asking. */
  sure: boolean;
}

/** One entry of mpv's `chapter-list`. */
export interface Chapter {
  title?: string | null;
  time: number;
}

/** One of the profile's own lists (R-LIB-8), with how many titles it holds. */
export interface CustomList {
  uid: string;
  name: string;
  position: number;
  items: number;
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
  /** Choosing it asks its PIN (set on the account's web page). */
  locked?: boolean;
  /** A kids profile (set on the account's web page): titles rated for children only, and no
   * add-ons, profiles or account to manage. Never the main profile. */
  kids?: boolean;
}

/** A page of a catalog for Discover: the titles shown, and how many the add-on sent (paging
 * counts those, also the ones hidden from a kids profile). */
export interface CatalogPage {
  items: MetaPreview[];
  sent: number;
}

/** Why a title is suggested: a fact of the profile (the core's `taste/suggest.rs`), put into
 * words by `reasonText` (lib/forYou.svelte.ts). */
export type Reason =
  | {
      why: "title";
      how: "finished" | "watched" | "episodes" | "liked";
      id: string;
      type: string;
      name: string;
      poster: string | null;
      /** Episodes watched, for a series left open. */
      episodes: number;
    }
  | { why: "person"; name: string; directs: boolean; titles: { id: string; type: string; name: string }[] }
  | { why: "genre"; genre: string; type: string; decade: number | null; finished: boolean; count: number }
  | { why: "origin"; language: string; count: number }
  | { why: "popular" }
  /** Begun: what is left of it. */
  | { why: "unfinished"; minutes: number }
  /** The next episode of a series being watched. */
  | { why: "next" }
  /** In the library or a list, since when (seconds). */
  | { why: "saved"; at: number | null }
  /** Nothing like what the profile watched last. */
  | { why: "unlike"; titles: { id: string; type: string; name: string }[] };

export interface Match {
  meta: MetaPreview;
  reason: Reason;
  /** Genres it has in common with the reason's title. */
  shares: string[];
}

export interface SuggestionRow {
  reason: Reason;
  shares: string[];
  items: MetaPreview[];
}

/** The "For you" page of the profile in use (the core's `for_you.rs`). */
export interface ForYou {
  /** How much it has to go by: too little (pick a few titles first), a little, enough. */
  knows: "cold" | "thin" | "enough";
  /** Titles the profile likes that it goes by. */
  known: number;
  /** The best match, then the ones that take its place when it is refused. */
  best: Match[];
  rows: SuggestionRow[];
  /** Worth asking for new titles: nothing gathered yet, a new favourite, or a day old. */
  stale: "never" | "taste" | "age" | null;
  /** Asked, and nobody answered: what shows is what was kept. */
  offline: boolean;
  /** No add-on that lists titles is on. */
  noCatalogs: boolean;
  /** It went through a kids profile's filter (the interface may learn of the mark later). */
  kids: boolean;
  blocked: KidsStatus["blocked"];
}

export type Mood = "laugh" | "edge" | "scared" | "light" | "moved" | "world" | "learn";

/** One answer for tonight. */
export interface TonightPick extends Match {
  place: "safe" | "unfinished" | "saved" | "different" | "more";
  /** How long it takes from here on: null when nobody said. */
  minutes: number | null;
  /** Its place in "Continue watching". */
  resume: Progress | null;
}

/** The answers for an evening (the core's `for_you/tonight.rs`), the ones to show first. */
export interface Tonight {
  picks: TonightPick[];
  knows: ForYou["knows"];
  /** The moods this profile can ask for. */
  moods: Mood[];
  /** Asking may bring more or better ones. */
  stale: boolean;
  offline: boolean;
  noCatalogs: boolean;
  kids: boolean;
  blocked: KidsStatus["blocked"];
}

/** What a profile said about a title on the Discover page. */
export interface TasteMark {
  metaId: string;
  metaType: string;
  name: string;
  poster?: string | null;
  opinion: "like" | "notInterested";
  /** Unix seconds; 0 when saving means now. */
  markedAt: number;
}

/** The profile in use is a kids profile; `blocked` says why it can be shown nothing (the
 * core's `tmdb_service.rs`): no TMDB in this build, "Titles and posters in your language" off, or
 * TMDB resting after failures. */
export interface KidsStatus {
  kids: boolean;
  blocked: "no_tmdb" | "off" | "resting" | null;
}

export interface SeenMark {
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
  /** `lists`: titles put in lists; `listsLeftOut`: lists there was no room for, or not whole. */
  profiles: { name: string; library: number; progress: number; watched: number; lists: number; listsLeftOut: number }[];
  addonsAdded: number;
  addonsFailed: string[];
  /** Kept out by the family lock. */
  addonsLocked: number;
}

export type SourceMode = "auto" | "manual";
export type QualityPref = "best" | "fhd" | "hd";

export type TorrentPolicy = "allow" | "avoid" | "never";
export type SubStyle = "outline" | "shadow" | "box";

/** How films sound (`tutio_core::sound`, docs/som.md). */
export type SoundMode = "original" | "voices" | "even" | "night";

export interface PlayerPrefs {
  audioLangs?: string;
  subLangs?: string;
  /** Start every title with subtitles off. */
  subsOff?: boolean;
  subScale?: number;
  subColor?: string;
  subStyle?: SubStyle;
  /** Vertical position, 100 = bottom. */
  subPos?: number;
  subBold?: boolean;
  hwdec?: boolean;
  /** Windows: HDR is turned on in the system for HDR films (lib/hdr.ts). Unset: the player asks. */
  smartHdr?: boolean;
  /** Windows: in full screen, the screen goes to the film's own frame rate. Default off. */
  matchRate?: boolean;
  /** Volume each title starts at (0-130). */
  volume?: number;
  /** What `soundMode` was before there were modes: true reads as night (lib/player/sound.ts). */
  normalize?: boolean;
  soundMode?: SoundMode;
  /** Windows: Dolby and DTS go to the receiver as they are in the file. */
  passthrough?: boolean;
  /** Seconds the arrow keys and skip buttons jump. Default 10. */
  seekStep?: number;
  /** Open the player in full screen. */
  startFullscreen?: boolean;
  /** Play the next episode when one ends. Default on. */
  autoNext?: boolean;
  /** Skip openings and recaps without asking. Default off. */
  autoSkip?: boolean;
  torrents?: TorrentPolicy;
  /** Skip files bigger than this (GB); 0 or missing = no limit. */
  maxSizeGb?: number;
  /** Drop CAM/TS recordings entirely. */
  hideCam?: boolean;
  /** Comma-separated words that rule a link out. */
  excludeWords?: string;
  /** How a source is chosen when the person presses Watch. Default: auto. */
  sourceMode?: SourceMode;
  /** Picture the automatic mode aims for. Default: fhd (up to 1080p). */
  quality?: QualityPref;
}

/** The link the previous episode played from: the next one prefers the same release. */
export interface Binge {
  addonUrl: string;
  bingeGroup?: string | null;
  infoHash?: string | null;
}

/** A ranked stream from automatic mode. */
export interface Candidate {
  stream: Stream;
  addonUrl: string;
  addonName: string;
  score: number;
  resolution: number;
  /** What the server behind the add-on goes by, for the report of how it went. */
  servers: string[];
}

/** How the player's try at a source went; `broke`: it played, and failed later; `undecoded`: this
 * device can't show it; `too_heavy`: nor keep up with its picture, film after film; `maybe_too_heavy`: it
 * didn't this time; `too_big`: it doesn't fit on it. */
export type Went = "played" | "failed" | "broke" | "undecoded" | "too_heavy" | "maybe_too_heavy" | "too_big";

/** A picture this device doesn't keep up with (docs/decoder-autotune.md): about how many `lines` it has, its
 * `codec` ("" where the player can't tell), and the source it came from, whose label may. */
export interface TooHeavy {
  lines: number;
  codec: string;
  stream: Stream;
}

/** The title a source was picked by hand for. */
export interface PickedFor {
  kind: string;
  id: string;
}

/** How a source that played went on (seconds): `length` of the file, `secs` of it watched, how
 * often it stopped to wait for data and for how long in all. */
export interface Watched {
  episode: boolean;
  length: number;
  secs: number;
  waits: number;
  waited: number;
}

/** How a source add-on is doing on this device, in a word (`tutio_core::health`). */
export type HealthState = "unknown" | "good" | "slow" | "empty" | "sources_fail" | "failing" | "refusing" | "down";

/** Why a request to an add-on failed. */
export type Trouble = "timeout" | "unreachable" | "refused" | "busy" | "broken" | "garbled";

export interface HealthDay {
  asked: number;
  answered: number;
  answerMs: number | null;
}

/** How a source add-on answered and its sources played here in the last 7 days; `days`: the last
 * 30, today last. */
export interface AddonHealth {
  addonUrl: string;
  state: HealthState;
  asked: number;
  answered: number;
  answerMs: number | null;
  /** The most frequent first. */
  troubles: { trouble: Trouble; count: number }[];
  /** How many times one of its sources played, and failed. */
  played: number;
  failed: number;
  /** How many of those that played failed later. */
  broke: number;
  pictureMs: number | null;
  watchedSecs: number;
  stops: number;
  days: HealthDay[];
}

export interface AddonsAccess {
  editable: boolean;
  locked: boolean;
  isMain: boolean;
  mainName: string;
  mainId: number | null;
}

/** The settings the interface reads and saves by name (the core's own are in `tutio_core::keys`). */
export type SettingKey =
  | "ui"
  | "language"
  | "language.system"
  | "welcome_done"
  | "import_hint_dismissed"
  | "sources_hint_dismissed"
  | "skip.aniskip"
  | "decoder"
  | "discord.presence";

/** One of this computer's screens, by what it says of itself (`tutio_core::hdr::Screen`). */
export interface ScreenInfo {
  /** Empty when it doesn't say. */
  name: string;
  hdr: boolean;
  /** Windows has it in HDR, or will as soon as it can. */
  on: boolean;
  /** The brightest it gets, when it says. */
  nits: number | null;
  /** HDR films look better in HDR on it. */
  gains: boolean;
  /** Some films move better at another of its rates. */
  adapts: boolean;
}

/** What the page may change in the player: the shell's `allowed_property` and `sound-mode`
 * (scripts/command-types.test.mjs checks they agree). */
export type PlayerProperty =
  | "volume"
  | "pause"
  | "speed"
  | "aid"
  | "sid"
  | "fullscreen"
  | "brightness"
  | "sub-margin-y"
  | "buffer"
  | "sub-delay"
  | "audio-delay"
  | "keep-awake"
  | "now-playing"
  | "pip"
  | "pip-labels"
  | "sound-mode"
  | "smart-hdr";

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
  /** The server stopped accepting this device's sign-in: sign in again (same account). */
  needsSignIn?: boolean;
  /** Local changes (including deletions) that haven't reached the account. */
  pending?: boolean;
}
