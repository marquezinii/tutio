import { describe, expect, it } from "vitest";
import type { Chapter, SkipSegment } from "../types";
import { cutMask, cuts, placeAt } from "./timeline";

const seg = (kind: SkipSegment["kind"], start: number, end: number): SkipSegment => ({ kind, start, end, sure: true });
const ch = (title: string | null, time: number): Chapter => ({ title, time });
const bar = { parts: [] as SkipSegment[], chapters: [] as Chapter[], duration: 1000, width: 1000 };

describe("the timeline's cuts", () => {
  it("are_the_edges_of_the_parts_and_the_chapters", () => {
    const parts = [seg("intro", 100, 200)];
    const chapters = [ch("Story", 0), ch("Opening", 100), ch("Part A", 200), ch("Part B", 600)];
    expect(cuts({ ...bar, parts, chapters })).toEqual([0.1, 0.2, 0.6]);
    expect(cuts({ ...bar, parts })).toEqual([0.1, 0.2]);
    expect(cuts(bar)).toEqual([]);
  });

  it("never_come_too_close_to_each_other_or_to_the_ends", () => {
    // A chapter a second away from a part's edge is the same place: the part keeps it.
    const parts = [seg("credits", 900, 1000)];
    expect(cuts({ ...bar, parts, chapters: [ch("a", 1), ch("b", 500), ch("c", 899)] })).toEqual([0.5, 0.9]);
    expect(cuts({ ...bar, parts: [seg("recap", 0, 60)] })).toEqual([0.06]);
  });

  it("leave_the_chapters_out_when_they_would_only_be_noise", () => {
    const many = Array.from({ length: 61 }, (_, i) => ch(null, i * 16));
    const parts = [seg("intro", 100, 200)];
    expect(cuts({ ...bar, parts, chapters: many })).toEqual([0.1, 0.2]);
    expect(cuts({ ...bar, parts, chapters: many.slice(0, 60) }).length).toBeGreaterThan(20);
    // A phone held upright.
    expect(cuts({ ...bar, width: 240, parts, chapters: [ch("a", 0), ch("b", 500)] })).toEqual([0.1, 0.2]);
  });

  it("are_none_before_the_length_or_the_bar_is_known", () => {
    const parts = [seg("intro", 100, 200)];
    expect(cuts({ ...bar, parts, duration: 0 })).toEqual([]);
    expect(cuts({ ...bar, parts, width: 0 })).toEqual([]);
    expect(cuts({ ...bar, chapters: [ch("a", Number.NaN), ch("b", 5000)] })).toEqual([]);
  });

  it("become_a_mask_that_lets_the_film_through", () => {
    expect(cutMask([])).toBe("none");
    expect(cutMask([0.25])).toBe("linear-gradient(to right, #000 calc(25% - 1px), #0000 calc(25% - 1px) calc(25% + 1px), #000 calc(25% + 1px))");
  });
});

describe("the name of a place on it", () => {
  const parts = [seg("intro", 100, 200)];
  const chapters = [ch("Cold open", 0), ch("Opening", 100), ch(" ", 200), ch("00:10:00.000", 600), ch("The heist", 700)];

  it("is_the_parts_or_the_chapters_own", () => {
    expect(placeAt(50, parts, chapters)).toEqual({ chapter: "Cold open" });
    // The part's name is in the person's language.
    expect(placeAt(150, parts, chapters)).toEqual({ part: "intro" });
    expect(placeAt(900, parts, chapters)).toEqual({ chapter: "The heist" });
  });

  it("is_nothing_when_nobody_named_it", () => {
    expect(placeAt(300, parts, chapters)).toBeNull();
    // Some files title their chapters with their own times.
    expect(placeAt(650, parts, chapters)).toBeNull();
    expect(placeAt(300, [], [])).toBeNull();
  });
});
