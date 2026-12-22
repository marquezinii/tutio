// The browser preview's "For you" (mock.ts): a small stand-in for the core's taste (`taste`,
// `for_you.rs`), good enough to judge the page with real titles. It suggests Cinemeta's popular
// ones that share genres or people with what the preview profile "watched", and says why.
import type { ForYou, MetaPreview, Match, Reason, SuggestionRow, TasteMark } from "./types";

type Raw = MetaPreview & { cast?: string[] };
type Seed = Raw & { how: "finished" | "watched" | "episodes" | "liked"; episodes: number };

const title = (
  id: string,
  type: string,
  name: string,
  year: string,
  genres: string[],
  cast: string[],
  how: Seed["how"],
  episodes = 0,
): Seed => ({
  id,
  type,
  name,
  releaseInfo: year,
  genres,
  cast,
  how,
  episodes,
  poster: `https://images.metahub.space/poster/small/${id}/img`,
});

// What the returning user of `?seed` watched before today.
const HISTORY: Seed[] = [
  title("tt5753856", "series", "Dark", "2017", ["Crime", "Drama", "Mystery"], ["Louis Hofmann"], "finished", 26),
  title("tt2707408", "series", "Narcos", "2015", ["Biography", "Crime", "Drama"], ["Pedro Pascal", "Wagner Moura"], "episodes", 18),
  title("tt3581920", "series", "The Last of Us", "2023", ["Action", "Adventure", "Drama"], ["Pedro Pascal", "Bella Ramsey"], "watched", 9),
  title("tt5290382", "series", "Mindhunter", "2017", ["Crime", "Drama", "Mystery"], ["Jonathan Groff"], "finished", 19),
  title("tt2356777", "series", "True Detective", "2014", ["Crime", "Drama", "Mystery"], ["Matthew McConaughey"], "finished", 8),
  title("tt6751668", "movie", "Parasite", "2019", ["Drama", "Thriller"], ["Song Kang-ho"], "finished"),
];

export interface MockWorld {
  /** The profile in use, and whether it is a kids one. */
  profile: () => number;
  forKids: (m: MetaPreview) => boolean;
  isKids: () => boolean;
  /** Why the kids profile can be shown nothing (`?kidsblocked`). */
  blocked: () => ForYou["blocked"];
  /** Ids in the library, in progress or seen: never suggested. */
  known: () => Set<string>;
  /** Whether an add-on with catalogs is installed. */
  hasCatalogs: () => Promise<boolean>;
  /** Cinemeta's list of a kind, by genre, as it sends it. */
  list: (type: string, genre?: string) => Promise<Raw[]>;
  /** Only with `?seed`. */
  returning: () => boolean;
}

export function mockForYou(world: MockWorld) {
  const said = new Map<number, Map<string, TasteMark & { raw?: Raw }>>();
  const mine = () => {
    const p = world.profile();
    if (!said.has(p)) said.set(p, new Map());
    return said.get(p)!;
  };
  const cards = new Map<string, Raw>();
  // As the backend keeps it: gathered on the first look, by profile.
  const pools = new Map<number, Raw[]>();

  async function gather(genres: string[]): Promise<Raw[]> {
    const asks = ["movie", "series"].flatMap((type) => [undefined, ...genres].map((g) => world.list(type, g)));
    const lists = await Promise.allSettled(asks);
    if (lists.every((l) => l.status === "rejected")) throw new Error("offline");
    const pool = new Map<string, Raw>();
    for (const l of lists) if (l.status === "fulfilled") for (const m of l.value) if (!pool.has(m.id)) pool.set(m.id, m);
    for (const m of pool.values()) cards.set(m.id, m);
    return [...pool.values()];
  }

  const seeds = (): Seed[] => {
    const liked = [...mine().values()]
      .filter((m) => m.opinion === "like" && m.raw)
      .map((m): Seed => ({ ...m.raw!, how: "liked", episodes: 0 }));
    const history = world.returning() && world.profile() === 1 ? HISTORY : [];
    return [...history, ...liked].filter(world.forKids);
  };
  const shares = (a: Raw, b: Raw) => a.genres.filter((g) => b.genres.includes(g) && g !== "Drama");
  const why = (s: Seed): Reason => ({
    why: "title",
    how: s.how,
    id: s.id,
    type: s.type,
    name: s.name,
    poster: s.poster ?? null,
    episodes: s.episodes,
  });

  function build(pool: Raw[]): ForYou {
    const from = seeds();
    const knows = from.length < 2 ? "cold" : from.length < 6 ? "thin" : "enough";
    const page: ForYou = {
      knows,
      known: from.length,
      best: [],
      rows: [],
      stale: pool.length || knows === "cold" ? null : "never",
      offline: false,
      noCatalogs: false,
      kids: world.isKids(),
      blocked: null,
    };
    if (knows === "cold") return page;
    const taken = new Set([...world.known(), ...mine().keys(), ...from.map((s) => s.id)]);
    const year = String(new Date().getFullYear());
    const free = pool.filter((m) => !taken.has(m.id) && world.forKids(m) && (m.releaseInfo ?? "0").slice(0, 4) <= year);
    const used = new Set<string>();
    const rows: SuggestionRow[] = [];
    // What the note says holds for the row: genres of the seed most of its titles have.
    const row = (reason: Reason, genres: string[], keep: (m: Raw) => boolean, min: number) => {
      const items = free.filter((m) => !used.has(m.id) && keep(m)).slice(0, 18);
      if (items.length < min) return;
      items.forEach((m) => used.add(m.id));
      const most = genres.filter(
        (g) => g !== "Drama" && items.filter((m) => m.genres.includes(g)).length >= items.length * 0.7,
      );
      rows.push({ reason, shares: most.slice(0, 2), items });
    };
    const alike = (s: Seed) => (m: Raw) => shares(s, m).length >= Math.min(2, s.genres.filter((g) => g !== "Drama").length);

    const [first, ...others] = from;
    row(why(first), first.genres, alike(first), 3);
    // Somebody in two of them.
    const seen = new Map<string, Seed[]>();
    for (const s of from) for (const p of s.cast ?? []) seen.set(p, [...(seen.get(p) ?? []), s]);
    const [person, where] = [...seen].find(([, list]) => list.length > 1) ?? [];
    if (person && where)
      row({ why: "person", name: person, directs: false, titles: where }, [], (m) => !!m.cast?.includes(person), 2);
    const crime = from.filter((s) => s.type === "series" && s.genres.includes("Crime"));
    if (crime.length >= 3)
      row(
        { why: "genre", genre: "Crime", type: "series", decade: 2010, finished: false, count: crime.length },
        [],
        (m) => m.type === "series" && m.genres.includes("Crime") && (m.releaseInfo ?? "").startsWith("201"),
        4,
      );
    for (const s of others) {
      if (rows.length === 5) break;
      row(why(s), s.genres, alike(s), 5);
    }
    if (knows === "thin") row({ why: "popular" }, [], () => true, 3);
    page.best = rows
      .filter((r) => r.reason.why !== "popular")
      .flatMap((r): Match[] => {
        const meta = r.items.find((m) => m.background) ?? r.items[0];
        return [{ meta, reason: r.reason, shares: r.shares }];
      });
    // As in the core: the row under the opening doesn't repeat its reason.
    rows.unshift(...rows.splice(0, 2).reverse());
    page.rows = rows;
    return page;
  }

  return {
    for_you: async ({ refresh }: { refresh: boolean }): Promise<ForYou> => {
      const p = world.profile();
      const blocked = world.blocked();
      if (blocked) return { ...build([]), knows: "cold", known: 0, best: [], rows: [], blocked };
      if (!(await world.hasCatalogs())) return { ...build([]), stale: null, noCatalogs: true };
      if (refresh && seeds().length >= 2) {
        const genres = [...new Set(seeds().flatMap((s) => s.genres))].filter((g) => g !== "Drama").slice(0, 4);
        const pool = await gather(world.isKids() ? ["Animation", "Family"] : genres).catch(() => null);
        if (pool) pools.set(p, pool);
        else return { ...build(pools.get(p) ?? []), offline: true };
      }
      return build(pools.get(p) ?? []);
    },
    taste_starters: async (): Promise<MetaPreview[]> => {
      if (world.blocked()) return [];
      const genres = world.isKids()
        ? ["Animation", "Family"]
        : ["Crime", "Comedy", "Animation", "Horror", "Romance", "Sci-Fi", "Documentary"];
      const lists = await Promise.all(
        genres.map((g, i) => world.list(i % 2 ? "movie" : "series", g).catch(() => [] as Raw[])),
      );
      const out = new Map<string, Raw>();
      for (let i = 0; i < 8; i++)
        for (const l of lists) {
          const m = l.filter(world.forKids)[i];
          if (m && mine().get(m.id)?.opinion !== "notInterested") out.set(m.id, m);
        }
      for (const m of out.values()) cards.set(m.id, m);
      return [...out.values()].slice(0, 30);
    },
    // As the core's: a kids profile gets the marks it may see.
    taste_marks: (): TasteMark[] =>
      [...mine().values()].filter((m) => !world.isKids() || (!world.blocked() && !!m.raw && world.forKids(m.raw))).map(({ raw: _, ...m }) => m).sort((a, b) => b.markedAt - a.markedAt),
    taste_mark: ({ mark }: { mark: TasteMark }) => {
      mine().set(mark.metaId, { ...mark, markedAt: Math.floor(Date.now() / 1000), raw: cards.get(mark.metaId) });
    },
    taste_unmark: ({ metaId }: { metaId: string }) => {
      mine().delete(metaId);
    },
  };
}
