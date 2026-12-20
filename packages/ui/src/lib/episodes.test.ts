import { describe, expect, it } from "vitest";
import { FINISHED, endOf, hasSeasons, nextEpisode, resumeEpisode, seasonEpisodes, seasonList, seasonOf, seriesEpisodes, sortEpisodes, upcoming } from "./episodes";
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

  // Some anime add-ons list episodes without seasons (kitsu ids): they still follow each other.
  it("episodes_without_seasons_still_have_a_next", () => {
    const kitsu = (n: number): Video => ({ id: `kitsu:42:${n}`, episode: n });
    const videos = [kitsu(3), kitsu(1), kitsu(2)];
    expect(nextEpisode(videos, "kitsu:42:1")?.id).toBe("kitsu:42:2");
    expect(nextEpisode(videos, "kitsu:42:3")).toBeUndefined();
    expect(resumeEpisode(videos, new Set(["kitsu:42:1"]))?.id).toBe("kitsu:42:2");
  });

  // Where the title page's Watch starts: after the last seen episode, skipping seen ones.
  it("resume_starts_after_the_last_seen_episode", () => {
    const videos = [ep(1, 1), ep(1, 2), ep(1, 3), ep(2, 1), ep(0, 1)];
    expect(resumeEpisode(videos, new Set())?.id).toBe("tt1:1:1");
    // Season 1 episode 3 marked, an early one never was: no going back to the start.
    expect(resumeEpisode(videos, new Set(["tt1:1:3"]))?.id).toBe("tt1:2:1");
    // A gap after the current one is skipped.
    expect(resumeEpisode(videos, new Set(["tt1:1:1", "tt1:1:2"]))?.id).toBe("tt1:1:3");
    // Everything seen: start over at S1 E1, not at the extra.
    expect(resumeEpisode(videos, new Set(["tt1:1:1", "tt1:1:2", "tt1:1:3", "tt1:2:1"]))?.id).toBe("tt1:1:1");
    expect(resumeEpisode([], new Set())).toBeUndefined();
  });

  // Add-ons that list the newest episode first: the season still reads E1, E2, E3.
  it("a_season_is_in_episode_order", () => {
    const videos = [ep(1, 3), ep(2, 1), ep(1, 1), ep(1, 2)];
    expect(seasonEpisodes(videos, 1).map((v) => v.id)).toEqual(["tt1:1:1", "tt1:1:2", "tt1:1:3"]);
    expect(seasonEpisodes(videos, 2).map((v) => v.id)).toEqual(["tt1:2:1"]);
    expect(seasonEpisodes(videos, null)).toEqual([]);
  });

  it("series_without_seasons_have_no_extras", () => {
    const kitsu = (n: number): Video => ({ id: `kitsu:42:${n}`, episode: n });
    expect(hasSeasons([kitsu(2), kitsu(1)])).toBe(false);
    expect(seriesEpisodes([kitsu(2), kitsu(1)]).map((v) => v.id)).toEqual(["kitsu:42:1", "kitsu:42:2"]);
    expect(hasSeasons([ep(0, 1), ep(1, 1)])).toBe(true);
    // With seasons, extras stay out of the series' own episodes.
    expect(seriesEpisodes([ep(0, 1), ep(1, 1)]).map((v) => v.id)).toEqual(["tt1:1:1"]);
  });

  it("season_list_puts_extras_last", () => {
    expect(seasonList([ep(0, 1), ep(2, 1), ep(null, 3), ep(1, 1), ep(2, 2)])).toEqual([1, 2, 0]);
    // No seasons at all (anime): one list, the episodes.
    expect(seasonList([ep(null, 2), ep(null, 1)])).toEqual([0]);
    expect(seasonList([])).toEqual([]);
  });

  it("the_episode_list_opens_where_the_person_is", () => {
    const videos = [ep(1, 1), ep(2, 1), ep(2, 2), ep(0, 1)];
    expect(seasonOf(videos, "tt1:2:2")).toBe(2);
    expect(seasonOf(videos, "tt1:0:1")).toBe(0);
    // Not in the list (the add-on changed it): the first season.
    expect(seasonOf(videos, "tt1:9:9")).toBe(1);
    expect(seasonOf([], "tt1:1:1")).toBeNull();
  });

  it("upcoming_episodes_are_told_apart", () => {
    const now = Date.parse("2026-12-20T12:00:00Z");
    expect(upcoming({ ...ep(1, 1), released: "2027-01-05T00:00:00.000Z" }, now)).toBe(true);
    expect(upcoming({ ...ep(1, 1), released: "2026-12-01T00:00:00.000Z" }, now)).toBe(false);
    expect(upcoming({ ...ep(1, 1), released: "not a date" }, now)).toBe(false);
    expect(upcoming(ep(1, 1), now)).toBe(false);
  });
});

describe("endOf", () => {
  it("a drop well before the credits is a failure", () => {
    expect(endOf(1800, 3600)).toBe("cutShort");
  });
  it("the credits, or the last two minutes, are the real end", () => {
    expect(endOf(3590, 3600)).toBe("finished");
    expect(endOf(3500, 3600)).toBe("finished");
  });
  // 90-92% used to be neither: not a failure, not watched, nothing queued.
  it("an end between 90% and the watched line still counts as the end", () => {
    expect(endOf(0.91 * 3600, 3600)).toBe("finished");
    expect(0.91).toBeLessThan(FINISHED);
  });
  it("a short video ending with under two minutes left is the end", () => {
    expect(endOf(200, 300)).toBe("finished");
  });
  it("an unknown length is never a drop", () => {
    expect(endOf(10, 0)).toBe("finished");
  });
});
