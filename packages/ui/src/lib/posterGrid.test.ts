import { expect, it } from "vitest";
import { PosterGrid } from "./posterGrid.svelte";

const across = (columns: number) => Object.assign(new PosterGrid(), { columns });

it("the_last_row_is_filled_and_one_more_follows_while_more_posters_come", () => {
  expect(across(8).after(18)).toBe(6 + 8);
  expect(across(8).after(16)).toBe(8);
  expect(across(8).after(0)).toBe(8);
});

it("a_list_that_may_be_cut_ends_in_a_whole_row", () => {
  expect(across(8).whole(24)).toBe(24);
  expect(across(7).whole(24)).toBe(21);
  // Of a short list none is left out.
  expect(across(7).whole(8)).toBe(8);
  expect(across(12).whole(5)).toBe(5);
  // Before the grid is on screen.
  expect(across(0).whole(24)).toBe(24);
});
