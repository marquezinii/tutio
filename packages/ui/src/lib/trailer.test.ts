import { describe, expect, it } from "vitest";
import { trailerLink } from "./trailer";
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
