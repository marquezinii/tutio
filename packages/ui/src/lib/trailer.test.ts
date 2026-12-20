import { describe, expect, it } from "vitest";
import { embedUrl, playerEvent, trailerHref, trailerList, trailerLink } from "./trailer";
import type { Stream } from "./types";

const stream = (s: Partial<Stream>): Stream => ({ sources: [], subtitles: [], behaviorHints: { notWebReady: false }, ...s });

describe("trailerLink", () => {
  it("opens a YouTube id as its page", () => {
    expect(trailerLink([stream({ ytId: "sptc2IcHnc4" })])).toBe("https://www.youtube.com/watch?v=sptc2IcHnc4");
  });
  it("skips ids that could smuggle a different address", () => {
    expect(trailerLink([stream({ ytId: "x&list=evil/../" }), stream({ url: "https://example.com/t.mp4" })])).toBe(
      "https://example.com/t.mp4",
    );
  });
  it("only takes https links", () => {
    expect(trailerLink([stream({ url: "http://example.com/t.mp4" }), stream({ url: "magnet:?xt=urn:btih:abc" })])).toBeNull();
  });
  it("has nothing for a title without trailers", () => {
    expect(trailerLink(undefined)).toBeNull();
    expect(trailerLink([])).toBeNull();
  });
});

describe("trailerList", () => {
  const addon = [stream({ ytId: "addonTrail1" }), stream({ ytId: "ptDublado01" }), stream({ url: "https://example.com/t.mp4" })];

  it("puts the app's language first, then the add-on's, then English from TMDB, each once", () => {
    const list = trailerList({ local: ["ptDublado01"], other: ["addonTrail1", "enTrailer01"] }, addon);
    expect(list).toEqual([
      { youtube: "ptDublado01" },
      { youtube: "addonTrail1" },
      { link: "https://example.com/t.mp4" },
      { youtube: "enTrailer01" },
    ]);
  });
  it("works with only one of the two sources", () => {
    expect(trailerList(null, [stream({ ytId: "addonTrail1" })])).toEqual([{ youtube: "addonTrail1" }]);
    expect(trailerList({ local: [], other: ["enTrailer01"] }, undefined)).toEqual([{ youtube: "enTrailer01" }]);
    expect(trailerList(undefined, [])).toEqual([]);
  });
  it("drops ids that don't look like YouTube's, wherever they come from", () => {
    expect(trailerList({ local: ["a&b=c/../x"], other: [] }, [stream({ ytId: "short" })])).toEqual([]);
  });
});

describe("trailerHref", () => {
  it("opens YouTube's own page, or the link itself", () => {
    expect(trailerHref({ youtube: "sptc2IcHnc4" })).toBe("https://www.youtube.com/watch?v=sptc2IcHnc4");
    expect(trailerHref({ link: "https://example.com/t.mp4" })).toBe("https://example.com/t.mp4");
  });
});

describe("embedUrl", () => {
  it("plays from YouTube's no-cookie address, telling it who embeds it", () => {
    const u = new URL(embedUrl("sptc2IcHnc4", "http://tauri.localhost", "pt-BR"));
    expect(u.origin).toBe("https://www.youtube-nocookie.com");
    expect(u.pathname).toBe("/embed/sptc2IcHnc4");
    expect(u.searchParams.get("autoplay")).toBe("1");
    expect(u.searchParams.get("enablejsapi")).toBe("1");
    expect(u.searchParams.get("origin")).toBe("http://tauri.localhost");
    expect(u.searchParams.get("hl")).toBe("pt-BR");
    expect(u.searchParams.get("rel")).toBe("0");
  });
});

describe("playerEvent", () => {
  const yt = "https://www.youtube-nocookie.com";
  it("reads YouTube's refusals and the end of the video", () => {
    expect(playerEvent(yt, JSON.stringify({ event: "onError", info: 150 }))).toEqual({ error: 150 });
    expect(playerEvent(yt, JSON.stringify({ event: "onStateChange", info: 0 }))).toEqual({ ended: true });
    expect(playerEvent(yt, JSON.stringify({ event: "infoDelivery", info: { playerState: 0 } }))).toEqual({ ended: true });
  });
  it("ignores everything else", () => {
    expect(playerEvent(yt, JSON.stringify({ event: "onStateChange", info: 1 }))).toBeNull();
    expect(playerEvent(yt, JSON.stringify({ event: "infoDelivery", info: { currentTime: 3 } }))).toBeNull();
    expect(playerEvent(yt, "not json")).toBeNull();
    expect(playerEvent(yt, { event: "onError", info: 150 })).toBeNull();
    // Only YouTube's own frame speaks for the player.
    expect(playerEvent("https://evil.example", JSON.stringify({ event: "onError", info: 150 }))).toBeNull();
  });
});
