import { beforeEach, describe, expect, it, vi } from "vitest";
import type { EpisodeRef, LocalizeItem, Meta, TitleCast, Video } from "./types";

const titleCast = vi.fn<(title: LocalizeItem, episode?: EpisodeRef | null) => Promise<TitleCast | null>>();
const meta = vi.fn<(type: string, id: string) => Promise<Meta | null>>();
const ui = { localizedArt: true };
let token = true;
vi.mock("./api", () => ({ api: { titleCast, meta } }));
vi.mock("./localize.svelte", () => ({ canLocalize: () => token }));
vi.mock("./ui.svelte", () => ({ ui }));

const { castOfTitle, castOfVideo, episodeRef, peopleOn, personLink } = await import("./cast");

const show = { type: "series", id: "tt1", moviedbId: "77" };
const video = (v: Partial<Video>): Video => ({ id: "tt1:1:2", title: "Two", season: 1, episode: 2, ...v }) as Video;
const answer: TitleCast = { guests: [], cast: [{ id: 5, name: "Ann Actor", character: "Kit", photo: null }], of: "season" };

beforeEach(() => {
  titleCast.mockReset().mockResolvedValue(answer);
  meta.mockReset().mockResolvedValue(null);
  ui.localizedArt = true;
  token = true;
});

describe("asking", () => {
  it("needs the token in the build and the switch on", async () => {
    expect(peopleOn()).toBe(true);
    ui.localizedArt = false;
    expect(peopleOn()).toBe(false);
    ui.localizedArt = true;
    token = false;
    expect(peopleOn()).toBe(false);
    expect(await castOfTitle(show)).toBeNull();
    expect(await castOfVideo(show, video({}))).toBeNull();
    expect(titleCast).not.toHaveBeenCalled();
    expect(meta).not.toHaveBeenCalled();
  });

  it("is only about movies and series", async () => {
    expect(await castOfTitle({ type: "channel", id: "tt1" })).toBeNull();
    expect(await castOfVideo({ type: "tv", id: "tt1" }, undefined)).toBeNull();
    expect(titleCast).not.toHaveBeenCalled();
  });

  it("a failure is nobody to show, not an error", async () => {
    titleCast.mockRejectedValue(new Error("offline"));
    expect(await castOfTitle(show)).toBeNull();
    expect(await castOfVideo(show, video({}))).toBeNull();
  });
});

describe("what is playing", () => {
  it("takes the episode's date and TMDB's id from the add-on's page", async () => {
    meta.mockResolvedValue({ moviedbId: "88", videos: [video({ released: "2020-01-05T05:00:00.000Z" })] } as unknown as Meta);
    expect(await castOfVideo({ type: "series", id: "tt1" }, video({}))).toBe(answer);
    expect(titleCast).toHaveBeenCalledWith(
      { kind: "series", id: "tt1", tmdbId: "88" },
      { season: 1, episode: 2, released: "2020-01-05T05:00:00.000Z" },
    );
  });

  it("still asks without the page, with no date to tell the guests by", async () => {
    meta.mockRejectedValue(new Error("add-on down"));
    await castOfVideo(show, video({}));
    expect(titleCast).toHaveBeenCalledWith({ kind: "series", id: "tt1", tmdbId: "77" }, { season: 1, episode: 2, released: null });
  });

  it("a movie, or an episode without a number, is the whole title's cast", async () => {
    expect(episodeRef(undefined)).toBeNull();
    expect(episodeRef(video({ season: undefined }))).toBeNull();
    // Season 0 (specials) is a number like any other: the core decides about it.
    expect(episodeRef(video({ season: 0, episode: 1 }))).toEqual({ season: 0, episode: 1, released: null });
  });
});

describe("a person's address", () => {
  it("carries the title they came from, and TMDB's id only when it is known", () => {
    expect(personLink("Zoë & Co", { type: "movie", id: "tt2" })).toBe("/person?name=Zo%C3%AB+%26+Co&type=movie&id=tt2");
    expect(personLink("Ann", show, 5)).toBe("/person?name=Ann&type=series&id=tt1&tmdb=77&person=5");
  });
});
