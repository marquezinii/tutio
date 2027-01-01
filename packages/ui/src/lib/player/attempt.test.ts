import { describe, expect, it } from "vitest";
import type { Candidate, Stream } from "../types";
import { candidateLabel, isPlaylist, keepsSavedPlace, noneLeft, pastClip, progressRow, samePlace, sourcesPage, undecoded, wentBadly } from "./attempt";

const stream = (over: Partial<Stream> = {}): Stream => ({ sources: [], subtitles: [], behaviorHints: { notWebReady: false }, ...over });
const candidate = (over: Partial<Candidate> = {}): Candidate => ({ stream: stream(), addonUrl: "https://a/manifest.json", addonName: "Add-on", score: 0, resolution: 0, servers: [], ...over });

describe("wentBadly", () => {
  const went = (over = {}) => wentBadly({ onlyIt: false, unshown: false, credited: false, ...over });

  it("a_source_that_played_first_broke_off", () => {
    expect(went()).toBe("failed");
    expect(went({ credited: true })).toBe("broke");
  });

  it("what_this_device_cannot_do_is_not_the_add_ons_doing", () => {
    expect(went({ unshown: true, credited: true })).toBe("undecoded");
    expect(went({ onlyIt: true, credited: true })).toBe("too_big");
  });
});

describe("candidateLabel", () => {
  it("the_addon_and_the_resolution_automatic_mode_read", () => {
    expect(candidateLabel(candidate({ resolution: 1080 }))).toBe("Add-on · 1080p");
    expect(candidateLabel(candidate({ resolution: 2160 }))).toBe("Add-on · 4K");
    // The resolution read from the source wins over what its own label says.
    expect(candidateLabel(candidate({ resolution: 720, stream: stream({ name: "Add-on\n4K HDR" }) }))).toBe("Add-on · 720p");
  });

  it("without_a_resolution_the_rest_of_the_sources_own_label", () => {
    expect(candidateLabel(candidate({ stream: stream({ name: "Other\n 720p \nHDR" }) }))).toBe("Add-on · 720p HDR");
    expect(candidateLabel(candidate())).toBe("Add-on");
  });

  it("a_resumed_source_has_no_addon_name_and_falls_back_to_its_label", () => {
    expect(candidateLabel(candidate({ addonName: "", stream: stream({ name: " Torrentio \n1080p" }) }))).toBe("Torrentio · 1080p");
    expect(candidateLabel(candidate({ addonName: "", stream: stream({ name: "Torrentio" }) }))).toBe("Torrentio");
    expect(candidateLabel(candidate({ addonName: "" }))).toBe("");
  });
});

describe("isPlaylist", () => {
  it("hls_and_dash_addresses_with_or_without_a_query", () => {
    expect(isPlaylist("https://x/live/index.m3u8")).toBe(true);
    expect(isPlaylist("https://x/a.M3U8?token=1")).toBe(true);
    expect(isPlaylist("https://x/manifest.mpd#t=3")).toBe(true);
  });

  it("files_are_not_playlists", () => {
    expect(isPlaylist("https://x/film.mkv")).toBe(false);
    expect(isPlaylist("https://x/m3u8/film.mp4")).toBe(false);
    expect(isPlaylist("https://x/a.m3u8x")).toBe(false);
    expect(isPlaylist("")).toBe(false);
  });
});

describe("pastClip", () => {
  it("no_file_is_too_short_when_there_is_no_limit", () => {
    expect(pastClip(0, 0, null)).toBe(true);
    expect(pastClip(0, 12, null)).toBe(true);
  });

  it("a_known_length_decides_at_once", () => {
    expect(pastClip(120, 119, 500)).toBe(false);
    expect(pastClip(120, 120, null)).toBe(true);
    expect(pastClip(60, 5400, null)).toBe(true);
  });

  it("a_source_that_never_says_its_length_has_to_outlast_a_clip", () => {
    // The picture came but the position hasn't moved yet.
    expect(pastClip(60, 0, null)).toBe(false);
    expect(pastClip(60, 0, 59.9)).toBe(false);
    expect(pastClip(60, 0, 60)).toBe(true);
    expect(pastClip(120, 0, 60)).toBe(false);
  });
});

describe("samePlace", () => {
  const saved = { time: 1200, finished: false, stream: "a" };
  it("nothing_new_to_save_until_the_film_moves", () => {
    expect(samePlace(saved, saved)).toBe(true);
    expect(samePlace(saved, { ...saved, time: 1200.9 })).toBe(true);
    expect(samePlace(saved, { ...saved, time: 1201 })).toBe(false);
    expect(samePlace(saved, { ...saved, time: 1190 })).toBe(false);
  });
  it("a_place_never_saved_is_saved", () => {
    expect(samePlace(null, saved)).toBe(false);
  });
  it("another_source_is_worth_saving_and_none_is_not", () => {
    expect(samePlace(saved, { ...saved, stream: "b" })).toBe(false);
    // Still opening, or none that worked: nothing to resume with, the row keeps the one it has.
    expect(samePlace(saved, { ...saved, stream: null })).toBe(true);
  });
  it("coming_to_its_end_is_saved_however_close", () => {
    expect(samePlace(saved, { ...saved, time: 1200.2, finished: true })).toBe(false);
  });
});

describe("progressRow", () => {
  const meta = { id: "tt1", type: "series", name: "Show", poster: "https://p/1.jpg", genres: [] };

  it("the_title_the_video_and_where_it_stands", () => {
    expect(progressRow(meta, "tt1:1:2", { positionSecs: 61.5, durationSecs: 2700, stream: null })).toEqual({
      videoId: "tt1:1:2",
      metaId: "tt1",
      metaType: "series",
      name: "Show",
      poster: "https://p/1.jpg",
      background: null,
      positionSecs: 61.5,
      durationSecs: 2700,
      updatedAt: 0,
      stream: null,
    });
  });

  it("the_source_that_played_travels_as_json", () => {
    const played = stream({ url: "https://x/film.mkv", name: "Add-on\n1080p" });
    const row = progressRow({ ...meta, poster: undefined, background: "https://b/1.jpg" }, "tt1", { positionSecs: 10, durationSecs: 100, stream: played });
    expect(row.poster).toBeNull();
    expect(row.background).toBe("https://b/1.jpg");
    expect(JSON.parse(row.stream ?? "")).toEqual(played);
  });
});

describe("keepsSavedPlace", () => {
  it("a_source_that_starts_over_leaves_the_place_saved_before", () => {
    expect(keepsSavedPlace(2700, 0, 0.2)).toBe(true);
    expect(keepsSavedPlace(2700, 0, 119)).toBe(true);
    // Before it said where it starts, where it is now tells.
    expect(keepsSavedPlace(2700, null, 0.2)).toBe(true);
    expect(keepsSavedPlace(2700, null, 2700)).toBe(false);
  });

  it("until_the_person_watched_a_while_or_went_ahead", () => {
    expect(keepsSavedPlace(2700, 0, 120)).toBe(false);
    expect(keepsSavedPlace(2700, 0, 1500)).toBe(false);
    // Past the place itself, however short the film.
    expect(keepsSavedPlace(70, 0, 71)).toBe(false);
  });

  it("a_source_that_starts_about_there_saves_as_always", () => {
    expect(keepsSavedPlace(2700, 2698, 2699)).toBe(false);
    // mpv may land on the picture before the place.
    expect(keepsSavedPlace(2700, 2645, 2646)).toBe(false);
    // Going back afterwards is the person's choice.
    expect(keepsSavedPlace(2700, 2698, 10)).toBe(false);
    expect(keepsSavedPlace(undefined, 0, 5)).toBe(false);
  });
});

describe("sourcesPage", () => {
  it("a_movie_opens_on_its_sources_list", () => {
    expect(sourcesPage("movie", "tt0111161")).toBe("/detail/movie/tt0111161?pick=1");
  });

  it("an_episode_is_selected_first", () => {
    expect(sourcesPage("series", "tt0944947", "tt0944947:2:5")).toBe("/detail/series/tt0944947?video=tt0944947%3A2%3A5&pick=1");
  });

  it("ids_from_addons_are_escaped", () => {
    expect(sourcesPage("tv", "ch/1 hd", "a&b")).toBe("/detail/tv/ch%2F1%20hd?video=a%26b&pick=1");
  });
});

describe("no source left", () => {
  it("names the reason the person can do something about", () => {
    expect(noneLeft(8, 0, false)).toBe("player.noneWorked");
    expect(noneLeft(8, 3, false)).toBe("player.noneFit");
  });
  it("one failure, or the engine's, speaks for itself", () => {
    expect(noneLeft(1, 1, false)).toBeNull();
    expect(noneLeft(8, 0, true)).toBeNull();
  });
});

describe("undecoded", () => {
  it("a_format_this_device_cant_show_is_told_from_a_source_that_broke", () => {
    for (const error of [
      "format_unsupported",
      "ERROR_CODE_DECODER_INIT_FAILED: Decoder init failed: c2.android.av1.decoder",
      "ERROR_CODE_DECODING_FORMAT_UNSUPPORTED: x",
      "ERROR_CODE_DECODING_FAILED: x",
      "this browser can't decode the picture",
      "the video could not be decoded here",
    ])
      expect(undecoded(error), error).toBe(true);
    for (const error of [
      "",
      "loading failed",
      "ERROR_CODE_IO_BAD_HTTP_STATUS: Source error",
      // Another app took the decoder away.
      "ERROR_CODE_DECODING_RESOURCES_RECLAIMED: x",
      // Also what a missing file says.
      "this browser can't play this format",
    ])
      expect(undecoded(error), error).toBe(false);
  });
});
