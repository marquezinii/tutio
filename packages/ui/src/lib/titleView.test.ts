import { describe, expect, it, vi } from "vitest";

vi.mock("$app/state", () => ({ navigating: { type: null } }));
vi.mock("./session.svelte", () => ({ viewer: () => "a" }));

const { askForSources, keptSources, sourcesAsked } = await import("./titleView");
type TitleView = import("./titleView").TitleView;

const HOUR = 60 * 60 * 1000;
const groups = [{ addon: "Films", streams: [{ url: "https://films.example/1.mkv" }] }];
const view = (over: object = {}) => ({ meta: { id: "tt1" }, selected: null, groups, askedAt: 1000, ...over }) as unknown as TitleView;

describe("keptSources", () => {
  it("are_of_the_same_film_or_episode", () => {
    expect(keptSources(view(), "tt1", 2000)).toBe(groups);
    const episode = view({ selected: { id: "tt1:1:2" } });
    expect(keptSources(episode, "tt1:1:2", 2000)).toBe(groups);
    expect(keptSources(episode, "tt1:1:3", 2000)).toBeNull();
    expect(keptSources(null, "tt1", 2000)).toBeNull();
  });

  // A debrid link is good for a few hours: an old list would only fail.
  it("are_asked_for_again_when_old_or_cut_short", () => {
    expect(keptSources(view(), "tt1", 1000 + HOUR)).toBe(groups);
    expect(keptSources(view(), "tt1", 1001 + HOUR)).toBeNull();
    expect(keptSources(view({ groups: [] }), "tt1", 2000)).toBeNull();
  });
});

it("the_player_asks_one_page_once", () => {
  askForSources("/detail/series/tt1", "tt1:1:2");
  expect(sourcesAsked("/detail/series/tt1")).toEqual({ videoId: "tt1:1:2" });
  expect(sourcesAsked("/detail/series/tt1")).toBeNull();
  // Another title's page opened instead: the question is over.
  askForSources("/detail/series/tt1");
  expect(sourcesAsked("/detail/movie/tt2")).toBeNull();
  expect(sourcesAsked("/detail/series/tt1")).toBeNull();
});
