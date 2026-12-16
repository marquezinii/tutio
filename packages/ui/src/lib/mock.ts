// Dev-only stand-in for the Rust backend, used when the UI runs in a plain browser
// (`pnpm dev` without Tauri). It talks to Cinemeta directly so screens can be designed
// and reviewed with real artwork. Never bundled in production builds.
import type { Addon, CatalogRef, LibraryItem, Manifest, MetaPreview, Profile, Progress } from "./types";

const CINEMETA = "https://v3-cinemeta.strem.io/manifest.json";
const base = (u: string) => u.replace(/\/manifest\.json$/, "");
const get = async <T>(url: string): Promise<T> => {
  const r = await fetch(url);
  if (!r.ok) throw new Error(`HTTP ${r.status} for ${url}`);
  return r.json() as Promise<T>;
};

type RawCatalog = Manifest["catalogs"][number] & { extra?: { name: string; isRequired?: boolean; options?: string[] }[] };
let addons: Promise<Addon[]> | null = null;
const loadAddons = () =>
  (addons ??= get<Manifest>(CINEMETA).then((manifest) => [{ transportUrl: CINEMETA, manifest, enabled: true }]));

const library = new Map<string, LibraryItem>();
const watched = new Set<string>();
const settings = new Map<string, string>();
let profiles: Profile[] = [
  { id: 1, uid: "a", name: "Felipe", color: "#8CB476", avatar: "a02", position: 0 },
  { id: 2, uid: "b", name: "Ana", color: "#C88CB4", avatar: "a14", position: 1 },
  { id: 3, uid: "c", name: "Clarissa", color: "#D4A65A", avatar: "a29", position: 2 },
  { id: 4, uid: "d", name: "Nilson", color: "#6FB7B7", avatar: null, position: 3 },
];
let active = 1;
const progress = new Map<string, Progress>();

function board(list: Addon[]): CatalogRef[] {
  return list.flatMap((a) =>
    (a.manifest.catalogs as RawCatalog[])
      .filter((c) => !(c.extra ?? []).some((e) => e.isRequired))
      .map((c) => ({ transportUrl: a.transportUrl, addonName: a.manifest.name, type: c.type, id: c.id, name: c.name ?? c.id })),
  );
}

const normalize = (m: MetaPreview & { genre?: string[] }) => ({ ...m, genres: m.genres ?? m.genre ?? [] });

export async function mockInvoke(cmd: string, args: Record<string, unknown> = {}): Promise<unknown> {
  const list = await loadAddons();
  switch (cmd) {
    case "addons_list":
      return list;
    case "board":
      return board(list);
    case "discover_catalogs":
      return list.flatMap((a) =>
        (a.manifest.catalogs as (RawCatalog & { extra?: { name: string; isRequired?: boolean; options?: string[] }[] })[])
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
      );
    case "cache_clear":
      return 0;
    case "catalog": {
      const parts = [args.genre ? `genre=${encodeURIComponent(String(args.genre))}` : "", args.skip ? `skip=${args.skip}` : ""].filter(Boolean);
      const skip = parts.length ? `/${parts.join("&")}` : "";
      const r = await get<{ metas: MetaPreview[] }>(`${base(String(args.transportUrl))}/catalog/${args.kind}/${args.id}${skip}.json`);
      return r.metas.map(normalize);
    }
    case "meta": {
      const r = await get<{ meta: MetaPreview & { videos?: unknown[] } }>(`${base(CINEMETA)}/meta/${args.kind}/${encodeURIComponent(String(args.id))}.json`);
      const m = r.meta as unknown as Record<string, unknown>;
      const videos = ((m.videos as Record<string, unknown>[]) ?? []).map((v) => ({
        ...v,
        title: v.title ?? v.name,
        episode: Number(v.episode ?? v.number) || null,
        season: Number(v.season) || 0,
      }));
      const list = (v: unknown) => (Array.isArray(v) ? v : []);
      return { ...normalize(m as unknown as MetaPreview), cast: list(m.cast), director: list(m.director), videos };
    }
    case "streams":
      return 0;
    case "auto_sources":
      return [];
    case "source_report":
    case "source_stats_clear":
      return null;
    case "addons_editable":
      return { editable: true, locked: false, isOwner: true, ownerName: "Principal", ownerId: 1 };
    case "search": {
      const q = encodeURIComponent(String(args.query));
      const rows = await Promise.all(
        (["movie", "series"] as const).map(async (type) => {
          const r = await get<{ metas: MetaPreview[] }>(`${base(CINEMETA)}/catalog/${type}/top/search=${q}.json`).catch(() => ({ metas: [] }));
          return {
            catalog: { transportUrl: CINEMETA, addonName: "Cinemeta", type, id: "top", name: "Busca" },
            result: { addonId: "cinemeta", addonName: "Cinemeta", status: "ok", data: r.metas.map(normalize) },
          };
        }),
      );
      return rows;
    }
    case "continue_watching":
      return [...progress.values()];
    case "progress_get":
      return progress.get(String(args.videoId)) ?? null;
    case "progress_save": {
      const p = args.progress as Progress;
      progress.set(p.videoId, p);
      return null;
    }
    case "library_list":
      return [...library.values()];
    case "library_add":
      library.set(String(args.metaId), {
        metaId: String(args.metaId),
        metaType: String(args.metaType),
        name: String(args.name),
        poster: (args.poster as string) ?? null,
        addedAt: Date.now(),
      });
      return null;
    case "library_remove":
      library.delete(String(args.metaId));
      return null;
    case "profiles_list":
      return { profiles, active };
    case "profile_switch":
      active = Number(args.id);
      return null;
    case "profile_create": {
      const p = { id: Date.now(), uid: String(Date.now()), name: String(args.name), color: String(args.color), avatar: (args.avatar as string) ?? null, position: profiles.length };
      profiles = [...profiles, p];
      return p;
    }
    case "profile_update":
      profiles = profiles.map((p) => (p.id === args.id ? { ...p, name: String(args.name), color: String(args.color), avatar: (args.avatar as string) ?? null } : p));
      return null;
    case "profile_delete":
      profiles = profiles.filter((p) => p.id !== args.id);
      return null;
    case "watched_for":
      return [...watched].filter((w) => w === args.metaId || w.startsWith(`${args.metaId}:`));
    case "watched_set":
      for (const it of args.items as { itemId: string }[]) {
        if (args.seen) watched.add(it.itemId);
        else watched.delete(it.itemId);
      }
      return null;
    case "progress_remove":
      for (const [k, v] of progress) if (v.metaId === args.metaId) progress.delete(k);
      return null;
    case "setting_get":
      return settings.get(String(args.key)) ?? null;
    case "setting_set":
      settings.set(String(args.key), String(args.value));
      return null;
    case "subs_remember":
      return null;
    case "addon_set_enabled":
      for (const a of list) if (a.transportUrl === args.transportUrl) a.enabled = Boolean(args.enabled);
      return null;
    case "addons_reorder":
      return null;
    case "sync_status":
      return { available: true, email: settings.get("mock.email") ?? null, lastSync: null, error: null };
    case "sync_request_reset":
    case "sync_sign_up":
      // A code "arrives" by email: 123456.
      return null;
    case "sync_reset_password":
    case "sync_confirm_sign_up":
      if (String(args.code).trim() !== "123456") throw new Error("sync_code_invalid");
    // falls through: a right code signs in
    case "sync_sign_in":
      settings.set("mock.email", String(args.email));
      return { available: true, email: String(args.email), lastSync: Math.floor(Date.now() / 1000), error: null };
    case "sync_sign_out":
      settings.delete("mock.email");
      return null;
    case "sync_now":
      return { pulled: 0, pushed: 0 };
    case "update_check":
      return location.search.includes("update") ? { version: "0.2.0", currentVersion: "0.1.0", notes: null } : null;
    case "update_install":
      await new Promise((r) => setTimeout(r, 4000));
      throw new Error("browser preview cannot install updates");
    case "import_sources":
      return { nuvio: [{ name: "Felipe", addons: 8, library: 0, progress: 15, watched: 86 }, { name: "Ana", addons: 8, library: 0, progress: 0, watched: 0 }] };
    case "import_nuvio":
    case "import_stremio":
      await new Promise((r) => setTimeout(r, 900));
      return { profiles: [{ name: "Felipe", library: 0, progress: 15, watched: 86 }], addonsAdded: 7, addonsFailed: ["exemplo.com"] };
    default:
      throw new Error(`"${cmd}" needs the desktop app (browser preview)`);
  }
}

/** Seeds a "continue watching" entry so that row can be reviewed in the browser. */
export async function seedPreview() {
  // Screens are reviewed as a returning user: no welcome screen.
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
  }
}
