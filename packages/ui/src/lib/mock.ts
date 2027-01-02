// Dev-only stand-in for the Rust backend, used when the UI runs in a plain browser
// (`pnpm dev` without Tauri). It talks to Cinemeta directly so screens can be designed
// and reviewed with real artwork. Never bundled in production builds.
import { localKey } from "./calendar";
import { CINEMETA } from "./catalogs";
import type { ArgsOf, CommandName, RetOf } from "./commands";
import { FINISHED, seriesEpisodes, upcoming } from "./episodes";
import { mockForYou } from "./mockForYou";
import { mockSaga } from "./mockSaga";
import { mockAnswers, mockAsked, mockCommand, mockHeights, mockLetGo, mockListen as playerListen, mockPlay, mockPreload, mockReported, mockSet, mockSkipSegments, mockStats, mockTorrent } from "./mockPlayer";
import type {
  Addon,
  AddonHealth,
  CalendarEpisode,
  CatalogRef,
  EpisodeRef,
  ImportReport,
  LibraryItem,
  Localized,
  Manifest,
  MetaPreview,
  Profile,
  Progress,
  SyncInfo,
  TitleCast,
  Video,
} from "./types";

const base = (u: string) => u.replace(/\/manifest\.json$/, "");
const get = async <T>(url: string): Promise<T> => {
  const r = await fetch(url);
  if (!r.ok) throw new Error(`HTTP ${r.status} for ${url}`);
  return r.json() as Promise<T>;
};

type RawCatalog = Manifest["catalogs"][number] & { extra?: { name: string; isRequired?: boolean; options?: string[] }[] };
let addons: Promise<Addon[]> | null = null;
// The add-on behind the stand-in links (`auto_sources`): a returning user (`?seed`) has one
// that gives videos; a first launch (no seed, or `?seed&nosource`) has only Cinemeta.
let withSources = false;
// As the backend reads a manifest (tutio-core types.rs): hints it leaves out are all off.
const NO_HINTS = { adult: false, p2p: false, configurable: false };
const PREVIEW: Addon = {
  transportUrl: "mock://preview",
  enabled: true,
  manifest: {
    id: "mock.preview",
    version: "1.0.0",
    name: "Preview",
    types: ["movie", "series"],
    catalogs: [],
    resources: ["stream"],
    behaviorHints: NO_HINTS,
  },
};
// `?health=down`: that add-on worked for weeks and stopped answering two days ago; `=new`: it was
// hardly used yet. Otherwise it does well, as most do.
const healthFlag = typeof location === "undefined" ? null : new URLSearchParams(location.search).get("health");
function mockHealth(): AddonHealth {
  const fresh = healthFlag === "new";
  const down = healthFlag === "down";
  const days = Array.from({ length: 30 }, (_, i) => {
    const asked = fresh ? Number(i === 29) : i % 7 === 3 ? 0 : 2 + ((i * 5) % 7);
    const answered = down && i > 27 ? 0 : asked - (!fresh && i % 11 === 5 ? 1 : 0);
    return { asked, answered, answerMs: answered ? 1200 + ((i * 370) % 1500) : null };
  });
  const sum = (of: "asked" | "answered") => days.slice(-7).reduce((n, d) => n + d[of], 0);
  return {
    addonUrl: PREVIEW.transportUrl,
    state: fresh ? "unknown" : down ? "down" : "good",
    asked: sum("asked"),
    answered: sum("answered"),
    answerMs: 1840,
    troubles: down ? [{ trouble: "unreachable", count: 8 }, { trouble: "timeout", count: 1 }] : [],
    played: fresh ? 0 : 11,
    failed: fresh ? 0 : 1,
    broke: 0,
    pictureMs: fresh ? null : 3210,
    watchedSecs: fresh ? 0 : 19_200,
    stops: fresh ? 0 : 2,
    days,
  };
}
const loadAddons = () =>
  (addons ??= get<Manifest>(CINEMETA).then((manifest) => [
    { transportUrl: CINEMETA, manifest: { ...manifest, behaviorHints: { ...NO_HINTS, ...manifest.behaviorHints } }, enabled: true },
    ...(withSources ? [PREVIEW] : []),
  ]));

// What the profile in use has: each has its own, swapped in by `use`.
type Own = {
  library: Map<string, LibraryItem>;
  lists: { uid: string; name: string; position: number; items: Map<string, LibraryItem> }[];
  marks: Map<string, LibraryItem>;
  watched: Set<string>;
  progress: Map<string, Progress>;
  /** The viewing log: seconds by title. */
  viewed: Map<string, number>;
};
const nothing = (): Own => ({ library: new Map(), lists: [], marks: new Map(), watched: new Set(), progress: new Map(), viewed: new Map() });
let { library, lists, marks, watched, progress, viewed } = nothing();
const put = new Map<number, Own>();
/** What profile `id` has, in use or not. */
function ownOf(id: number): Own {
  if (id === active) return { library, lists, marks, watched, progress, viewed };
  if (!put.has(id)) put.set(id, nothing());
  return put.get(id)!;
}
function use(id: number) {
  const next = ownOf(id);
  put.set(active, ownOf(active));
  active = id;
  ({ library, lists, marks, watched, progress, viewed } = next);
}
/** Record `secs` of `metaId` for the profile with `uid`, unless it switched that off. */
function view(uid: string | null | undefined, metaId: string, secs = 0) {
  const id = uid ? profiles.find((x) => x.uid === uid)?.id : active;
  if (id === undefined || !secs || readObject(prefsKey(id)).viewing === false) return;
  const log = ownOf(id).viewed;
  log.set(metaId, (log.get(metaId) ?? 0) + secs);
}
const settings = new Map<string, string>();
// `?fresh` in the first address: a real first launch, with only the profile the database seeds
// (renamed in the person's language by the layout) and no language saved yet.
const fresh = typeof location !== "undefined" && new URLSearchParams(location.search).has("fresh");
// `?torrents`: the stand-in links are torrents.
const torrents = typeof location !== "undefined" && new URLSearchParams(location.search).has("torrents");
// `?fullhistory`: the connected services' history is longer than the account's sync room (R-TRK-4).
const fullHistory = typeof location !== "undefined" && new URLSearchParams(location.search).has("fullhistory");
// `?notrakt`: a build without Trakt's client id, as the public ones are until Trakt approves Tutio.
const noTrakt = typeof location !== "undefined" && new URLSearchParams(location.search).has("notrakt");
// `?kidsblocked`: TMDB can't tell the ratings now, so a kids profile is shown nothing; with
// `=late` that starts at the first list a kids profile asks for. `mock:tmdb` (detail: whether it
// answers) changes it.
const kidsFlag = typeof location === "undefined" ? null : new URLSearchParams(location.search).get("kidsblocked");
let tmdbRests = kidsFlag === "";
let restsLater = kidsFlag === "late";
if (typeof window !== "undefined")
  window.addEventListener("mock:tmdb", (e) => (tmdbRests = !(e as CustomEvent<boolean>).detail));
// `?refused`: signed in to an account whose server no longer takes this device's session, as after
// deleting the account (or changing its password) somewhere else.
let refused = typeof location !== "undefined" && new URLSearchParams(location.search).has("refused");
if (refused) settings.set("mock.email", "ana@example.com");
// `?calendar=`: `partial` and `down` lose one or all of the followed series until the person asks
// again; `twice` follows the first one under two ids, as with two metadata add-ons.
const calendarFlag = typeof location === "undefined" ? null : new URLSearchParams(location.search).get("calendar");
// `?family`: the account signed in to already has the family's profiles, the first one locked.
// They take the place of the fresh device's own, as the backend's first sync does.
const family = typeof location !== "undefined" && new URLSearchParams(location.search).has("family");
let profiles: Profile[] = fresh
  ? [{ id: 1, uid: "own", name: "Principal", color: "#8CA0C8", avatar: null, position: 0 }]
  : [
      { id: 1, uid: "a", name: "Felipe", color: "#8CB476", avatar: "a02", position: 0 },
      { id: 2, uid: "b", name: "Ana", color: "#C88CB4", avatar: "a14", position: 1 },
      // Locked: its PIN is 1234 (set on the account's web page in the real app).
      { id: 3, uid: "c", name: "Clarissa", color: "#D4A65A", avatar: "a29", position: 2, locked: true },
      { id: 4, uid: "d", name: "Nilson", color: "#6FB7B7", avatar: null, position: 3 },
      // A kids profile (marked on the account's web page in the real app).
      { id: 5, uid: "e", name: "Bia", color: "#9B8CD4", avatar: null, position: 4, kids: true },
    ];
let active = 1;
// `?seen=tt1000,tt2001`: titles the first profile has already seen.
if (typeof location !== "undefined")
  for (const id of new URLSearchParams(location.search).get("seen")?.split(",") ?? []) if (id) watched.add(id);
/** The episodes of the series opened so far: the backend's saved title pages. */
const pages = new Map<string, Video[]>();
let wrongPins = 0;
let pinPausedUntil = 0;

// Who may do what, as the backend decides it (crates/tutio-core/src/store/household.rs, pin.rs).
const MAX_PROFILES = 8;
const find = (id: number) => profiles.find((p) => p.id === id);
const mainId = () => profiles[0].id;
const isKids = (id = active) => id !== mainId() && !!find(id)?.kids;
const familyLocked = () => settings.has("mock.email") && settings.get("account.addons_locked") === "1";
const profileName = (raw: string) => {
  const name = raw.trim().slice(0, 48).trimEnd();
  if (!name) throw new Error("profile_name_empty");
  return name;
};
/** Whose PIN going to `id` takes: its own, or the main profile's when a child leaves. */
const pinGuard = (id: number) => [find(id), isKids() && !isKids(id) ? find(mainId()) : null].find((p) => p?.locked);
function addProfile(name: string, color: string, avatar: string | null): Profile {
  if (profiles.length >= MAX_PROFILES) throw new Error("profile_limit");
  const id = Math.max(...profiles.map((p) => p.id)) + 1;
  const p: Profile = { id, uid: `new-${id}`, name: profileName(name), color, avatar, position: profiles.at(-1)!.position + 1 };
  put.delete(id);
  profiles = [...profiles, p];
  return p;
}
// A person's preferences (crates/tutio-core/src/store/prefs.rs, R-SET-6): these follow the profile,
// the player's others stay on the device. Both are kept as the backend keeps them.
const PROFILE_FIELDS = ["audioLangs", "subLangs", "subsOff", "subScale", "subColor", "subStyle", "subPos", "subBold", "autoNext", "autoSkip"];
type Saved = Record<string, unknown>;
const prefsKey = (id = active) => `account.prefs.${find(id)!.uid}`;
const readObject = (key: string): Saved => JSON.parse(settings.get(key) ?? "{}");
function layOver(key: string, changes: Saved) {
  const saved = readObject(key);
  for (const [field, value] of Object.entries(changes)) {
    if (value === null) delete saved[field];
    else saved[field] = value;
  }
  settings.set(key, JSON.stringify(saved));
}
const only = (saved: Saved, persons: boolean) =>
  Object.fromEntries(Object.entries(saved).filter(([field]) => PROFILE_FIELDS.includes(field) === persons));
const languageOf = (id = active) => (readObject(prefsKey(id)).lang as string | undefined) ?? settings.get("language") ?? null;
const tell = (event: string) => {
  if (typeof window !== "undefined") window.dispatchEvent(new CustomEvent(`mock:${event}`));
};

/** The backend's events. There is no other device in the preview: a test sends what one changed
 * as a DOM event, `mock:sync-changed` with the profiles' new fields. */
export function mockListen(event: string, cb: (e: { event: string; id: number; payload: unknown }) => void): () => void {
  if (event === "player") return playerListen(cb);
  const heard = () => cb({ event, id: 0, payload: null });
  window.addEventListener(`mock:${event}`, heard);
  return () => window.removeEventListener(`mock:${event}`, heard);
}
if (typeof window !== "undefined")
  window.addEventListener("mock:sync-changed", (e) => changeProfiles((e as CustomEvent<Partial<Profile>[] | null>).detail ?? []));
/** Fields of profiles, or their language, as the account's page or another device left them. */
export function changeProfiles(changed: (Partial<Profile> & { lang?: string })[]) {
  profiles = profiles.map((p) => {
    const { lang, ...fields } = changed.find((c) => c.id === p.id) ?? {};
    if (lang) layOver(prefsKey(p.id), { lang });
    // Another PIN, or none: the wrong ones typed before don't count against it.
    if ("locked" in fields) [wrongPins, pinPausedUntil] = [0, 0];
    return { ...p, ...fields };
  });
}
// `mock:family-lock` (detail: on or off): the lock was switched on the account's page.
if (typeof window !== "undefined")
  window.addEventListener("mock:family-lock", (e) => lockFamily((e as CustomEvent<boolean>).detail));
export function lockFamily(on: boolean) {
  settings.set("account.addons_locked", on ? "1" : "0");
  tell("sync-changed");
}
// Install links (the Windows app): `mock:addon-link` (detail: the address) is one arriving.
let linksOn = false;
let linkWaiting: string | null = null;
if (typeof window !== "undefined")
  window.addEventListener("mock:addon-link", (e) => (linkWaiting = (e as CustomEvent<string>).detail));
/** The backend's rule for who changes add-ons (R-ADD-4). */
function changeAddons() {
  if (isKids() || (familyLocked() && active !== mainId())) throw new Error("addons_locked");
}
const blockedNow = () => (tmdbRests && isKids() ? "resting" as const : null);

// Trakt and SIMKL as the backend keeps them (crates/tutio-core/src/trackers), per profile: a
// connection asks for its code to be "typed" by polling twice (the first poll is pending).
type MockTracker = { user: string | null; needsReconnect: boolean; importedAt: number | null; leftOut: number };
const trackers = new Map<string, MockTracker>();
const trackerPolls = new Map<string, number>();
const trackerKey = (service: string) => `${active}|${service}`;
const mockCode = (service: string) => ({
  userCode: service === "trakt" ? "5055CC52" : "ABCDE",
  verificationUrl: service === "trakt" ? "https://trakt.tv/activate" : "https://simkl.com/pin",
  interval: 1,
  expiresIn: 600,
});
const TRACKER_USERS: Record<string, string> = { trakt: "felipe-trakt", simkl: "felipe-simkl" };
/** The mock's stand-in for TMDB's ratings: a kids profile sees animation and family titles. */
const forKids = (m: MetaPreview) =>
  !isKids() || (!tmdbRests && (m.genres ?? []).some((g) => g === "Animation" || g === "Family"));
/** A profile's saved titles, which are kept without genres: a kids profile's are its own picks. */
const saved = (items: Iterable<LibraryItem> = []) => (blockedNow() ? [] : [...items]);

function board(list: Addon[]): CatalogRef[] {
  return list.flatMap((a) =>
    (a.manifest.catalogs as RawCatalog[])
      .filter((c) => !(c.extra ?? []).some((e) => e.isRequired))
      .map((c) => ({ transportUrl: a.transportUrl, addonName: a.manifest.name, type: c.type, id: c.id, name: c.name ?? c.id })),
  );
}

const normalize = (m: MetaPreview & { genre?: string[]; moviedb_id?: string | number }) => ({
  ...m,
  genres: m.genres ?? m.genre ?? [],
  moviedbId: m.moviedb_id != null ? String(m.moviedb_id) : null,
});

// The preview has no TMDB token: a fixed answer for one well-known title, so the localized
// path (name, synopsis) can be seen in Portuguese. Everything else stays as Cinemeta sends it.
const MOCK_L10N: Record<string, Localized> = {
  "pt-BR|movie|tt0099785": {
    name: "Esqueceram de Mim",
    description: "Um garoto de oito anos é esquecido em casa pela família e precisa defendê-la de dois ladrões no Natal.",
  },
};

// Commands that only make sense in the real app (players, files, accounts on a server).
const desktopOnly = (cmd: string) => async (): Promise<never> => {
  throw new Error(`"${cmd}" needs the desktop app (browser preview)`);
};
const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));
const signIn = (email: string): SyncInfo => {
  settings.set("mock.email", email);
  if (refused) {
    refused = false;
    tell("sync-changed");
  }
  if (family) {
    profiles = [
      { id: 2, uid: "a", name: "Felipe", color: "#8CB476", avatar: "a02", position: 0, locked: true },
      { id: 3, uid: "b", name: "Ana", color: "#C88CB4", avatar: "a14", position: 1 },
    ];
    use(2);
    // As the first sync does when it brought something: the screens load again.
    tell("sync-changed");
  }
  return { available: true, email, lastSync: Math.floor(Date.now() / 1000), error: null, needsSignIn: false };
};
const checkCode = (code: string) => {
  if (code.trim() !== "123456") throw new Error("sync_code_invalid");
};
const imported = async (): Promise<ImportReport> => {
  await wait(900);
  return { profiles: [{ name: "Felipe", library: 0, progress: 15, watched: 86, lists: 0, listsLeftOut: 0 }], addonsAdded: 7, addonsFailed: ["exemplo.com"], addonsLocked: 0 };
};

// Backups, in the file format of the backend (crates/tutio-core/src/store/model.rs `Backup`).
let backup = "";
/** The last backup exported: there is no folder here to save it in. */
export const lastBackup = () => backup;
function exportBackup(): string {
  const people = profiles.map((p) => {
    const own = ownOf(p.id);
    return {
      name: p.name,
      color: p.color,
      avatar: p.avatar,
      position: p.position,
      prefs: readObject(prefsKey(p.id)),
      library: [...own.library.values()],
      progress: [...own.progress.values()],
      watched: [...own.watched].map((itemId) => ({ itemId })),
      lists: own.lists.map((l) => ({ name: l.name, items: [...l.items.values()] })),
    };
  });
  const kept = [...settings].filter(([k]) => !k.startsWith("mock.") && !k.startsWith("account."));
  backup = JSON.stringify({ format: "tutio-backup", version: 1, exportedAt: 0, addons: [], profiles: people, settings: Object.fromEntries(kept) });
  return "Documents/tutio-backup.json";
}
/** Adds to what is there, by the profiles' names; deletes nothing (R-SET-3). */
function restoreBackup(json: string): ImportReport {
  if (isKids()) throw new Error("kids_profile");
  let file;
  try {
    file = JSON.parse(json);
  } catch (e) {
    throw new Error(`backup_invalid: ${e}`);
  }
  if (file.format !== "tutio-backup") throw new Error("backup_wrong_format");
  for (const [k, v] of Object.entries(file.settings ?? {})) settings.set(k, String(v));
  const report: ImportReport = { profiles: [], addonsAdded: 0, addonsFailed: [], addonsLocked: 0 };
  for (const p of file.profiles) {
    const same = profiles.find((x) => x.name.toLowerCase() === p.name.trim().toLowerCase());
    if (!same && profiles.length >= MAX_PROFILES) continue;
    const { id } = same ?? addProfile(p.name, p.color ?? "#8CA0C8", p.avatar ?? null);
    layOver(prefsKey(id), { ...p.prefs, ...readObject(prefsKey(id)) });
    const own = ownOf(id);
    for (const i of p.library ?? []) own.library.set(i.metaId, i);
    for (const i of p.progress ?? []) if (!own.progress.has(i.videoId)) own.progress.set(i.videoId, i);
    for (const i of p.watched ?? []) own.watched.add(i.itemId);
    for (const l of p.lists ?? []) {
      const list = own.lists.find((x) => x.name === l.name) ?? { uid: crypto.randomUUID(), name: l.name, position: own.lists.length, items: new Map() };
      if (!own.lists.includes(list)) own.lists.push(list);
      for (const i of l.items ?? []) list.items.set(i.metaId, i);
    }
    const count = (k: string) => (p[k] ?? []).length;
    const listed = (p.lists ?? []).reduce((n: number, l: { items?: unknown[] }) => n + (l.items ?? []).length, 0);
    report.profiles.push({ name: p.name, library: count("library"), progress: count("progress"), watched: count("watched"), lists: listed, listsLeftOut: 0 });
  }
  tell("addons-changed");
  return report;
}

// "For you" (mockForYou.ts), over the same Cinemeta lists and this preview's library.
const taste = mockForYou({
  profile: () => active,
  isKids,
  blocked: blockedNow,
  forKids,
  library: () => [...library.values()],
  progress: () => [...progress.values()],
  known: () => new Set([...library.keys(), ...watched, ...[...progress.values()].map((p) => p.metaId)]),
  list: async (type, genre) => {
    const extra = genre ? `/genre=${encodeURIComponent(genre)}` : "";
    const r = await get<{ metas: MetaPreview[] }>(`${base(CINEMETA)}/catalog/${type}/top${extra}.json`);
    return r.metas.map(normalize);
  },
  hasCatalogs: async () => (await loadAddons()).some((a) => a.manifest.catalogs.length > 0),
  returning: () => withSources,
});

type Handlers = { [K in CommandName]: (args: ArgsOf<K>) => Promise<RetOf<K>> | RetOf<K> };

const handlers: Handlers = {
  addons_list: () => loadAddons(),
  addon_install: desktopOnly("addon_install"),
  addon_remove: desktopOnly("addon_remove"),
  addon_set_enabled: async ({ transportUrl, enabled }) => {
    for (const a of await loadAddons()) if (a.transportUrl === transportUrl) a.enabled = enabled;
  },
  addons_reorder: () => {},
  // As the backend decides it: the first profile is the main one, the lock is the account's.
  addons_editable: () => {
    const isMain = active === mainId();
    const locked = familyLocked();
    return { editable: !isKids() && (isMain || !locked), locked, isMain, mainName: profiles[0].name, mainId: mainId() };
  },
  board: async () => board(await loadAddons()),
  discover_catalogs: async () =>
    (await loadAddons()).flatMap((a) =>
      (a.manifest.catalogs as RawCatalog[])
        .filter((c) => !(c.extra ?? []).some((e) => e.isRequired && e.name !== "genre"))
        .map((c) => ({
          transportUrl: a.transportUrl,
          addonName: a.manifest.name,
          type: c.type,
          id: c.id,
          name: c.name ?? c.id,
          genres: (c.extra ?? []).find((e) => e.name === "genre")?.options ?? [],
          genreRequired: (c.extra ?? []).some((e) => e.isRequired),
          paged: (c.extra ?? []).some((e) => e.name === "skip"),
        })),
    ),
  cache_clear: () => 0,
  catalog: async ({ transportUrl, kind, id, skip, genre }) => {
    if (restsLater && isKids()) [restsLater, tmdbRests] = [false, true];
    const parts = [genre ? `genre=${encodeURIComponent(genre)}` : "", skip ? `skip=${skip}` : ""].filter(Boolean);
    const extra = parts.length ? `/${parts.join("&")}` : "";
    const r = await get<{ metas: MetaPreview[] }>(`${base(transportUrl)}/catalog/${kind}/${id}${extra}.json`);
    return r.metas.map(normalize).filter(forKids);
  },
  catalog_page: async ({ transportUrl, kind, id, skip, genre }) => {
    const parts = [genre ? `genre=${encodeURIComponent(genre)}` : "", skip ? `skip=${skip}` : ""].filter(Boolean);
    const extra = parts.length ? `/${parts.join("&")}` : "";
    const r = await get<{ metas: MetaPreview[] }>(`${base(transportUrl)}/catalog/${kind}/${id}${extra}.json`);
    return { items: r.metas.map(normalize).filter(forKids), sent: r.metas.length };
  },
  meta: async ({ kind, id }) => {
    const r = await get<{ meta: MetaPreview & { videos?: unknown[] } }>(`${base(CINEMETA)}/meta/${kind}/${encodeURIComponent(id)}.json`);
    const m = r.meta as unknown as Record<string, unknown>;
    const videos = ((m.videos as Record<string, unknown>[]) ?? []).map((v) => ({
      ...v,
      id: String(v.id),
      title: (v.title ?? v.name) as string | null,
      episode: Number(v.episode ?? v.number) || null,
      season: Number(v.season) || 0,
    }));
    if (kind !== "movie") pages.set(id, videos as unknown as Video[]);
    const list = (v: unknown) => (Array.isArray(v) ? (v as string[]) : []);
    const trailers = (Array.isArray(m.trailerStreams) ? m.trailerStreams : []) as Record<string, unknown>[];
    const trailerStreams = trailers.map((x) => ({ ytId: (x.ytId as string) ?? null, title: (x.title as string) ?? null, sources: [], subtitles: [], behaviorHints: { notWebReady: false } }));
    return { ...normalize(m as unknown as MetaPreview), cast: list(m.cast), director: list(m.director), videos, trailerStreams };
  },
  localize: ({ items, locale }) =>
    items.map((i) => (tmdbRests ? null : (MOCK_L10N[`${locale}|${i.kind}|${i.id}`] ?? {}))),
  localize_available: () => true,
  // No TMDB token in the preview: the add-on's own trailers.
  trailers: () => null,
  title_cast: ({ title, episode }) => mockCast(title, episode),
  saga: ({ title, locale }) => mockSaga(title, locale, watched, forKids),
  ...taste,
  // A stand-in person: the preview's filmography is Cinemeta's most popular titles.
  person: async ({ name }) => {
    const top = await Promise.all(
      (["movie", "series"] as const).map((type) =>
        get<{ metas: MetaPreview[] }>(`${base(CINEMETA)}/catalog/${type}/top.json`).catch(() => ({ metas: [] })),
      ),
    );
    const credits = top.flatMap((r) =>
      r.metas.slice(0, 6).map((m, i) => ({
        id: m.id,
        kind: m.type,
        tmdbId: 1000 + i,
        name: m.name,
        poster: m.poster ?? null,
        year: m.releaseInfo?.slice(0, 4) ?? null,
      })),
    );
    return {
      id: 1,
      name,
      photo: null,
      bio: `${name} is an actor and director. This biography stands in for TMDB's in the browser preview, which has no TMDB token. It started on the stage, in a small company that toured the country for six years, and moved to television with a supporting role that was meant to last two episodes and stayed for three seasons. Since then it has gone back and forth between series and films, with a preference for first-time directors, and it now runs a theatre school with two old friends from that first company.`,
      department: "Acting",
      birthday: "1970-05-04",
      deathday: null,
      placeOfBirth: "Lisbon, Portugal",
      credits,
    };
  },
  open_link: ({ url }) => {
    window.open(url, "_blank", "noopener");
  },
  app_ready: () => {},
  // `?startError=storage_damaged: …` in the address: the app that couldn't open its data.
  start_error: () => new URLSearchParams(location.search).get("startError"),
  // Two silent "links", played by the stand-in player (`mockPlayer.ts`): the second is there
  // for the failover (`tutioMock.fail()` in the console drops the one playing).
  auto_sources: ({ exclude, ahead, tooHeavy }) => {
    mockAsked(ahead);
    return mockHeights()
      .map((res) => ({
        stream: { ...(torrents ? { infoHash: `preview-${res}` } : { url: `https://example.invalid/preview-${res}.mkv` }), name: `Preview\n${res}p`, sources: [], subtitles: [], behaviorHints: { notWebReady: false } },
        addonUrl: "mock://preview",
        addonName: "Preview",
        score: 1,
        resolution: res,
        servers: [],
      }))
      .filter((c) => !(exclude ?? []).some((k) => k.includes(`preview-${c.resolution}`)) && (!tooHeavy || c.resolution < tooHeavy.lines));
  },
  addons_answer: mockAnswers,
  prefetch_sources: () => 0,
  calendar: ({ retry }) => {
    const followed = mockFollowed();
    const missing = retry ? 0 : calendarFlag === "down" ? followed.length : calendarFlag === "partial" ? 1 : 0;
    const read = followed.slice(missing);
    const episodes = read.flatMap(mockEpisodes);
    if (calendarFlag === "twice") episodes.push(...read.slice(0, 1).flatMap(mockEpisodes).map((e) => ({ ...e, metaId: "tmdb:1" })));
    // The one each series just got (yesterday or before) is new until it is seen.
    const newEpisodes = read.filter((s) => !watched.has(`${s.metaId}:1:4`)).map((s) => s.metaId);
    return { episodes, followed: followed.length, missing, newEpisodes };
  },
  source_report: ({ went }) => mockReported(went),
  source_ran: () => {},
  source_stats_clear: () => {},
  sources_health: () => (withSources ? [mockHealth()] : []),
  streams: () => 0,
  // The backend's order, short (crates/tutio-core/src/relevance.rs): the first title of each
  // kind called what was typed, else the first that opens with it; its row goes first.
  search: async ({ query }) => {
    const q = encodeURIComponent(query);
    const rows = await Promise.all(
      (["movie", "series"] as const).map(async (type) => {
        const r = await get<{ metas: MetaPreview[] }>(`${base(CINEMETA)}/catalog/${type}/top/search=${q}.json`).catch(() => null);
        return {
          catalog: { transportUrl: CINEMETA, addonName: "Cinemeta", type, id: "top", name: "Busca" },
          result: r
            ? { addonName: "Cinemeta", status: "ok" as const, data: r.metas.map(normalize).filter(forKids) }
            : { addonName: "Cinemeta", status: "err" as const, message: "request_failed" },
        };
      }),
    );
    const plain = (s: string) => s.toLowerCase().replace(/^(the|an?) /, "").replace(/[^\p{L}\p{N}]/gu, "");
    const typed = plain(query);
    const found = (r: (typeof rows)[number]) => (r.result.status === "ok" ? r.result.data : []);
    const called = rows.flatMap((r) => found(r).filter((m) => plain(m.name) === typed).slice(0, 1));
    const opens = rows.flatMap((r) => found(r).filter((m) => plain(m.name).startsWith(typed)).slice(0, 1));
    const top = called.length ? called : opens.slice(0, 1);
    const holds = (r: (typeof rows)[number]) => Number(found(r).some((m) => m.id === top[0]?.id));
    return { top, rows: rows.sort((a, b) => holds(b) - holds(a)) };
  },
  profiles_list: () => ({ profiles, active }),
  profile_create: ({ name, color, avatar }) => {
    if (isKids()) throw new Error("kids_profile");
    const made = addProfile(name, color, avatar);
    // In the language of whoever made it.
    layOver(prefsKey(made.id), { lang: languageOf() });
    return made;
  },
  profile_update: ({ id, name, color, avatar }) => {
    if (isKids()) throw new Error("kids_profile");
    if (id === mainId() && active !== id) throw new Error("main_only");
    const named = profileName(name);
    profiles = profiles.map((p) => (p.id === id ? { ...p, name: named, color, avatar } : p));
  },
  profile_delete: ({ id }) => {
    if (isKids()) throw new Error("kids_profile");
    if (id === mainId()) throw new Error("main_profile");
    if (familyLocked() && active !== id && active !== mainId()) throw new Error("main_only");
    if (active === id) use(mainId());
    put.delete(id);
    settings.delete(prefsKey(id));
    for (const key of trackers.keys()) if (key.startsWith(`${id}|`)) trackers.delete(key);
    profiles = profiles.filter((p) => p.id !== id);
  },
  kids_status: () => ({ kids: isKids(), blocked: blockedNow() }),
  // The backend's PIN rule, short: 1234 opens a locked profile, five wrong ones pause it.
  profile_switch: ({ id, pin, grownUp }) => {
    if (!find(id)) throw new Error("profile not found");
    if (pinGuard(id)) {
      if (Date.now() < pinPausedUntil) throw new Error(`pin_wait:${Math.ceil((pinPausedUntil - Date.now()) / 1000)}`);
      if (!pin) throw new Error("pin_required");
      if (pin !== "1234") {
        if (++wrongPins % 5 === 0) {
          pinPausedUntil = Date.now() + 30_000;
          throw new Error("pin_wait:30");
        }
        throw new Error("pin_wrong");
      }
      wrongPins = 0;
    } else if (isKids() && !isKids(id) && !grownUp) throw new Error("grown_up_required");
    use(id);
  },
  watch_history: () => {
    const rows = new Map<string, LibraryItem>();
    for (const mark of marks.values()) rows.set(mark.metaId, mark);
    for (const p of progress.values()) {
      if (p.positionSecs > 0 && (rows.get(p.metaId)?.addedAt ?? -1) <= p.updatedAt) {
        rows.set(p.metaId, { metaId: p.metaId, metaType: p.metaType, name: p.name, poster: p.poster, addedAt: p.updatedAt });
      }
    }
    return saved(rows.values()).sort((a, b) => b.addedAt - a.addedAt);
  },
  forget_title: ({ uid, metaId }) => {
    if (uid !== find(active)?.uid) throw new Error("viewer_changed");
    for (const [k, v] of progress) if (v.metaId === metaId) progress.delete(k);
    for (const [k, v] of marks) if (v.metaId === metaId) {
      watched.delete(k);
      marks.delete(k);
    }
    viewed.delete(metaId);
  },
  import_watchlist: ({ uid, items }) => {
    if (isKids() || uid !== find(active)?.uid) throw new Error("viewer_changed");
    const before = library.size;
    for (const item of items) if (!library.has(item.metaId)) {
      library.set(item.metaId, { ...item, addedAt: Math.floor(Date.now() / 1000) });
    }
    return library.size - before;
  },
  // The backend's rule, short (crates/tutio-core/src/store/progress.rs): where each title was left
  // last, unless it was finished or marked as seen since; the latest first.
  continue_watching: () => {
    const last = new Map<string, Progress>();
    for (const p of progress.values()) if (p.updatedAt >= (last.get(p.metaId)?.updatedAt ?? 0)) last.set(p.metaId, p);
    return [...last.values()]
      .filter((p) => p.positionSecs / p.durationSecs < FINISHED && (marks.get(p.videoId)?.addedAt ?? -1) < p.updatedAt)
      .sort((a, b) => b.updatedAt - a.updatedAt);
  },
  progress_get: ({ videoId }) => progress.get(videoId) ?? null,
  progress_save: ({ progress: p, profile, played, unmoved }) => {
    if (unmoved) return;
    const owner = profile ? profiles.find((x) => x.uid === profile)?.id : active;
    if (owner !== undefined) ownOf(owner).progress.set(p.videoId, { ...p, updatedAt: Math.floor(Date.now() / 1000) });
    view(profile, p.metaId, played?.secs);
  },
  viewing_add: ({ title, played, profile }) => view(profile, title.metaId, played.secs),
  viewing_status: () => ({ on: readObject(prefsKey()).viewing !== false, empty: !viewed.size, account: settings.has("mock.email") }),
  viewing_set: ({ on }) => {
    layOver(prefsKey(), { viewing: on ? null : false });
  },
  viewing_erase: () => viewed.clear(),
  progress_remove: ({ metaId }) => {
    for (const [k, v] of progress) if (v.metaId === metaId) progress.delete(k);
  },
  library_list: () => saved(library.values()),
  library_add: ({ metaId, metaType, name, poster }) => {
    library.set(metaId, { metaId, metaType, name, poster, addedAt: Date.now() });
  },
  library_remove: ({ metaId }) => {
    library.delete(metaId);
  },
  // The backend's list rules, short (crates/tutio-core/src/store/lists.rs).
  lists_list: () => lists.map((l) => ({ uid: l.uid, name: l.name, position: l.position, items: l.items.size })),
  list_create: ({ name }) => {
    const clean = name.trim().slice(0, 40);
    if (!clean) throw new Error("list_name_empty");
    if (lists.length >= 25) throw new Error("list_limit");
    const l = { uid: `l${Date.now()}${lists.length}`, name: clean, position: lists.length, items: new Map<string, LibraryItem>() };
    lists.push(l);
    return { uid: l.uid, name: l.name, position: l.position, items: 0 };
  },
  list_rename: ({ uid, name }) => {
    const l = lists.find((x) => x.uid === uid);
    if (!l) throw new Error("list_not_found");
    if (!name.trim()) throw new Error("list_name_empty");
    l.name = name.trim().slice(0, 40);
  },
  list_delete: ({ uid }) => {
    lists = lists.filter((x) => x.uid !== uid);
  },
  list_items: ({ uid }) => saved(lists.find((x) => x.uid === uid)?.items.values()).reverse(),
  lists_with: ({ metaId }) => lists.filter((l) => l.items.has(metaId)).map((l) => l.uid),
  list_add: ({ uid, metaId, metaType, name, poster }) => {
    const l = lists.find((x) => x.uid === uid);
    if (!l) throw new Error("list_not_found");
    l.items.set(metaId, { metaId, metaType, name, poster, addedAt: Date.now() });
  },
  list_remove: ({ uid, metaId }) => {
    lists.find((x) => x.uid === uid)?.items.delete(metaId);
  },
  watched_for: ({ metaId }) => [...watched].filter((w) => w === metaId || w.startsWith(`${metaId}:`)),
  watched_set: ({ items, seen }) => {
    for (const it of items) {
      if (seen) marks.set(it.itemId, { metaId: it.metaId, metaType: it.metaType, name: it.name, addedAt: Math.floor(Date.now() / 1000) });
      else marks.delete(it.itemId);
      if (seen) watched.add(it.itemId);
      else watched.delete(it.itemId);
    }
  },
  // The backend's rule, short (crates/tutio-core/src/seen.rs): a film by its mark, a series by the
  // episodes out, once its page was opened.
  seen_titles: () => {
    const whole = [...pages].filter(([, videos]) => {
      const out = seriesEpisodes(videos).filter((v) => !upcoming(v));
      return out.length > 0 && out.every((v) => watched.has(v.id));
    });
    return [...[...watched].filter((id) => !id.includes(":")), ...whole.map(([id]) => id)];
  },
  setting_get: ({ key }) => settings.get(key) ?? null,
  setting_set: ({ key, value }) => {
    // What the account keeps has its own ways in: its web page, a profile's preferences.
    if (key.startsWith("account.")) throw new Error(key === "account.addons_locked" ? "account_page" : "not_allowed");
    settings.set(key, value);
  },
  player_prefs_get: () => ({ ...only(readObject("player"), false), ...only(readObject(prefsKey()), true) }),
  player_prefs_set: ({ changes }) => {
    layOver(prefsKey(), only(changes as Saved, true));
    layOver("player", only(changes as Saved, false));
  },
  language_get: () => languageOf(),
  language_set: ({ language }) => {
    // The backend's rule: a kids profile keeps its language (R-PROF-10).
    if (isKids() && languageOf() !== language) throw new Error("kids_profile");
    layOver(prefsKey(), { lang: language });
  },
  import_origins: () => ({
    nuvio: [
      { name: "Felipe", addons: 8, library: 0, progress: 15, watched: 86 },
      { name: "Ana", addons: 8, library: 0, progress: 0, watched: 0 },
    ],
  }),
  import_nuvio: imported,
  import_stremio: imported,
  backup_export: exportBackup,
  backup_import: ({ json }) => restoreBackup(json),
  subs_remember: () => {},
  play: ({ request }) => mockPlay(request.resumeAt),
  player_command: ({ args }) => mockCommand(args),
  player_set: ({ name, value }) => mockSet(name, value),
  player_stop: () => mockLetGo(),
  player_stats: () => mockStats(),
  preload: ({ stream, videoId }) => mockPreload(stream, videoId),
  torrent_stats: () => null,
  torrent_rest: () => mockTorrent("rest"),
  torrent_resume: () => mockTorrent("resume"),
  skip_segments: ({ kind, chapters, duration }) => mockSkipSegments(kind, chapters, duration),
  sync_status: () => ({
    available: true,
    email: settings.get("mock.email") ?? null,
    lastSync: null,
    error: refused ? "session_not_found" : null,
    needsSignIn: refused && settings.has("mock.email"),
    pending: false,
  }),
  // A code "arrives" by email: 123456.
  sync_sign_up: () => null,
  sync_request_reset: () => {},
  sync_confirm_sign_up: ({ email, code }) => {
    checkCode(code);
    return signIn(email);
  },
  sync_reset_password: ({ email, code }) => {
    checkCode(code);
    return signIn(email);
  },
  sync_sign_in: ({ email }) => signIn(email),
  sync_request_code: () => {},
  sync_sign_in_code: ({ email, code }) => {
    checkCode(code);
    return signIn(email);
  },
  sync_sign_out: ({ defaultName, force, keep }) => {
    if (refused && !force && !keep) throw new Error("sync_unsent");
    settings.delete("mock.email");
    if (keep) {
      // PINs and kids marks are the account's.
      profiles = profiles.map((p) => ({ ...p, locked: false, kids: false }));
    } else {
      // What the account held leaves the device, which starts again with one profile.
      put.clear();
      trackers.clear();
      profiles = [{ id: 1, uid: "own", name: defaultName?.trim() || "Me", color: "#8CA0C8", avatar: null, position: 0 }];
      active = 1;
      ({ library, lists, marks, watched, progress, viewed } = nothing());
      tell("addons-changed");
    }
    tell("sync-changed");
    return !!keep;
  },
  sync_now: () => ({ pulled: 0, pushed: 0 }),
  sync_configure: desktopOnly("sync_configure"),
  trackers_status: () =>
    isKids()
      ? []
      : (["trakt", "simkl"] as const).filter((s) => s !== "trakt" || !noTrakt).map((service) => {
          const c = trackers.get(trackerKey(service));
          return {
            service,
            connected: !!c,
            user: c?.user ?? null,
            needsReconnect: c?.needsReconnect ?? false,
            importedAt: c?.importedAt ?? null,
            leftOut: c?.leftOut ?? 0,
            connecting: trackerPolls.has(trackerKey(service)) ? mockCode(service) : null,
          };
        }),
  tracker_connect: ({ service }) => {
    if (isKids()) throw new Error("kids_profile");
    trackerPolls.set(trackerKey(service), 0);
    return mockCode(service);
  },
  tracker_poll: async ({ service }) => {
    const key = trackerKey(service);
    const polls = trackerPolls.get(key);
    if (polls === undefined) return "expired";
    trackerPolls.set(key, polls + 1);
    if (polls === 0) throw new Error("network_offline");
    if (polls === 1) return "pending";
    await wait(500);
    trackerPolls.delete(key);
    trackers.set(key, { user: TRACKER_USERS[service] ?? null, needsReconnect: false, importedAt: null, leftOut: 0 });
    return "connected";
  },
  tracker_cancel: ({ service }) => {
    trackerPolls.delete(trackerKey(service));
  },
  tracker_import: async ({ service }) => {
    const c = trackers.get(trackerKey(service));
    if (!c) throw new Error("tracker_not_connected");
    await wait(2000);
    c.importedAt = Math.floor(Date.now() / 1000);
    c.leftOut = fullHistory ? 4210 : 0;
    tell("sync-changed");
    return { watched: 12, progress: 2, leftOut: c.leftOut };
  },
  tracker_disconnect: ({ service }) => {
    trackers.delete(trackerKey(service));
  },
  // `?update` in the address: a newer version is ready (`?update=permission`, `=confirm`,
  // `=autoblocker`, `=space`, `=incompatible`, `=unverified`, `=retry`: Android's blocked
  // states; `=none`: nothing newer), to see Settings' update section in the browser. `?mobile&update=notice`: one that
  // has waited for a tap for days, to see the home page's notice.
  update_status: () => mockUpdate(),
  update_check: async () => {
    await wait(1200);
    return mockUpdate();
  },
  update_apply: async () => {
    await wait(800);
    throw new Error("browser preview cannot install updates");
  },
  update_hold: () => {},
  update_notice: () => {
    const notice = new URLSearchParams(location.search).get("update") === "notice";
    return {
      requested: false,
      waitingSince: notice ? Date.now() - 4 * 86_400_000 : null,
      waitingVersion: notice ? mockUpdate().ready : null,
    };
  },
  device_insets: () => ({ top: 0, bottom: 0, left: 0, right: 0 }),
  discord_available: () => true,
  screens: () => [
    { name: "Living room TV", hdr: true, on: false, nits: 800, gains: true, adapts: true },
    { name: "Desk monitor", hdr: true, on: false, nits: 248, gains: false, adapts: true },
    { name: "", hdr: false, on: false, nits: null, gains: false, adapts: false },
  ],
  discord_presence: () => {},
  addon_links_on: () => linksOn,
  addon_links_set: ({ on }) => {
    changeAddons();
    linksOn = on;
  },
  addon_link_take: () => {
    const waiting = linkWaiting;
    linkWaiting = null;
    if (waiting) changeAddons();
    return waiting;
  },
  media_controls: () => {},
};

// `?nocast` in the first address: TMDB can't be asked about who is in a title (no token, down,
// or a title it doesn't know), to see the title page and the player without it.
const noCast = typeof location !== "undefined" && new URLSearchParams(location.search).has("nocast");

/** Invented people, with the app's own portraits for photos; some have none, or a long name. */
const EXTRAS: [name: string, character: string | null, avatar: string | null][] = [
  ["Marina Duarte", "Inspector Helena Prado", "a05"],
  ["Maximiliana Vasconcelos de Albuquerque", "The Commander of the Northern Garrison", null],
  ["Jo Li", "Kit", "a11"],
  ["Daniel Okonkwo-Fitzgerald", "Dr. Samuel Ashworth-Whitmore", "a16"],
  ["Ingrid Solheim", null, "a22"],
  ["Tomás Arriaga", "The Ferryman", null],
  ["Yuki Tanabe", "Rin", "a25"],
  ["Bartholomew Kingsley", "Old Barnaby", "a31"],
  ["Aïcha Benali", "Nadia", "a37"],
  ["Pavel Novotný", "Sergeant Dvořák", null],
  ["Grace Mbeki", "The Judge", "a40"],
];

/** Who is in a title, as the backend answers it: its add-on's names first, then invented people. */
async function mockCast(title: { kind: string; id: string }, episode: EpisodeRef | null): Promise<TitleCast | null> {
  if (noCast || (title.kind !== "movie" && title.kind !== "series")) return null;
  const { meta } = await get<{ meta: { cast?: unknown } }>(`${base(CINEMETA)}/meta/${title.kind}/${encodeURIComponent(title.id)}.json`);
  const own = Array.isArray(meta?.cast) ? (meta.cast as string[]) : [];
  const roles = ["Alex Moreau", "Captain Wren", "Theodora Vance", "Silas"];
  const people = [
    ...own.map((name, i): (typeof EXTRAS)[number] => [name, roles[i % roles.length], `a0${(i % 9) + 1}`]),
    ...EXTRAS,
  ].map(([name, character, avatar], i) => ({ id: 9000 + i, name, character, photo: avatar && `/avatars/${avatar}.webp` }));
  await wait(250);
  const inSeason = !!episode && episode.season > 0;
  const guests = inSeason && episode.released ? people.splice(-4, 3) : [];
  return { guests, cast: people, of: inSeason ? "season" : "title" };
}

/** The series the profile follows, as the backend reads them: its library's and Continue watching's. */
function mockFollowed() {
  const found = new Map<string, { metaId: string; metaType: string; name: string; poster?: string | null }>();
  for (const i of library.values()) if (i.metaType === "series") found.set(i.metaId, i);
  for (const p of progress.values()) if (p.metaType === "series" && !found.has(p.metaId)) found.set(p.metaId, p);
  return [...found.values()];
}

/** Stand-in episodes around today (the preview reads no real air dates): each followed series
 * has one that just came out and two coming up. */
function mockEpisodes(s: { metaId: string; metaType: string; name: string; poster?: string | null }, i: number): CalendarEpisode[] {
  const day = (d: number) => localKey(new Date(Date.now() + d * 86_400_000));
  return [-(i + 1), i * 2 + 1, i * 3 + 8].map((d, n) => ({
    metaId: s.metaId,
    metaType: s.metaType,
    name: s.name,
    poster: s.poster ?? null,
    videoId: `${s.metaId}:1:${n + 4}`,
    season: 1,
    episode: n + 4,
    title: `Chapter ${n + 4}`,
    released: day(d),
    releasedAt: Math.floor(Date.parse(day(d)) / 1000),
    seen: watched.has(`${s.metaId}:1:${n + 4}`),
  }));
}

function mockUpdate(): RetOf<"update_status"> {
  const flag = new URLSearchParams(location.search).get("update");
  const states = [
    "permission",
    "autoblocker",
    "restricted",
    "confirm",
    "retry",
    "space",
    "incompatible",
    "device",
    "unverified",
  ] as const;
  const blocked = flag === "notice" ? "confirm" : (states.find((s) => s === flag) ?? null);
  return {
    supported: flag !== null,
    busy: null,
    progress: null,
    ready: flag !== null && flag !== "none" ? "1.2.2026" : null,
    upToDate: flag === null || flag === "none",
    error: null,
    blocked,
    checkedAt: Math.floor(Date.now() / 1000),
  };
}

// `?fail=library_add,setting_set:ui` in the first address: those commands fail (a
// setting only for that key), to see and test how the screens tell a failed save. Read once:
// moving between pages drops the query.
const failing = new Set(
  (typeof location !== "undefined" ? (new URLSearchParams(location.search).get("fail") ?? "") : "").split(",").filter(Boolean),
);
// `tutioMock.works("library_list")` in the console: that one stops failing, to try again.
Object.assign((globalThis as { tutioMock?: object }).tutioMock ?? {}, { works: (cmd: string) => failing.delete(cmd) });

export async function mockInvoke<K extends CommandName>(cmd: K, ...args: ArgsOf<K> extends void ? [] : [ArgsOf<K>]): Promise<RetOf<K>> {
  const key = (args[0] as { key?: unknown } | undefined)?.key;
  if (failing.has(cmd) || (typeof key === "string" && failing.has(`${cmd}:${key}`))) {
    throw new Error(`mock_failure: ${cmd}`);
  }
  const run = handlers[cmd] as (a: ArgsOf<K> | undefined) => Promise<RetOf<K>> | RetOf<K>;
  return run(args[0]);
}

/** Seeds a "continue watching" entry so that row can be reviewed in the browser. */
export async function seedPreview() {
  // Screens are reviewed as a returning user: no welcome screen, and an add-on with videos.
  // Set before any await: the first command must already see it.
  withSources = typeof location === "undefined" || !location.search.includes("nosource");
  settings.set("welcome_done", "1");
  const r = await get<{ metas: MetaPreview[] }>(`${base(CINEMETA)}/catalog/series/top.json`);
  for (const m of r.metas.slice(0, 3)) {
    progress.set(`${m.id}:1:3`, {
      videoId: `${m.id}:1:3`,
      metaId: m.id,
      metaType: "series",
      name: m.name,
      poster: m.poster,
      background: m.background,
      positionSecs: 900,
      durationSecs: 2700,
      updatedAt: 0,
    });
    viewed.set(m.id, 900);
  }
}
