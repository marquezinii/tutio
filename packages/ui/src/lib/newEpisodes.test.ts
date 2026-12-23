import { beforeEach, describe, expect, it, vi } from "vitest";

const calendar = vi.fn();
vi.mock("./api", () => ({ api: { calendar: (retry: boolean) => calendar(retry) } }));

const { hasNewEpisode, noteCalendar, refreshNewEpisodes } = await import("./newEpisodes.svelte");
const { session } = await import("./session.svelte");

describe("new episode marks", () => {
  beforeEach(() => {
    calendar.mockReset();
    noteCalendar({ episodes: [], followed: 0, missing: 0, newEpisodes: [] });
  });

  it("marks_follow_the_latest_answer", async () => {
    calendar.mockResolvedValue({ episodes: [], followed: 2, missing: 0, newEpisodes: ["tt1"] });
    await refreshNewEpisodes();
    expect(hasNewEpisode("tt1")).toBe(true);
    expect(hasNewEpisode("tt2")).toBe(false);
    noteCalendar({ episodes: [], followed: 2, missing: 0, newEpisodes: ["tt2"] });
    expect(hasNewEpisode("tt1")).toBe(false);
  });

  // Home and the library load together: one ask, not two.
  it("asks_made_while_one_is_out_share_it", async () => {
    let answer!: (c: unknown) => void;
    calendar.mockReturnValue(new Promise((r) => (answer = r)));
    const a = refreshNewEpisodes();
    const b = refreshNewEpisodes();
    expect(calendar).toHaveBeenCalledTimes(1);
    answer({ episodes: [], followed: 1, missing: 0, newEpisodes: ["tt3"] });
    await Promise.all([a, b]);
    expect(hasNewEpisode("tt3")).toBe(true);
  });

  // After a switch, the previous profile's marks don't show while the new answer is on its way.
  it("another_profiles_marks_never_show", () => {
    noteCalendar({ episodes: [], followed: 1, missing: 0, newEpisodes: ["tt1"] });
    session.active = 2;
    expect(hasNewEpisode("tt1")).toBe(false);
    session.active = 1;
    expect(hasNewEpisode("tt1")).toBe(true);
  });

  // Switching while Home is still asking: each profile has its own ask, and the answer that
  // comes late is not for who is there now.
  it("an_ask_made_for_another_profile_is_not_shared", async () => {
    const answers: ((ids: string[]) => void)[] = [];
    calendar.mockImplementation(
      () => new Promise((r) => answers.push((newEpisodes) => r({ episodes: [], followed: 1, missing: 0, newEpisodes }))),
    );
    session.active = 1;
    const first = refreshNewEpisodes();
    session.active = 2;
    const second = refreshNewEpisodes();
    expect(calendar).toHaveBeenCalledTimes(2);
    answers[1](["tt2"]);
    expect((await second).newEpisodes).toEqual(["tt2"]);
    answers[0](["tt1"]);
    await first;
    expect(hasNewEpisode("tt2")).toBe(true);
    expect(hasNewEpisode("tt1")).toBe(false);
    session.active = 1;
  });

  // "Try again" asks for what the ask that is out leaves alone.
  it("asking_again_does_not_settle_for_the_ask_that_is_out", async () => {
    calendar.mockResolvedValue({ episodes: [], followed: 1, missing: 0, newEpisodes: [] });
    await Promise.all([refreshNewEpisodes(), refreshNewEpisodes(true), refreshNewEpisodes()]);
    expect(calendar.mock.calls).toEqual([[false], [true]]);
  });

  it("a_failed_ask_keeps_the_marks", async () => {
    noteCalendar({ episodes: [], followed: 1, missing: 0, newEpisodes: ["tt1"] });
    calendar.mockRejectedValue(new Error("offline"));
    await expect(refreshNewEpisodes()).rejects.toThrow();
    expect(hasNewEpisode("tt1")).toBe(true);
  });
});

it("an older answer cannot overwrite a successful retry", async () => {
  let finish!: () => void;
  const data = { episodes: [], followed: 1, missing: 0 };
  calendar.mockReturnValueOnce(new Promise((r) => (finish = () => r({ ...data, newEpisodes: ["old"] }))));
  calendar.mockResolvedValueOnce({ ...data, newEpisodes: ["new"] });
  const first = refreshNewEpisodes();
  await refreshNewEpisodes(true);
  finish();
  await first;
  expect(hasNewEpisode("new")).toBe(true);
  expect(hasNewEpisode("old")).toBe(false);
});
