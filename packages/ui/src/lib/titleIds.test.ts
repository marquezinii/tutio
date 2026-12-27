// @vitest-environment happy-dom
import { beforeEach, expect, it } from "vitest";
import { forgetViewerStorage } from "./pageStorage";
import { noteTitleId, pageIdOf } from "./titleIds";

beforeEach(() => localStorage.clear());

it("a_card_learns_the_id_its_page_goes_by", () => {
  expect(pageIdOf("tmdb:603")).toBeUndefined();
  noteTitleId("tmdb:603", "tt0133093");
  noteTitleId("tt1", "tt1");
  expect([pageIdOf("tmdb:603"), pageIdOf("tt0133093"), pageIdOf("tt1")]).toEqual(["tt0133093", undefined, undefined]);
  noteTitleId("tmdb:603", "tt2");
  expect(pageIdOf("tmdb:603")).toBe("tt2");
});

it("the_oldest_ones_go_first_and_signing_out_forgets_them_all", () => {
  for (let i = 0; i <= 300; i++) noteTitleId(`tmdb:${i}`, `tt${i}`);
  expect([pageIdOf("tmdb:0"), pageIdOf("tmdb:1"), pageIdOf("tmdb:300")]).toEqual([undefined, "tt1", "tt300"]);
  forgetViewerStorage();
  expect(pageIdOf("tmdb:300")).toBeUndefined();
});

it("something_else_under_its_key_is_no_pairs", () => {
  localStorage.setItem("tutio.titleIds", '{"a":1}');
  expect(pageIdOf("a")).toBeUndefined();
  localStorage.setItem("tutio.titleIds", "nonsense");
  expect(pageIdOf("a")).toBeUndefined();
});
