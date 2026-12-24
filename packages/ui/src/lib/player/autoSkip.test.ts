import { describe, expect, it } from "vitest";
import type { SkipSegment } from "../types";
import { autoSkipper } from "./autoSkip";

const parts: SkipSegment[] = [
  { kind: "recap", start: 0, end: 20 },
  { kind: "intro", start: 20, end: 110 },
  { kind: "credits", start: 1200, end: 1320 },
];

describe("autoSkipper", () => {
  it("jumps_a_recap_and_the_opening_after_it_once_each", () => {
    const skipper = autoSkipper();
    expect(skipper.next(parts, 0.4)?.end).toBe(20);
    expect(skipper.next(parts, 20)?.end).toBe(110);
    expect(skipper.next(parts, 110)).toBeNull();
    // Seeking back into the opening is asking to see it.
    expect(skipper.next(parts, 40)).toBeNull();
  });

  it("plays_the_opening_for_whoever_resumed_after_it_and_went_back", () => {
    const skipper = autoSkipper();
    expect(skipper.next(parts, 400)).toBeNull();
    expect(skipper.next(parts, 25)).toBeNull();
  });

  it("leaves_the_credits_and_a_parts_last_second_alone", () => {
    const skipper = autoSkipper();
    expect(skipper.next(parts, 1210)).toBeNull();
    expect(skipper.next(parts, 109.5)).toBeNull();
  });

  it("starts_over_with_another_source", () => {
    const skipper = autoSkipper();
    skipper.next(parts, 30);
    skipper.reset();
    expect(skipper.next(parts, 30)?.kind).toBe("intro");
  });
});
