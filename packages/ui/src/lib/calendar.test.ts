import { describe, expect, it } from "vitest";
import { dayKey, groupByDay, nearDay, shiftKey } from "./calendar";
import type { CalendarEpisode } from "./types";

const ep = (videoId: string, released: string): CalendarEpisode => ({
  metaId: videoId.split(":")[0],
  metaType: "series",
  name: videoId,
  videoId,
  released,
  releasedAt: Date.parse(released) / 1000,
  seen: false,
});

describe("calendar days", () => {
  // An air date is the same day for everyone: Brazil, a few hours behind UTC, must not list
  // an episode dated the 20th on the 19th.
  it("an_air_date_keeps_its_day_everywhere", () => {
    expect(dayKey("2026-12-20")).toBe("2026-12-20");
    expect(dayKey("2026-12-20T00:00:00.000Z")).toBe("2026-12-20");
    const timed = "2026-12-20T15:30:00Z";
    const d = new Date(timed);
    const local = `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
    expect(dayKey(timed)).toBe(local);
  });

  it("near_days_are_named", () => {
    expect(shiftKey("2026-12-31", 1)).toBe("2027-01-01");
    expect(shiftKey("2027-03-01", -1)).toBe("2027-02-28");
    expect(nearDay("2026-12-20", "2026-12-20")).toBe("today");
    expect(nearDay("2026-12-21", "2026-12-20")).toBe("tomorrow");
    expect(nearDay("2026-12-19", "2026-12-20")).toBe("yesterday");
    expect(nearDay("2026-12-22", "2026-12-20")).toBeNull();
  });

  // What comes next reads first, nearest day on top; what just came out below, newest first.
  it("coming_days_first_then_the_ones_just_out_newest_first", () => {
    const list = [
      ep("a:1:1", "2026-12-15"),
      ep("b:1:1", "2026-12-18"),
      ep("c:1:1", "2026-12-20"),
      ep("d:1:1", "2026-12-20"),
      ep("e:1:1", "2026-12-24"),
    ];
    const { upcoming, recent } = groupByDay(list, "2026-12-20");
    expect(upcoming.map((g) => g.key)).toEqual(["2026-12-20", "2026-12-24"]);
    expect(upcoming[0].episodes.map((e) => e.videoId)).toEqual(["c:1:1", "d:1:1"]);
    expect(recent.map((g) => g.key)).toEqual(["2026-12-18", "2026-12-15"]);
    expect(groupByDay([], "2026-12-20")).toEqual({ upcoming: [], recent: [] });
  });
});
