import { describe, expect, it } from "vitest";
import { DELAY_LIMIT, clampDelay, formatDelay, stepDelay } from "./delay";

describe("subtitle and audio delay", () => {
  it("steps_by_a_tenth_without_drifting", () => {
    let d = 0;
    for (let i = 0; i < 10; i++) d = stepDelay(d, 1);
    expect(d).toBe(1);
    for (let i = 0; i < 3; i++) d = stepDelay(d, -1);
    expect(d).toBe(0.7);
    expect(stepDelay(0.1, -1)).toBe(0);
    expect(Object.is(stepDelay(0.1, -1), -0)).toBe(false);
    expect(stepDelay(0, -1)).toBe(-0.1);
  });

  it("stops_at_the_limit_both_ways", () => {
    expect(stepDelay(DELAY_LIMIT, 1)).toBe(DELAY_LIMIT);
    expect(stepDelay(-DELAY_LIMIT, -1)).toBe(-DELAY_LIMIT);
    expect(clampDelay(1e9)).toBe(DELAY_LIMIT);
    expect(clampDelay(-1e9)).toBe(-DELAY_LIMIT);
  });

  it("rounds_odd_values_to_tenths_and_ignores_nonsense", () => {
    expect(clampDelay(0.04)).toBe(0);
    expect(clampDelay(0.26)).toBe(0.3);
    expect(clampDelay(-1.249)).toBe(-1.2);
    expect(clampDelay(Number.NaN)).toBe(0);
    expect(clampDelay(Number.POSITIVE_INFINITY)).toBe(0);
  });

  it("shows_the_sign_and_the_language's_decimal_mark", () => {
    expect(formatDelay(0.3, "en")).toBe("+0.3 s");
    expect(formatDelay(-1.2, "en")).toMatch(/^[-−]1\.2 s$/);
    expect(formatDelay(0, "en")).toBe("0.0 s");
    expect(formatDelay(0.3, "pt-BR")).toBe("+0,3 s");
    expect(formatDelay(2, "de")).toBe("+2,0 s");
  });
});
