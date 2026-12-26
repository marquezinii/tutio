// What the search page shows of an answer: the kinds of title there are, and what is left of
// the top result and the rows once one is picked. The order is the backend's (R-DESC-4).
import { rowKey, typeRank } from "./catalogs";
import type { SearchResults } from "./commands";
import { outcome } from "./outcome";
import type { CatalogRef, MetaPreview } from "./types";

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
