import { beforeEach, describe, expect, it, vi } from "vitest";

const calendar = vi.fn();
vi.mock("./api", () => ({ api: { calendar: () => calendar() } }));

const { hasNewEpisode, noteCalendar, refreshNewEpisodes } = await import("./newEpisodes.svelte");
const { session } = await import("./session.svelte");

describe("new episode marks", () => {
  beforeEach(() => {
    calendar.mockReset();
    noteCalendar({ episodes: [], followed: 0, newEpisodes: [] });
  });

  it("marks_follow_the_latest_answer", async () => {
    calendar.mockResolvedValue({ episodes: [], followed: 2, newEpisodes: ["tt1"] });
    await refreshNewEpisodes();
    expect(hasNewEpisode("tt1")).toBe(true);
    expect(hasNewEpisode("tt2")).toBe(false);
    noteCalendar({ episodes: [], followed: 2, newEpisodes: ["tt2"] });
    expect(hasNewEpisode("tt1")).toBe(false);
  });

  // Home and the library load together: one ask, not two.
  it("asks_made_while_one_is_out_share_it", async () => {
    let answer!: (c: unknown) => void;
    calendar.mockReturnValue(new Promise((r) => (answer = r)));
    const a = refreshNewEpisodes();
    const b = refreshNewEpisodes();
    expect(calendar).toHaveBeenCalledTimes(1);
    answer({ episodes: [], followed: 1, newEpisodes: ["tt3"] });
    await Promise.all([a, b]);
    expect(hasNewEpisode("tt3")).toBe(true);
  });

  // After a switch, the previous profile's marks don't show while the new answer is on its way.
  it("another_profiles_marks_never_show", () => {
    noteCalendar({ episodes: [], followed: 1, newEpisodes: ["tt1"] }, 1);
    session.active = 2;
    expect(hasNewEpisode("tt1")).toBe(false);
    session.active = 1;
    expect(hasNewEpisode("tt1")).toBe(true);
  });

  it("a_failed_ask_keeps_the_marks", async () => {
    noteCalendar({ episodes: [], followed: 1, newEpisodes: ["tt1"] });
    calendar.mockRejectedValue(new Error("offline"));
    await expect(refreshNewEpisodes()).rejects.toThrow();
    expect(hasNewEpisode("tt1")).toBe(true);
  });
});
