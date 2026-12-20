import { describe, expect, it } from "vitest";
import { nothingPlays, offersSources } from "./sources";
import type { Addon } from "./types";

const addon = (resources: unknown[] | undefined, enabled = true): Addon => ({
  transportUrl: `https://example.com/${JSON.stringify(resources)}/manifest.json`,
  enabled,
  manifest: {
    id: "x",
    version: "1",
    name: "X",
    types: ["movie"],
    catalogs: [],
    resources,
    behaviorHints: { adult: false, p2p: false, configurable: false },
  },
});

describe("sources", () => {
  it("a_stream_resource_by_name_plays", () => {
    expect(offersSources(addon(["catalog", "meta", "stream"]))).toBe(true);
  });

  it("a_stream_resource_as_an_object_plays", () => {
    expect(offersSources(addon(["meta", { name: "stream", types: ["movie"], idPrefixes: ["tt"] }]))).toBe(true);
  });

  it("catalogs_metadata_and_subtitles_never_play", () => {
    expect(offersSources(addon(["catalog", "meta"]))).toBe(false);
    expect(offersSources(addon([{ name: "subtitles" }]))).toBe(false);
    expect(offersSources(addon(undefined))).toBe(false);
    expect(offersSources(addon([null, 3, { name: 7 }]))).toBe(false);
  });

  it("a_switched_off_add_on_plays_nothing", () => {
    expect(offersSources(addon(["stream"], false))).toBe(false);
  });

  // The first launch installs only a catalog and a subtitles add-on: the home fills, but
  // Watch finds nothing until a source add-on arrives.
  it("first_launch_has_nothing_to_play", () => {
    expect(nothingPlays([addon(["catalog", "meta"]), addon(["subtitles"])])).toBe(true);
    expect(nothingPlays([])).toBe(true);
    expect(nothingPlays([addon(["catalog"]), addon(["stream"])])).toBe(false);
    expect(nothingPlays([addon(["stream"], false)])).toBe(true);
  });
});
