import { describe, expect, test, vi } from "vitest";

vi.mock("$app/navigation", () => ({ goto: vi.fn() }));

const { episodeOf, formatTime, streamKey } = await import("./playback.svelte");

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
