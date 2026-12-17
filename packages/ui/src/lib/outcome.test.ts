import { describe, expect, it } from "vitest";
import { outcome } from "./outcome";

const ok = (n: number) => ({ status: "ok" as const, data: Array(n).fill(0) });
const err = { status: "err" as const, message: "timeout" };

describe("outcome", () => {
  it("search_says_when_every_addon_failed", () => {
    expect(outcome([err, err])).toBe("failed");
    expect(outcome([ok(0), err])).toBe("empty");
    expect(outcome([ok(0), ok(0)])).toBe("empty");
    expect(outcome([err, ok(2)])).toBe("found");
  });

  it("sources_say_when_every_addon_failed", () => {
    // The title page keeps one group per add-on: an error, or its (maybe empty) links.
    const groups = [{ streams: [], error: "502" }, { streams: [], error: "timeout" }];
    expect(outcome(groups.map((g) => (g.error ? err : ok(g.streams.length))))).toBe("failed");
    expect(outcome([])).toBe("empty");
  });
});
