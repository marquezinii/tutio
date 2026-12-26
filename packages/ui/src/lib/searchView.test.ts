import { describe, expect, it } from "vitest";
import type { SearchResults, SearchRow } from "./commands";
import { kindsOf, ofKind, savedMatches, toAnswer } from "./searchView";
import type { LibraryItem, MetaPreview } from "./types";

const title = (type: string, id: string): MetaPreview => ({ id, type, name: id, genres: [] });

function row(type: string, ids: string[] | null, id = "top"): SearchRow {
  const addon = { addonName: "A" };
  return {
    catalog: { transportUrl: "https://a/manifest.json", addonName: "A", type, id, name: "Search" },
    result: ids ? { ...addon, status: "ok", data: ids.map((i) => title(type, i)) } : { ...addon, status: "err", message: "down" },
  };
}
const results = (rows: SearchRow[], top: MetaPreview[] = []): SearchResults => ({ top, rows });

describe("a search's answer", () => {
  it("keeps_the_backends_order_and_drops_empty_rows", () => {
    const a = toAnswer("dark", results([row("series", ["s1"]), row("movie", []), row("movie", ["m1"], "other"), row("anime", null)]));
    expect(a.state).toBe("found");
    expect(a.rows.map((r) => r.catalog.type)).toEqual(["series", "movie"]);
  });

  it("tells_nothing_found_from_out_of_reach_and_from_nobody_to_ask", () => {
    expect(toAnswer("x", results([row("movie", []), row("series", null)])).state).toBe("empty");
    expect(toAnswer("x", results([row("movie", null), row("series", null)])).state).toBe("failed");
    expect(toAnswer("x", null).state).toBe("failed");
    expect(toAnswer("x", results([])).state).toBe("nobody");
  });

  // A dead add-on with five search catalogs is one line, not five.
  it("says_once_per_addon_that_some_of_it_never_answered", () => {
    const other = row("movie", null);
    other.catalog = { ...other.catalog, transportUrl: "https://b/manifest.json", addonName: "B" };
    const a = toAnswer("dark", results([row("movie", ["m1"]), row("series", null), row("anime", null), other]));
    expect(a.state).toBe("found");
    expect(a.failed.map((c) => c.addonName)).toEqual(["A", "B"]);
    expect(toAnswer("x", results([row("movie", []), row("series", null)])).failed).toHaveLength(1);
    // Nobody answered: the page says so whole.
    expect(toAnswer("x", results([row("movie", null)])).failed).toEqual([]);
    expect(toAnswer("x", results([row("movie", ["m1"]), row("series", [])])).failed).toEqual([]);
  });

  it("gives_every_row_its_own_key_even_when_an_addon_repeats_a_catalog", () => {
    const a = toAnswer("x", results([row("movie", ["1"]), row("movie", ["2"])]));
    expect(new Set(a.rows.map((r) => r.key)).size).toBe(2);
  });
});

describe("one kind of title", () => {
  const answer = toAnswer("x", results([row("series", ["s1"]), row("channel", ["c1"]), row("movie", ["m1"])], [title("series", "s1"), title("movie", "m1")]));

  it("lists_the_kinds_there_are_in_a_fixed_order", () => {
    expect(kindsOf(answer.rows)).toEqual(["movie", "series", "channel"]);
    expect(kindsOf([])).toEqual([]);
  });

  it("leaves_only_that_kind_on_top_and_in_the_rows", () => {
    const view = ofKind(answer, "movie");
    expect(view.kind).toBe("movie");
    expect(view.top.map((m) => m.id)).toEqual(["m1"]);
    expect(view.rows.map((r) => r.catalog.type)).toEqual(["movie"]);
    expect(ofKind(answer, "").rows).toHaveLength(3);
  });

  it("shows_everything_when_the_answer_has_none_of_it", () => {
    const view = ofKind(answer, "anime");
    expect(view.kind).toBe("");
    expect(view.rows).toHaveLength(3);
  });
});

// R-DESC-14.
describe("what the profile keeps, beside an answer", () => {
  const kept = (metaId: string, name: string, metaType = "movie", addedAt = 1): LibraryItem => ({ metaId, metaType, name, poster: null, addedAt });
  const own = [kept("g", "The Godfather"), kept("d", "Dark", "series", 3), kept("m", "Dark Matter", "series", 2)];
  const inPortuguese: Record<string, string> = { g: "O Poderoso Chefão" };
  const names = { nameOf: (i: LibraryItem) => inPortuguese[i.metaId] ?? i.name, locale: "pt-BR" };
  const found = (query: string, rows: SearchRow[] | null, kind = "") =>
    savedMatches(own, toAnswer(query, rows && results(rows)), kind, names).map((i) => i.metaId);

  it("finds_a_title_by_the_name_the_person_sees_and_by_the_add_ons", () => {
    expect(found("poderoso", null)).toEqual(["g"]);
    expect(found("chefao", null)).toEqual(["g"]);
    expect(found("godfather", null)).toEqual(["g"]);
  });

  it("leaves_out_what_the_catalogs_found", () => {
    expect(found("dark", null)).toEqual(["d", "m"]);
    expect(found("dark", [row("series", ["d", "x"])])).toEqual(["m"]);
  });

  it("keeps_to_the_kind_picked", () => {
    const rows = [row("series", ["x"]), row("movie", ["y"])];
    expect(found("dark", rows, "movie")).toEqual([]);
    expect(found("dark", rows, "series")).toEqual(["d", "m"]);
    // Out of reach there are no kinds to pick from: all of them.
    expect(found("dark", null, "movie")).toEqual(["d", "m"]);
  });
});
