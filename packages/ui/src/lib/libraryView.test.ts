import { expect, it } from "vitest";
import { shownTitles } from "./libraryView";
import type { LibraryItem } from "./types";

const item = (metaId: string, name: string, addedAt: number, metaType = "movie"): LibraryItem => ({ metaId, metaType, name, addedAt, poster: null }) as LibraryItem;
const items = [item("tt1", "The Godfather", 1), item("tt2", "Jaws", 2), item("tt3", "Dark", 3, "series")];
// As the cards show them in Portuguese; the last one has no name of its own there.
const inPortuguese: Record<string, string> = { tt1: "O Poderoso Chefão", tt2: "Tubarão" };
const nameOf = (i: LibraryItem) => inPortuguese[i.metaId] ?? i.name;
const ids = (view: Partial<Parameters<typeof shownTitles>[1]>) =>
  shownTitles(items, { kind: "all", query: "", seen: "all", sort: "recent", nameOf, isSeen: () => false, locale: "pt-BR", ...view }).map((i) => i.metaId);

it("finds_a_title_by_the_name_shown_and_by_the_add_ons", () => {
  expect(ids({ query: "chefao" })).toEqual(["tt1"]);
  expect(ids({ query: "poderoso" })).toEqual(["tt1"]);
  expect(ids({ query: "godfather" })).toEqual(["tt1"]);
  expect(ids({ query: " TUBA " })).toEqual(["tt2"]);
});

it("accents_never_count_against_what_was_typed", () => {
  expect(ids({ query: "chefao" })).toEqual(["tt1"]);
  expect(ids({ query: "tubarao" })).toEqual(["tt2"]);
  expect(ids({ query: "gódfáther" })).toEqual(["tt1"]);
  // Only an accent so far (a dead key): nothing typed yet.
  expect(ids({ query: "\u0301" })).toHaveLength(3);
});

it("sorts_from_a_to_z_by_the_name_shown", () => {
  expect(ids({ sort: "name" })).toEqual(["tt3", "tt1", "tt2"]);
});

// The list is sorted again as each few names arrive, and a name on the card is not free to read.
it("looks_each_name_up_once", () => {
  const many = Array.from({ length: 50 }, (_, i) => item(`tt${i}`, `Film ${(i * 7) % 50}`, i));
  let read = 0;
  const counted = (i: LibraryItem) => (read++, i.name);
  shownTitles(many, { kind: "all", seen: "all", isSeen: () => false, query: "film", sort: "name", nameOf: counted, locale: "en" });
  expect(read).toBe(many.length);
});

it("tells_what_is_left_to_watch_from_what_was_seen", () => {
  const isSeen = (id: string) => id !== "tt2";
  expect(ids({ isSeen })).toEqual(["tt3", "tt2", "tt1"]);
  expect(ids({ isSeen, seen: "toWatch" })).toEqual(["tt2"]);
  expect(ids({ isSeen, seen: "seen" })).toEqual(["tt3", "tt1"]);
  // Together with the other choices.
  expect(ids({ isSeen, seen: "seen", kind: "movie", query: "poderoso" })).toEqual(["tt1"]);
  expect(ids({ isSeen, seen: "seen", sort: "oldest" })).toEqual(["tt1", "tt3"]);
});

it("keeps_the_date_order_and_the_kind_picked", () => {
  expect(ids({})).toEqual(["tt3", "tt2", "tt1"]);
  expect(ids({ sort: "oldest", kind: "movie" })).toEqual(["tt1", "tt2"]);
});
