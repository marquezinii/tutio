import { describe, expect, test, vi } from "vitest";

vi.mock("$app/navigation", () => ({ goto: vi.fn() }));

const {
  bingeOf,
  episodeLabel,
  episodeOf,
  formatTime,
  leftText,
  isTorrentStream,
  listedStreams,
  placeholderLimit,
  runtimeMinutes,
  runtimeText,
  streamKey,
  typeLabel,
  typeLabelOne,
} = await import("./playback.svelte");

describe("streamKey", () => {
  // Must match the backend's autopick::source_key: no file index is u32::MAX.
  test("torrents are keyed by hash and file", () => {
    expect(streamKey({ infoHash: "ABC" } as never)).toBe("abc:4294967295");
    expect(streamKey({ infoHash: "abc", fileIdx: 2 } as never)).toBe("abc:2");
  });
  test("links are keyed by address", () => {
    expect(streamKey({ url: "https://x/y" } as never)).toBe("https://x/y");
  });
});

describe("listedStreams", () => {
  const direct = { url: "https://x/y.mp4" };
  const torrent = { infoHash: "abc", externalUrl: "https://site.example" };
  const service = { externalUrl: "https://www.netflix.com/title/1" };
  const all = [direct, torrent, service, { externalUrl: "stremio:///detail" }, { ytId: "abc", externalUrl: "https://youtu.be/abc" }, { externalUrl: "http://plain.example" }, {}];
  test("what plays and pages of other sites are listed, what could only fail isn't", () => {
    expect(listedStreams(all as never, false)).toEqual([direct, torrent, service]);
  });
  test("a kids profile isn't sent to another site", () => {
    expect(listedStreams(all as never, true)).toEqual([direct, torrent]);
  });
});

describe("isTorrentStream", () => {
  // Must match the backend's source(): a web address wins over a torrent hash.
  test("a debrid link that names its torrent is a direct link", () => {
    expect(isTorrentStream({ url: "https://debrid/f.mkv", infoHash: "abc" } as never)).toBe(false);
    expect(isTorrentStream({ url: "https://x/y.mp4" } as never)).toBe(false);
  });
  test("a hash or a magnet goes through the torrent engine", () => {
    expect(isTorrentStream({ infoHash: "abc" } as never)).toBe(true);
    expect(isTorrentStream({ url: "magnet:?xt=urn:btih:abc", infoHash: "abc" } as never)).toBe(true);
    expect(isTorrentStream({ url: "magnet:?xt=urn:btih:abc" } as never)).toBe(true);
    expect(isTorrentStream({ url: "", infoHash: "abc" } as never)).toBe(true);
    expect(isTorrentStream({} as never)).toBe(false);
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
    expect(episodeOf("kitsu:12345:5")).toEqual({ id: "kitsu:12345:5", episode: 5 });
    expect(episodeOf("kitsu:42:5")).toEqual({ id: "kitsu:42:5", episode: 5 });
    expect(episodeOf("kitsu:42")).toBeUndefined();
    expect(episodeOf("kitsu:42:ova")).toBeUndefined();
  });
  test("the cards call it by its season and number, or by its number alone", () => {
    expect(episodeLabel("tt0944947:2:5")).toBe("S2 E5");
    expect(episodeLabel("kitsu:1376:41")).toBe("Episode 41");
    expect(episodeLabel("tt1")).toBeNull();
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

test("runtimeText says hours, and leaves alone what it can't read or needn't change", () => {
  expect(runtimeText("142 min")).toBe("2h 22m");
  expect(runtimeText("120")).toBe("2h");
  expect(runtimeText("49 min")).toBe("49 min");
  expect(runtimeText("N/A")).toBe("N/A");
});

test("what is left is said in minutes, never none", () => {
  expect(leftText(1800)).toBe("30 min");
  expect(leftText(3725)).toBe("1h 3m");
  expect(leftText(20)).toBe("1 min");
  expect(leftText(-5)).toBe("1 min");
});

describe("placeholderLimit", () => {
  test("longer titles allow no file under two minutes", () => {
    expect(placeholderLimit("series", 45)).toBe(120);
    expect(placeholderLimit("movie")).toBe(60);
    expect(placeholderLimit("series", 10)).toBe(60);
  });
  test("no limit where a short file is normal", () => {
    expect(placeholderLimit("series", 3)).toBe(0);
    expect(placeholderLimit("tv")).toBe(0);
    expect(placeholderLimit("channel", 60)).toBe(0);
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

describe("typeLabel", () => {
  test("the kinds the app knows are named in its language, plural and singular", () => {
    expect(typeLabel("movie")).toBe("Movies");
    expect(typeLabel("series")).toBe("Series");
    expect(typeLabel("channel")).toBe("Channels");
    expect(typeLabel("tv")).toBe("TV");
    expect(typeLabelOne("movie")).toBe("Movie");
    expect(typeLabelOne("channel")).toBe("Channel");
  });
  test("an add-on's own kind shows as it comes, capitalized", () => {
    expect(typeLabel("anime")).toBe("Anime");
    expect(typeLabelOne("podcasts")).toBe("Podcasts");
    expect(typeLabel("")).toBe("");
  });
});

test("a playback request is consumed once and only by the original viewer", async () => {
  const { queuePlayback, takePlayback } = await import("./playback.svelte");
  const { session } = await import("./session.svelte");
  const request = { meta: { id: "tt1", type: "movie", name: "One", genres: [] }, videoId: "tt1" };
  queuePlayback(request);
  expect(takePlayback()).toBe(request);
  expect(takePlayback()).toBeNull();
  queuePlayback(request);
  session.active = 2;
  expect(takePlayback()).toBeNull();
  session.active = 1;
  expect(takePlayback()).toBeNull();
});
