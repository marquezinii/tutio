import { describe, expect, it } from "vitest";
import type { Candidate } from "../types";
import { FrameWatch, type Going, lighter, linesOf } from "./frames";

/** Looks at a film once a second; `loses(s)`: the share of its 24 frames lost in second `s`. Answers when
 * it was told that the device doesn't keep up, in seconds. */
function watch(secs: number, loses: (s: number) => number, going: (s: number) => Going = () => "runs"): number[] {
  const film = new FrameWatch();
  let [total, dropped] = [0, 0];
  return Array.from({ length: secs }, (_, s) => s).filter((s) => {
    if (going(s) === "runs") {
      total += 24;
      dropped += Math.round(24 * loses(s));
    }
    return film.look({ total, dropped, going: going(s) });
  });
}

describe("a browser that may not keep up with a film (docs/decoder-autotune.md)", () => {
  it("says nothing of one that does, nor of a frame lost now and then", () => {
    expect(watch(3600, () => 0)).toEqual([]);
    expect(watch(3600, (s) => (s % 2 ? 1 / 24 : 0))).toEqual([]);
  });

  it("says once, sooner the more it loses, that it doesn't", () => {
    expect(watch(600, () => 0.75)).toEqual([6]);
    expect(watch(600, () => 1 / 3)).toEqual([11]);
  });

  it("lets a moment pass when the device was busy, and what opens or jumps settle", () => {
    expect(watch(3600, (s) => (s % 120 < 2 ? 1 : 0))).toEqual([]);
    // A jump every five seconds: each start loses its first frames.
    expect(watch(600, (s) => (s % 5 < 2 ? 0.9 : 0), (s) => (s % 5 === 4 ? "off" : "runs"))).toEqual([]);
  });

  it("doesn't count what nobody sees go by", () => {
    expect(watch(600, () => 1, () => "off")).toEqual([]);
  });

  // What Chromium did with a film of 4K at 60 frames a second, measured: three seconds losing two frames
  // in three, and then a second or five "waiting", with ten seconds loaded.
  it("counts the stops of a film that has all it needs, if it loses frames too", () => {
    const stops = (s: number): Going => (s % 5 > 2 ? "stuck" : "runs");
    expect(watch(600, () => 2 / 3, stops)).toEqual([5]);
    expect(watch(600, () => 0, stops)).toEqual([]);
  });

  it("doesn't take a slow network for a slow device", () => {
    expect(watch(3600, (s) => (s % 10 === 4 ? 0.3 : 0), (s) => (s % 10 < 4 ? "waits" : "runs"))).toEqual([]);
  });
});

describe("what goes on for a picture too heavy", () => {
  const of = (resolution: number) => ({ resolution }) as Candidate;

  it("is smaller, or of the same size where the codec may be what was heavy", () => {
    const uhd = { lines: 2160, codec: "hevc" };
    expect([2160, 1440, 1080, 0].map((r) => lighter(of(r), uhd))).toEqual([false, true, true, false]);
    expect(lighter(of(1080), { lines: 1080, codec: "av1" })).toBe(true);
    expect(lighter(of(1080), { lines: 1080, codec: "h264" })).toBe(false);
    expect(lighter(of(1080), { lines: 1080, codec: "" })).toBe(false);
  });

  it("goes by the area of the picture", () => {
    expect(linesOf(3840, 1600)).toBe(2160);
    expect(linesOf(2560, 1440)).toBe(1440);
    expect(linesOf(1920, 800)).toBe(1080);
    expect(linesOf(1280, 720)).toBe(720);
  });
});
