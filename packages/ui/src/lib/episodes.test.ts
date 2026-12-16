import { describe, expect, it } from "vitest";
import { FINISHED, nextEpisode, sortEpisodes } from "./episodes";
import type { Video } from "./types";

const ep = (season: number | null, episode: number | null): Video => ({ id: `tt1:${season}:${episode}`, season, episode });

describe("episodes", () => {
  it("next_episode_crosses_seasons", () => {
    const videos = [ep(2, 1), ep(1, 2), ep(1, 1)];
    expect(nextEpisode(videos, "tt1:1:2")?.id).toBe("tt1:2:1");
    expect(nextEpisode(videos, "tt1:1:1")?.id).toBe("tt1:1:2");
  });

  it("specials_come_last", () => {
    const videos = [ep(0, 1), ep(2, 1), ep(null, 3), ep(1, 1)];
    expect(sortEpisodes(videos).map((v) => v.id)).toEqual(["tt1:1:1", "tt1:2:1", "tt1:0:1", "tt1:null:3"]);
    // An extra is never "next": the series' last episode leads nowhere.
    expect(nextEpisode(videos, "tt1:2:1")).toBeUndefined();
  });

  it("last_episode_has_no_next", () => {
    expect(nextEpisode([ep(1, 1), ep(1, 2)], "tt1:1:2")).toBeUndefined();
    expect(nextEpisode([ep(1, 1)], "unknown")).toBeUndefined();
    expect(FINISHED).toBe(0.92);
  });
});
