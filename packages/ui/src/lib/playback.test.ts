import { describe, expect, test, vi } from "vitest";

vi.mock("$app/navigation", () => ({ goto: vi.fn() }));

const { bingeOf, episodeOf, formatTime, placeholderClip, runtimeMinutes, streamKey } = await import("./playback.svelte");

describe("streamKey", () => {
  // Must match the backend's stream_key: no file index is u32::MAX.
  test("torrents are keyed by hash and file", () => {
    expect(streamKey({ infoHash: "ABC" } as never)).toBe("abc:4294967295");
    expect(streamKey({ infoHash: "abc", fileIdx: 2 } as never)).toBe("abc:2");
  });
  test("links are keyed by address", () => {
    expect(streamKey({ url: "https://x/y" } as never)).toBe("https://x/y");
  });
});

describe("episodeOf", () => {
  test("reads season and episode", () => {
    expect(episodeOf("tt0944947:2:5")).toMatchObject({ season: 2, episode: 5 });
  });
  test("movies have none", () => {
    expect(episodeOf("tt1")).toBeUndefined();
  });
  test("kitsu ids are show then episode, never a season", () => {
    expect(episodeOf("kitsu:12345:5")).toBeUndefined();
    expect(episodeOf("kitsu:42:5")).toBeUndefined();
  });
});

describe("formatTime", () => {
  test("minutes and hours", () => {
    expect(formatTime(null)).toBe("0:00");
    expect(formatTime(59.9)).toBe("0:59");
    expect(formatTime(3725)).toBe("1:02:05");
    expect(formatTime(-1)).toBe("0:00");
  });
});

describe("runtimeMinutes", () => {
  test("reads the ways add-ons write it", () => {
    expect(runtimeMinutes("45 min")).toBe(45);
    expect(runtimeMinutes("1h 30min")).toBe(90);
    expect(runtimeMinutes("2h")).toBe(120);
    expect(runtimeMinutes("90")).toBe(90);
    expect(runtimeMinutes("")).toBeUndefined();
    expect(runtimeMinutes(null)).toBeUndefined();
    expect(runtimeMinutes("N/A")).toBeUndefined();
  });
});

describe("placeholderClip", () => {
  test("a few seconds of 'downloading' is not the film", () => {
    expect(placeholderClip(12, "movie")).toBe(true);
    expect(placeholderClip(12, "series", 45)).toBe(true);
    // A long title's two-minute file is no episode either.
    expect(placeholderClip(110, "series", 45)).toBe(true);
    expect(placeholderClip(110, "series")).toBe(false);
    expect(placeholderClip(5400, "movie", 90)).toBe(false);
  });

  test("short shows, live channels and unknown lengths are left alone", () => {
    expect(placeholderClip(50, "series", 2)).toBe(false);
    expect(placeholderClip(30, "tv")).toBe(false);
    expect(placeholderClip(30, "channel")).toBe(false);
    expect(placeholderClip(0, "movie")).toBe(false);
    expect(placeholderClip(Number.NaN, "movie")).toBe(false);
  });
});

describe("bingeOf", () => {
  test("keeps what identifies the release", () => {
    const stream = {
      url: "https://d/1",
      infoHash: "abc",
      sources: [],
      subtitles: [],
      behaviorHints: { notWebReady: false, bingeGroup: "torrentio|1080p" },
    };
    expect(bingeOf({ stream, addonUrl: "https://t" })).toEqual({
      addonUrl: "https://t",
      bingeGroup: "torrentio|1080p",
      infoHash: "abc",
    });
    expect(bingeOf({ stream: { ...stream, infoHash: null, behaviorHints: { notWebReady: false } }, addonUrl: "" })).toEqual({
      addonUrl: "",
      bingeGroup: null,
      infoHash: null,
    });
  });
});
