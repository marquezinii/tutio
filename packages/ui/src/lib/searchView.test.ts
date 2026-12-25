import { describe, expect, it } from "vitest";
import type { SearchResults, SearchRow } from "./commands";
import { kindsOf, ofKind, toAnswer } from "./searchView";
import type { MetaPreview } from "./types";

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
