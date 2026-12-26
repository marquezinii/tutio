// What the search page shows of an answer: the kinds of title there are, and what is left of
// the top result and the rows once one is picked. The order is the backend's (R-DESC-4). And what
// the profile keeps by those words (R-DESC-14).
import { rowKey, typeRank } from "./catalogs";
import type { SearchResults } from "./commands";
import { shownTitles } from "./libraryView";
import { outcome } from "./outcome";
import type { CatalogRef, LibraryItem, MetaPreview } from "./types";

/** One add-on's list of results; `key` tells it apart from the others on the page. */
export interface ResultRow {
  key: string;
  catalog: CatalogRef;
  items: MetaPreview[];
}

/** `nobody`: no add-on has a catalog that searches, so nothing was asked. `failed`: none of
 * the ones asked answered, which isn't "nothing found". */
export interface Answer {
  /** What was asked for. */
  query: string;
  state: "found" | "empty" | "failed" | "nobody";
  top: MetaPreview[];
  rows: ResultRow[];
  /** Asked but never answered, beside others that did: one catalog of each add-on. */
  failed: CatalogRef[];
}

/** The backend's answer (null: the search itself failed) as the page keeps it. */
export function toAnswer(query: string, results: SearchResults | null): Answer {
  if (!results) return { query, state: "failed", top: [], rows: [], failed: [] };
  const seen = new Map<string, number>();
  const rows: ResultRow[] = [];
  const failed = new Map<string, CatalogRef>();
  for (const { catalog, result } of results.rows) {
    if (result.status !== "ok") failed.set(catalog.transportUrl, catalog);
    if (result.status !== "ok" || result.data.length === 0) continue;
    // An add-on may list the same catalog twice.
    const key = rowKey(catalog);
    const n = seen.get(key) ?? 0;
    seen.set(key, n + 1);
    rows.push({ key: `${key}|${n}`, catalog, items: result.data });
  }
  const state = results.rows.length === 0 ? "nobody" : outcome(results.rows.map((r) => r.result));
  // With no answer at all, the state says it.
  return { query, state, top: results.top, rows, failed: state === "failed" ? [] : [...failed.values()] };
}

/** The kinds of title in the rows, always in the same order: the choices don't trade places
 * as the person types. */
export function kindsOf(rows: ResultRow[]): string[] {
  return [...new Set(rows.map((r) => r.catalog.type))].sort((a, b) => typeRank(a) - typeRank(b));
}

/** The answer with only one kind of title (`""`: all of them). A kind the answer doesn't have
 * shows everything, so a letter more or less never leaves the page blank. */
export function ofKind(answer: Answer, kind: string): { kind: string; top: MetaPreview[]; rows: ResultRow[] } {
  if (!kind || !answer.rows.some((r) => r.catalog.type === kind)) return { kind: "", top: answer.top, rows: answer.rows };
  return {
    kind,
    top: answer.top.filter((m) => m.type === kind),
    rows: answer.rows.filter((r) => r.catalog.type === kind),
  };
}

/** The most titles of its own the page shows beside an answer. */
const MAX_SAVED = 24;

/** The titles of the library and the watch history (`own`) that go by the words of `answer` and
 * that no catalog brought. By the answer's words, not the ones being typed: they change together
 * with the rows, not at each letter. */
export function savedMatches(
  own: LibraryItem[],
  answer: Answer,
  kind: string,
  names: { nameOf: (item: LibraryItem) => string; locale: string },
): LibraryItem[] {
  const found = new Set(answer.rows.flatMap((r) => r.items.map((m) => m.id)));
  const wanted = { query: answer.query, kind: ofKind(answer, kind).kind || "all", seen: "all", sort: "recent" } as const;
  return shownTitles(own, { ...names, ...wanted, isSeen: () => false })
    .filter((i) => !found.has(i.metaId))
    .slice(0, MAX_SAVED);
}
