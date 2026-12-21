import { describe, expect, it } from "vitest";
import { seekTarget } from "./webPlayer";

describe("the browser player's seeks (mpv's vocabulary on a <video>)", () => {
  it("moves relative to now, to a time, or to a share of the video", () => {
    expect(seekTarget(100, 600, 10, "relative")).toBe(110);
    expect(seekTarget(100, 600, -30, "relative")).toBe(70);
    expect(seekTarget(100, 600, 42, "absolute")).toBe(42);
    expect(seekTarget(100, 600, 50, "absolute-percent")).toBe(300);
  });

  it("stays inside the video", () => {
    expect(seekTarget(5, 600, -10, "relative")).toBe(0);
    expect(seekTarget(595, 600, 10, "relative")).toBe(600);
    // Length not known yet (a live stream, or metadata still coming): only the start bounds it.
    expect(seekTarget(5, 0, 1000, "absolute")).toBe(1000);
  });
});
