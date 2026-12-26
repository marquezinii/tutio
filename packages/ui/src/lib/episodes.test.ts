import { afterEach, describe, expect, it, vi } from "vitest";
import {
  airedEpisodes,
  FINISHED,
  LONG_SEASON,
  endOf,
  episodeToQueue,
  episodeWindow,
  hasSeasons,
  nextEpisode,
  nextToPlay,
  resumeEpisode,
  seasonEpisodes,
  seasonList,
  seasonOf,
  seasonSummaries,
  seriesEpisodes,
  sortEpisodes,
  upcoming,
} from "./episodes";
import type { Progress, Video } from "./types";

const ep = (season: number | null, episode: number | null): Video => ({ id: `tt1:${season}:${episode}`, season, episode });

// What "Continue watching" gets once an episode was watched to its end (R-LIB-5).
describe("the episode to queue", () => {
  const id = (n: number, season = 1) => `tt1:${season}:${n}`;
  const E = [1, 2, 3, 4, 5, 6, 7].map((n) => ep(1, n));
  const SPECIAL = ep(0, 1);
  /** `places`: how far each episode was left, in % of it. */
  const queued = async (
    current: string,
    o: { videos?: Video[]; seen?: string[]; waiting?: string; places?: Record<string, number>; picked?: Video; now?: number } = {},
  ) => {
    const place = async (videoId: string) => {
      const at = o.places?.[videoId];
      return at === undefined ? null : ({ videoId, positionSecs: at, durationSecs: 100 } as Progress);
    };
    const to = await episodeToQueue(o.videos ?? [...E, SPECIAL], current, { seen: new Set(o.seen), waiting: o.waiting ?? null }, place, o.picked, o.now);
    return to && [to.video.id, to.at?.positionSecs ?? 0];
  };

  it("is the next one, at its start or where it was left", async () => {
    expect(await queued(id(1))).toEqual([id(2), 0]);
    expect(await queued(id(1), { places: { [id(2)]: 30 } })).toEqual([id(2), 30]);
    expect(await queued(id(1), { places: { [id(2)]: 0 } })).toEqual([id(2), 0]);
    expect(await queued(id(7))).toBeNull();
    expect(await queued("tt1:9:9")).toBeNull();
  });

  it("passes over the ones marked as seen ahead", async () => {
    expect(await queued(id(1), { seen: [id(2), id(3), id(4)] })).toEqual([id(5), 0]);
    // Marked after a few minutes of it: still seen.
    expect(await queued(id(1), { seen: [id(2)], places: { [id(2)]: 10 } })).toEqual([id(3), 0]);
  });

  // An account's sync forgets the place of a finished episode; without one it stays.
  it("is the same with an account and without after one watched ahead", async () => {
    expect(await queued(id(1), { seen: [id(2)] })).toEqual([id(3), 0]);
    expect(await queued(id(1), { seen: [id(2)], places: { [id(2)]: 99 } })).toEqual([id(3), 0]);
    expect(await queued(id(1), { places: { [id(2)]: 99 } })).toEqual([id(3), 0]);
  });

  it("goes back to where the person was after an older one watched again", async () => {
    const seen = [1, 2, 3, 4, 5, 6].map((n) => id(n));
    expect(await queued(id(4), { seen, waiting: id(7), places: { [id(7)]: 20 } })).toEqual([id(7), 20]);
    // Watched again in two sittings: what waited by then was that episode itself.
    expect(await queued(id(4), { seen, waiting: id(4), places: { [id(7)]: 20 } })).toEqual([id(7), 20]);
    // The one left halfway had been seen before too.
    expect(await queued(id(4), { seen: [...seen, id(7)], waiting: id(6), places: { [id(6)]: 50 } })).toEqual([id(6), 50]);
  });

  it("goes on in order when all of them are seen", async () => {
    const seen = E.map((v) => v.id);
    expect(await queued(id(1), { seen })).toEqual([id(2), 0]);
    expect(await queued(id(1), { seen, places: { [id(2)]: 99 } })).toEqual([id(2), 0]);
    expect(await queued(id(7), { seen })).toBeNull();
    // One never marked in the middle of them.
    expect(await queued(id(5), { seen: seen.filter((s) => s !== id(5)) })).toEqual([id(6), 0]);
  });

  it("a season only announced doesn't end a series watched again", async () => {
    const now = Date.parse("2026-12-20T12:00:00Z");
    const videos = [...E, { ...ep(2, 1), released: "2027-03-01T00:00:00.000Z" }];
    const seen = E.map((v) => v.id);
    expect(await queued(id(1), { videos, seen, now })).toEqual([id(2), 0]);
    expect(await queued(id(7), { videos, seen, now })).toEqual([id(1, 2), 0]);
    // Watched for the first time, with the rest marked: the series waits for it.
    expect(await queued(id(1), { videos, seen: seen.slice(1), now })).toEqual([id(1, 2), 0]);
  });

  it("an extra leaves the series where it was", async () => {
    const seen = [id(1), id(2)];
    expect(await queued(SPECIAL.id, { seen, waiting: id(3), places: { [id(3)]: 12 } })).toEqual([id(3), 12]);
    expect(await queued(SPECIAL.id, { seen: [], waiting: id(1), places: { [id(1)]: 12 } })).toEqual([id(1), 12]);
    // In two sittings, what waited by then was the extra: the place of the other isn't lost.
    expect(await queued(SPECIAL.id, { seen, waiting: SPECIAL.id, places: { [id(3)]: 12 } })).toEqual([id(3), 12]);
    expect(await queued(SPECIAL.id, { seen })).toEqual([id(3), 0]);
    // A series never begun, or seen to its end, isn't put there by an extra.
    expect(await queued(SPECIAL.id)).toBeNull();
    expect(await queued(SPECIAL.id, { seen: E.map((v) => v.id) })).toBeNull();
  });

  it("is the one picked, unless it was already seen", async () => {
    expect(await queued(id(1), { picked: E[3] })).toEqual([id(4), 0]);
    expect(await queued(id(1), { picked: E[3], places: { [id(4)]: 40 } })).toEqual([id(4), 40]);
    expect(await queued(id(5), { picked: E[1], seen: [id(2)] })).toEqual([id(6), 0]);
    expect(await queued(id(5), { picked: E[1], seen: [id(2)], places: { [id(2)]: 40 } })).toEqual([id(2), 40]);
    expect(await queued(id(5), { picked: E[1], places: { [id(2)]: 99 } })).toEqual([id(6), 0]);
  });
});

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

  // The weekly case: "Continue watching" waits for it, the player has nothing to start yet.
  it("a_next_episode_not_out_yet_is_nothing_to_play", () => {
    const now = Date.parse("2026-12-20T12:00:00Z");
    const soon = { ...ep(1, 2), released: "2026-12-27T00:00:00.000Z" };
    expect(nextEpisode([ep(1, 1), soon], "tt1:1:1")).toBe(soon);
    expect(nextToPlay(soon, now)).toBeNull();
    expect(nextToPlay(soon, new Date(2026, 11, 27, 15).getTime())).toBe(soon);
    // No date given: it plays.
    expect(nextToPlay(ep(1, 2), now)).toEqual(ep(1, 2));
    expect(nextToPlay(null, now)).toBeNull();
    expect(nextToPlay(undefined, now)).toBeNull();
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

  // The page names the episode Home's card has (R-LIB-4), marks or no marks.
  it("resume_starts_where_continue_watching_is", () => {
    const videos = [ep(1, 1), ep(1, 2), ep(1, 3), ep(2, 1), ep(2, 2), ep(0, 1)];
    // Season 1 was seen somewhere else: nothing is marked here.
    expect(resumeEpisode(videos, new Set(), "tt1:2:2")?.id).toBe("tt1:2:2");
    // Jumped ahead, over unseen ones.
    expect(resumeEpisode(videos, new Set(["tt1:1:1"]), "tt1:2:1")?.id).toBe("tt1:2:1");
    // Behind the last one seen: Home shows that one too.
    expect(resumeEpisode(videos, new Set(["tt1:1:3"]), "tt1:1:1")?.id).toBe("tt1:1:1");
    // Watching again what was all seen.
    const all = new Set(videos.map((v) => v.id));
    expect(resumeEpisode(videos, all, "tt1:1:3")?.id).toBe("tt1:1:3");
    // An episode the add-on no longer lists, or no card: the marks decide.
    expect(resumeEpisode(videos, new Set(["tt1:1:1"]), "tt1:9:9")?.id).toBe("tt1:1:2");
    expect(resumeEpisode(videos, new Set(["tt1:1:1"]), null)?.id).toBe("tt1:1:2");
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

  // The season box: every season in watching order, how long it is and how much of it is seen.
  it("season_summaries_count_episodes_and_seen_ones", () => {
    const videos = [ep(0, 1), ep(2, 1), ep(2, 2), ep(1, 2), ep(1, 1), ep(null, 3), ep(3, 1)];
    const seen = new Set(["tt1:1:1", "tt1:1:2", "tt1:2:2", "tt1:9:9"]);
    expect(seasonSummaries(videos, seen)).toEqual([
      { season: 1, total: 2, seen: 2 },
      { season: 2, total: 2, seen: 1 },
      { season: 3, total: 1, seen: 0 },
      { season: 0, total: 2, seen: 0 },
    ]);
    expect(seasonSummaries([ep(null, 1), ep(null, 2)], new Set())).toEqual([{ season: 0, total: 2, seen: 0 }]);
    expect(seasonSummaries([], seen)).toEqual([]);
  });

  it("season_summaries_say_when_it_was_and_when_one_comes", () => {
    const now = Date.parse("2026-12-20T12:00:00Z");
    const on = (season: number, episode: number, released: string | null): Video => ({ ...ep(season, episode), released });
    const videos = [
      on(1, 2, "2020-02-01T00:00:00.000Z"),
      on(1, 1, "2019-11-01T00:00:00.000Z"),
      on(1, 3, "TBA"),
      // On the air: one out, one still to come.
      on(2, 1, "2026-12-15T00:00:00.000Z"),
      on(2, 2, "2027-01-05T00:00:00.000Z"),
      // Announced: only the first has a day.
      on(3, 1, "2027-09-01T00:00:00.000Z"),
      on(3, 2, null),
      on(4, 1, null),
    ];
    expect(seasonSummaries(videos, new Set(), now)).toEqual([
      { season: 1, total: 3, seen: 0, from: "2019-11-01T00:00:00.000Z", to: "2020-02-01T00:00:00.000Z", soon: false },
      { season: 2, total: 2, seen: 0, from: "2026-12-15T00:00:00.000Z", to: "2027-01-05T00:00:00.000Z", soon: false },
      { season: 3, total: 2, seen: 0, from: "2027-09-01T00:00:00.000Z", to: "2027-09-01T00:00:00.000Z", soon: true },
      { season: 4, total: 1, seen: 0 },
    ]);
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

// Add-ons write a day without an hour as midnight UTC, which in the Americas is still the evening
// before: the episode comes out with the day it names, as its date is shown.
describe("an episode dated with only a day", () => {
  afterEach(() => {
    vi.unstubAllEnvs();
  });

  it.each(["2027-01-15", "2027-01-15T00:00:00.000Z"])("%s_is_out_from_that_day_on_here", (released) => {
    const v = { ...ep(1, 6), released };
    const soon = (now: string) => seasonSummaries([v], new Set(), Date.parse(now))[0].soon;
    vi.stubEnv("TZ", "America/Sao_Paulo");
    expect(new Date("2027-01-15T00:30:00Z").getDate()).toBe(14);
    // 21:30 on the 14th there.
    expect(upcoming(v, Date.parse("2027-01-15T00:30:00Z"))).toBe(true);
    expect(nextToPlay(v, Date.parse("2027-01-15T00:30:00Z"))).toBeNull();
    expect(soon("2027-01-15T00:30:00Z")).toBe(true);
    // Past midnight.
    expect(upcoming(v, Date.parse("2027-01-15T03:01:00Z"))).toBe(false);
    expect(soon("2027-01-15T03:01:00Z")).toBe(false);
    // East of Greenwich the add-on's own instant stays: nobody has it before.
    vi.stubEnv("TZ", "Asia/Tokyo");
    expect(upcoming(v, Date.parse("2027-01-14T23:59:00Z"))).toBe(true);
    expect(upcoming(v, Date.parse("2027-01-15T00:01:00Z"))).toBe(false);
  });

  it("with_an_hour_the_hour_decides", () => {
    vi.stubEnv("TZ", "America/Sao_Paulo");
    const v = { ...ep(1, 6), released: "2027-01-15T02:00:00Z" };
    expect(upcoming(v, Date.parse("2027-01-15T01:59:00Z"))).toBe(true);
    expect(upcoming(v, Date.parse("2027-01-15T02:01:00Z"))).toBe(false);
  });
});

// The title page draws part of a long season; the rest is one button away.
describe("episodeWindow", () => {
  const season = (n: number) => Array.from({ length: n }, (_, i) => ep(1, i + 1));
  const at = (n: number) => `tt1:1:${n}`;
  /** The episode numbers in sight, first and last. */
  const shown = (n: number, openedAt?: string | null, inSight?: (string | undefined)[]) => {
    const { from, to } = episodeWindow(season(n), openedAt, inSight);
    return [from + 1, to];
  };

  it("a_season_of_usual_length_shows_whole", () => {
    expect(shown(8)).toEqual([1, 8]);
    expect(shown(LONG_SEASON, at(12))).toEqual([1, LONG_SEASON]);
    expect(episodeWindow([], null)).toEqual({ from: 0, to: 0 });
  });

  it("a_long_season_shows_its_first_episodes", () => {
    expect(shown(24)).toEqual([1, 10]);
    expect(shown(194, null)).toEqual([1, 10]);
    // Episodes of other seasons change nothing.
    expect(shown(24, "tt1:2:20", [undefined, "tt1:3:1"])).toEqual([1, 10]);
  });

  it("it_opens_where_the_person_is_with_the_episode_before", () => {
    expect(shown(194, at(150))).toEqual([149, 158]);
    expect(shown(24, at(9))).toEqual([8, 17]);
  });

  // Marking episodes moves the next one on: it comes into sight, and no row leaves.
  it("what_comes_next_and_the_selected_one_stretch_it", () => {
    expect(shown(24, null, [at(9)])).toEqual([1, 10]);
    expect(shown(24, null, [at(11)])).toEqual([1, 11]);
    expect(shown(194, at(150), [at(163)])).toEqual([149, 163]);
    expect(shown(194, at(150), [at(20), at(151)])).toEqual([20, 158]);
  });

  it("the_end_of_a_season_still_fills_the_list", () => {
    expect(shown(24, at(24))).toEqual([15, 24]);
    expect(shown(194, at(193))).toEqual([185, 194]);
  });

  // "Show all 24 episodes" for two hidden rows would be a button in place of what it hides.
  it("a_handful_is_never_hidden", () => {
    expect(shown(24, at(4))).toEqual([1, 12]);
    expect(shown(24, at(12))).toEqual([11, 24]);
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

describe("the episodes that are out", () => {
  const now = Date.parse("2026-12-24T12:00:00Z");
  const ep = (season: number, episode: number, released?: string) => ({ id: `tt1:${season}:${episode}`, season, episode, released }) as Video;
  const ids = (videos: Video[]) => [...airedEpisodes(videos, now)];

  it("an undated one after an announced one isn't out either", () => {
    const season = [ep(1, 1, "2026-12-01"), ep(1, 2, "2026-12-08"), ep(1, 3, "2026-12-31"), ep(1, 4), ep(1, 5), ep(2, 1)];
    expect(ids(season)).toEqual(["tt1:1:1", "tt1:1:2"]);
  });

  it("without dates everything counts as out, and extras are judged by their own", () => {
    expect(ids([ep(1, 1), ep(1, 2)])).toEqual(["tt1:1:1", "tt1:1:2"]);
    expect(ids([ep(0, 1), ep(1, 1, "2026-12-31"), ep(1, 2)])).toEqual(["tt1:0:1"]);
  });

  it("one with its own past date is out, whatever comes before it", () => {
    expect(ids([ep(1, 1, "2026-12-31"), ep(1, 2, "2026-12-01")])).toEqual(["tt1:1:2"]);
  });
});
