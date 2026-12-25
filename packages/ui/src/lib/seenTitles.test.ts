import { beforeEach, describe, expect, it, vi } from "vitest";

const seenTitles = vi.fn<() => Promise<string[]>>();
vi.mock("./api", () => ({ api: { seenTitles } }));

const { noteSeen, refreshSeen, seenFilter, SEEN_WAIT_MS, showsSeen } = await import("./seenTitles.svelte");
const { noteCalendar } = await import("./newEpisodes.svelte");
const { session } = await import("./session.svelte");
const { cacheExpire } = await import("./cache");
const { ui } = await import("./ui.svelte");

const newEpisodeOf = (...newEpisodes: string[]) => noteCalendar({ episodes: [], followed: 1, missing: 0, newEpisodes });
const mark = (itemId: string, metaId = itemId, metaType = "movie") => ({ itemId, metaId, metaType, name: metaId });
/** Answers of `seen_titles` the test gives when it wants, in the order they were asked for. */
function later() {
  const answers: ((ids: string[]) => void)[] = [];
  seenTitles.mockImplementation(() => new Promise((r) => answers.push(r)));
  return answers;
}
const settle = () => new Promise((r) => setTimeout(r));

beforeEach(async () => {
  session.active = 1;
  newEpisodeOf();
  seenTitles.mockReset().mockResolvedValue([]);
  await refreshSeen(true);
  seenTitles.mockClear();
});

describe("the titles a profile has seen", () => {
  it("follow_the_latest_answer", async () => {
    seenTitles.mockResolvedValue(["tt1"]);
    await refreshSeen();
    expect([showsSeen("tt1"), showsSeen("tt2")]).toEqual([true, false]);
    seenTitles.mockResolvedValue(["tt2"]);
    await refreshSeen();
    expect([showsSeen("tt1"), showsSeen("tt2")]).toEqual([false, true]);
  });

  // A page and its rows open together: one ask, not ten.
  it("are_asked_for_once_at_a_time", async () => {
    const answers = later();
    const asks = [refreshSeen(), refreshSeen()];
    expect(seenTitles).toHaveBeenCalledTimes(1);
    answers[0](["tt1"]);
    await Promise.all(asks);
    expect(showsSeen("tt1")).toBe(true);
  });

  // The ask that is out may have been answered before the mark was saved.
  it("are_asked_for_again_after_a_change", async () => {
    const answers = later();
    const before = refreshSeen();
    const after = refreshSeen(true);
    expect(seenTitles).toHaveBeenCalledTimes(2);
    answers[1](["tt1"]);
    await after;
    answers[0]([]);
    await before;
    expect(showsSeen("tt1")).toBe(true);
  });

  it("of_another_profile_never_show", async () => {
    const answers = later();
    const first = refreshSeen();
    session.active = 2;
    const second = refreshSeen();
    answers[1](["tt2"]);
    await second;
    answers[0](["tt1"]);
    await first;
    expect([showsSeen("tt1"), showsSeen("tt2")]).toEqual([false, true]);
    session.active = 1;
    expect(showsSeen("tt2")).toBe(false);
  });

  it("from_before_a_sync_are_dropped", async () => {
    const answers = later();
    const asked = refreshSeen();
    cacheExpire();
    answers[0](["tt1"]);
    await asked;
    expect(showsSeen("tt1")).toBe(false);
  });

  it("stay_when_asking_fails", async () => {
    seenTitles.mockResolvedValue(["tt1"]);
    await refreshSeen();
    seenTitles.mockRejectedValue(new Error("busy"));
    await expect(refreshSeen()).resolves.toBeUndefined();
    expect(showsSeen("tt1")).toBe(true);
  });

  it("a_new_episode_says_more_than_seen", async () => {
    seenTitles.mockResolvedValue(["tt1"]);
    await refreshSeen();
    newEpisodeOf("tt1");
    expect(showsSeen("tt1")).toBe(false);
  });
});

describe("a mark made on the title page", () => {
  it("shows_a_film_at_once", async () => {
    const answers = later();
    const before = refreshSeen();
    noteSeen([mark("tt1")], true);
    expect(showsSeen("tt1")).toBe(true);
    // Asked before the mark: it knows nothing of it.
    answers[0]([]);
    await before;
    expect(showsSeen("tt1")).toBe(true);
    noteSeen([mark("tt1")], false);
    expect(showsSeen("tt1")).toBe(false);
  });

  // One episode doesn't make the series seen: only the backend knows how many are out. Without
  // one of them it surely isn't.
  it("leaves_a_series_to_the_backend_but_for_an_episode_unmarked", async () => {
    noteSeen([mark("tt2:1:1", "tt2", "series")], true);
    expect(showsSeen("tt2")).toBe(false);
    seenTitles.mockResolvedValue(["tt2"]);
    await refreshSeen();
    noteSeen([mark("tt2:1:1", "tt2", "series")], false);
    expect(showsSeen("tt2")).toBe(false);
  });
});

describe("hiding what was seen", () => {
  beforeEach(() => {
    ui.hideSeen = true;
    return () => {
      ui.hideSeen = false;
      vi.useRealTimers();
    };
  });

  it("is_off_until_the_person_asks_for_it", async () => {
    ui.hideSeen = false;
    expect(await seenFilter()).toBeNull();
    expect(seenTitles).not.toHaveBeenCalled();
  });

  // Finished with the row on screen: it stays there until the page is opened again.
  it("keeps_to_what_was_seen_when_the_row_was_filled", async () => {
    seenTitles.mockResolvedValue(["tt1"]);
    await refreshSeen();
    const hidden = (await seenFilter())!;
    noteSeen([mark("tt2")], true);
    expect([hidden("tt1"), hidden("tt2"), hidden("tt3")]).toEqual([true, false, false]);
  });

  it("keeps_a_series_with_a_new_episode", async () => {
    seenTitles.mockResolvedValue(["tt1"]);
    await refreshSeen();
    newEpisodeOf("tt1");
    expect((await seenFilter())!("tt1")).toBe(false);
  });

  it("waits_a_moment_for_the_first_answer", async () => {
    const answers = later();
    session.active = 7;
    const filter = seenFilter();
    await settle();
    answers[0](["tt1"]);
    expect((await filter)!("tt1")).toBe(true);
  });

  // Back from the player: the page asks as it opens, before its rows fill.
  it("knows_of_a_title_finished_just_before_the_page_opened", async () => {
    const answers = later();
    void refreshSeen();
    const filter = seenFilter();
    await settle();
    answers[0](["tt1"]);
    expect((await filter)!("tt1")).toBe(true);
  });

  it("shows_everything_when_the_answer_takes_too_long", async () => {
    vi.useFakeTimers();
    later();
    session.active = 8;
    const filter = seenFilter();
    await vi.advanceTimersByTimeAsync(SEEN_WAIT_MS);
    expect(await filter).toBeNull();
  });
});
