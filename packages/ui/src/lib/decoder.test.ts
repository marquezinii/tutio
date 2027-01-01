import { describe, expect, it } from "vitest";
import { decodedHere } from "./decoder";

describe("what Settings says of decoding on this computer", () => {
  it("names each kind of film and who plays it best, the heaviest first", () => {
    const saved = {
      machine: "a card 1.2 | mpv",
      kinds: {
        "h264 1080 30": { cpu: false, light: true, fits: true, left: false, crashed: false, sure: true, at: 1 },
        "av1 2160 30": { cpu: false, light: false, fits: true, left: true, crashed: false, at: 1 },
        "hevc 2160 60": { cpu: false, light: false, fits: false, left: false, crashed: false, sure: true, at: 1 },
        "hevc 2160 30": { cpu: true, light: true, fits: true, left: false, crashed: false, sure: true, at: 1 },
        // One film alone: the next one opens the usual way again.
        "av1 1080 30": { cpu: true, light: false, fits: true, left: false, crashed: false, sure: false, at: 1 },
        "h264 2160 30": { cpu: false, light: false, fits: false, left: false, crashed: false, sure: false, at: 1 },
        "vp9 720 30": { cpu: false, light: false, fits: true, left: false, crashed: false, at: 1 },
      },
    };
    expect(decodedHere(JSON.stringify(saved))).toEqual([
      { film: "HEVC 4K 60 fps", way: "heavy" },
      { film: "AV1 4K", way: "processor" },
      { film: "HEVC 4K", way: "processorLight" },
      { film: "H.264 1080p", way: "cardLight" },
      { film: "VP9 720p", way: "card" },
    ]);
  });

  it("says nothing before anything was learned, or when it can't be read", () => {
    for (const saved of [null, "", "null", "{", "[]", '{"kinds":null}', '{"kinds":{"odd":{},"h264 1080 30":null}}']) expect(decodedHere(saved), String(saved)).toEqual([]);
  });
});
