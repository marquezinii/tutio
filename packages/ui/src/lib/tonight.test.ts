import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { drawn, eveningOf, forgetTonight, nextFor, readWish, TonightVisit, type TonightBackend } from "./tonight.svelte";
import type { MetaPreview, Tonight, TonightPick } from "./types";

const meta = (id: string): MetaPreview => ({ id, type: "movie", name: `Title ${id}`, genres: [] });
const pick = (id: string, place: TonightPick["place"] = "more"): TonightPick => ({
  meta: meta(id),
  place,
  reason: { why: "popular" },
  shares: [],
  minutes: 100,
  resume: null,
});

/** `ids`: "a" for one more title, "a:safe" for one with a place of its own. */
function answer(ids: string[], extra: Partial<Tonight> = {}): Tonight {
  return {
    picks: ids.map((x) => {
      const [id, place] = x.split(":") as [string, TonightPick["place"] | undefined];
      return pick(id, place);
    }),
    knows: "enough",
    moods: ["laugh", "edge"],
    stale: false,
    offline: false,
    noCatalogs: false,
    kids: false,
    blocked: null,
    ...extra,
  };
}

/** A promise answered by hand. */
function pending<T>() {
  let answer!: (v: T) => void;
  let fail!: (e: unknown) => void;
  const promise = new Promise<T>((r, j) => ((answer = r), (fail = j)));
  return { promise, answer, fail };
}

const backend = (tonight: TonightBackend["tonight"]) => ({
  tonight: vi.fn(tonight),
  mark: vi.fn(async () => {}),
  unmark: vi.fn(async () => {}),
});
const any = { minutes: null, mood: null };
const ids = (v: TonightVisit) => v.seats.map((p) => p?.meta.id ?? null);
const settle = () => vi.advanceTimersByTimeAsync(0);

beforeEach(() => {
  vi.useFakeTimers();
  forgetTonight();
});
afterEach(() => vi.useRealTimers());

describe("the three answers", () => {
  it("the_first_three_show_and_the_rest_wait", async () => {
    const b = backend(async () => answer(["a:safe", "b:saved", "c:different", "d", "e"]));
    const v = new TonightVisit(b, 1, false, any);
    await v.open();
    expect(ids(v)).toEqual(["a", "b", "c"]);
    expect(v.view).toBe("cards");
    expect(b.tonight.mock.calls).toEqual([[null, null, eveningOf(), false]]);
  });

  it("late_answers_move_nothing_that_is_on_screen", async () => {
    const found = pending<Tonight>();
    const v = new TonightVisit(
      backend((_t, _m, _e, refresh) => (refresh ? found.promise : Promise.resolve(answer(["a:safe", "b", "c"], { stale: true })))),
      1,
      false,
      any,
    );
    const opened = v.open();
    await settle();
    expect(ids(v)).toEqual(["a", "b", "c"]);
    expect(v.searching).toBe(true);
    found.answer(answer(["x:safe", "a:safe", "b", "c", "y"]));
    await opened;
    expect(ids(v)).toEqual(["a", "b", "c"]);
    expect(v.searching).toBe(false);
    // They are there for the next "not this one".
    v.next("a");
    expect(ids(v)).toEqual(["x", "b", "c"]);
  });

  it("with_less_than_three_the_search_gets_a_moment_and_then_what_there_is_shows", async () => {
    const found = pending<Tonight>();
    const v = new TonightVisit(
      backend((_t, _m, _e, refresh) => (refresh ? found.promise : Promise.resolve(answer(["a:unfinished"], { stale: true })))),
      1,
      false,
      any,
      2500,
    );
    const opened = v.open();
    await settle();
    expect(v.view).toBe("looking");
    await vi.advanceTimersByTimeAsync(2500);
    // The empty places are still being looked for.
    expect([v.view, ids(v), v.searching]).toEqual(["cards", ["a", null, null], true]);
    found.answer(answer(["s:safe", "a:unfinished", "d:different"]));
    await opened;
    expect([ids(v), v.searching]).toEqual([["a", "s", "d"], false]);
  });

  it("three_titles_already_begun_wait_for_something_new", async () => {
    const found = pending<Tonight>();
    const begun = ["a:unfinished", "b:unfinished", "c:unfinished"];
    const v = new TonightVisit(
      backend((_t, _m, _e, refresh) => (refresh ? found.promise : Promise.resolve(answer(begun, { stale: true })))),
      1,
      false,
      any,
      2500,
    );
    const opened = v.open();
    await settle();
    expect(v.view).toBe("looking");
    // The moods can be asked for meanwhile.
    expect(v.moods).toEqual(["laugh", "edge"]);
    await vi.advanceTimersByTimeAsync(2500);
    expect(ids(v), "one of a kind, and room for the others").toEqual(["a", null, null]);
    found.answer(answer(["s:safe", "a:unfinished", "d:different", "b:unfinished", "c:unfinished"]));
    await opened;
    expect(ids(v)).toEqual(["a", "s", "d"]);
  });

  it("an_answer_in_time_shows_in_its_own_order", async () => {
    const v = new TonightVisit(
      backend(async (_t, _m, _e, refresh) =>
        refresh ? answer(["s:safe", "a:unfinished", "d:different"]) : answer(["a:unfinished"], { stale: true }),
      ),
      1,
      false,
      any,
    );
    await v.open();
    expect(ids(v)).toEqual(["s", "a", "d"]);
  });

  it("another_wish_drops_the_answer_to_the_one_before", async () => {
    const slow = pending<Tonight>();
    const v = new TonightVisit(
      backend((minutes) => (minutes === 45 ? slow.promise : Promise.resolve(answer(["b", "c", "d"])))),
      1,
      false,
      { minutes: 45, mood: null },
    );
    const first = v.open();
    await v.ask({ minutes: 90, mood: null });
    slow.answer(answer(["a", "a2", "a3"]));
    await first;
    expect(ids(v)).toEqual(["b", "c", "d"]);
  });

  it("the_cards_stay_until_the_next_answer_is_there", async () => {
    const next = pending<Tonight>();
    const v = new TonightVisit(
      backend((minutes) => (minutes ? next.promise : Promise.resolve(answer(["a", "b", "c"])))),
      1,
      false,
      any,
    );
    await v.open();
    const asked = v.ask({ minutes: 90, mood: null });
    expect([v.view, ids(v)]).toEqual(["cards", ["a", "b", "c"]]);
    next.answer(answer(["b", "d"]));
    await asked;
    expect(ids(v)).toEqual(["b", "d"]);
  });

  it("coming_back_finds_the_same_three_and_what_was_turned_down_stays_down", async () => {
    const b = backend(async () => answer(["a", "b", "c", "d"]));
    const v = new TonightVisit(b, 1, false, any);
    await v.open();
    v.next("a");
    expect(ids(v)).toEqual(["d", "b", "c"]);
    v.close();
    const again = new TonightVisit(b, 1, false, any);
    expect([again.view, ids(again)]).toEqual(["cards", ["d", "b", "c"]]);
    await again.open();
    expect(ids(again)).toEqual(["d", "b", "c"]);
    // Somebody else's evening is their own.
    const other = new TonightVisit(b, 2, false, any);
    expect(other.view).toBe("looking");
    await other.open();
    expect(ids(other)).toEqual(["a", "b", "c"]);
  });

  it("another_evening_starts_afresh_and_the_small_hours_belong_to_the_one_before", async () => {
    vi.setSystemTime(new Date(2026, 11, 26, 21, 0));
    const b = backend(async () => answer(["a", "b", "c", "d"]));
    const visit = () => new TonightVisit(b, 1, false, any);
    const v = visit();
    await v.open();
    v.next("a");
    const tonight = eveningOf();
    expect(b.tonight).toHaveBeenLastCalledWith(null, null, tonight, false);
    vi.setSystemTime(new Date(2026, 11, 27, 2, 0));
    expect(ids(visit())).toEqual(["d", "b", "c"]);
    // The app was left open.
    vi.setSystemTime(new Date(2026, 11, 27, 20, 0));
    const next = visit();
    expect(next.view).toBe("looking");
    await next.open();
    expect(b.tonight).toHaveBeenLastCalledWith(null, null, tonight + 1, false);
    expect(ids(next)).toEqual(["a", "b", "c"]);
  });

  it("what_was_watched_meanwhile_leaves_its_place", async () => {
    let picks = ["a", "b", "c", "d"];
    const b = backend(async () => answer(picks));
    const v = new TonightVisit(b, 1, false, any);
    await v.open();
    v.close();
    picks = ["b", "c", "d"];
    const back = new TonightVisit(b, 1, false, any);
    await back.open();
    expect(ids(back)).toEqual(["d", "b", "c"]);
  });

  it("a_mood_the_profile_cannot_ask_for_is_let_go", async () => {
    // Its mark as a kids profile came while the page was open.
    const b = backend(async (_t, mood) => answer(mood ? [] : ["a", "b", "c"], { moods: ["laugh"], kids: true }));
    const v = new TonightVisit(b, 1, true, { minutes: 90, mood: "scared" });
    await v.open();
    expect(v.wish).toEqual({ minutes: 90, mood: null });
    expect(ids(v)).toEqual(["a", "b", "c"]);
  });
});

describe("turning one down", () => {
  it("the_next_of_its_place_comes_then_any_other", () => {
    const picks = answer(["a:safe", "b:saved", "c:different", "d", "e:saved", "f"]).picks;
    const taken = new Set(["a", "b", "c"]);
    expect(nextFor("saved", picks, taken)?.meta.id).toBe("e");
    expect(nextFor("safe", picks, taken)?.meta.id).toBe("d");
    expect(nextFor("different", picks, new Set([...taken, "d", "f"]))?.meta.id).toBe("e");
    expect(nextFor("safe", picks, new Set([...taken, "d", "e", "f"]))).toBeNull();
  });

  it("with_all_of_them_turned_down_it_can_start_over", async () => {
    const v = new TonightVisit(backend(async () => answer(["a", "b"])), 1, false, any);
    await v.open();
    v.next("a");
    expect(ids(v)).toEqual(["b"]);
    v.next("b");
    expect(v.view).toBe("allOut");
    v.startOver();
    expect([v.view, ids(v)]).toEqual(["cards", ["a", "b"]]);
  });

  it("not_interested_is_kept_and_undo_puts_it_back_where_it_was", async () => {
    const b = backend(async () => answer(["a", "b", "c", "d"]));
    const v = new TonightVisit(b, 1, false, any);
    await v.open();
    await v.refuse("b");
    expect(b.mark).toHaveBeenCalledWith(meta("b"), "notInterested");
    expect(ids(v)).toEqual(["a", "d", "c"]);
    // Starting over doesn't bring it back: it was said for good.
    v.startOver();
    expect(ids(v)).toEqual(["a", "c", "d"]);
    await v.undo("b");
    expect(b.unmark).toHaveBeenCalledWith("b");
    expect(ids(v)).toEqual(["a", "b", "d"]);
  });

  it("one_turned_down_under_another_mood_does_not_come_back_with_the_wish_before", async () => {
    let slow: Promise<Tonight> | undefined;
    const b = backend((_t, mood) => slow ?? Promise.resolve(answer(mood ? ["a", "x", "y", "z"] : ["a", "b", "c", "d"])));
    const v = new TonightVisit(b, 1, false, any);
    await v.open();
    await v.ask({ minutes: null, mood: "laugh" });
    v.next("a");
    expect(ids(v)).toEqual(["z", "x", "y"]);
    // Back to the first wish, while its answer is on its way.
    const late = pending<Tonight>();
    slow = late.promise;
    const asked = v.ask(any);
    expect(ids(v)).toEqual(["d", "b", "c"]);
    late.answer(answer(["a", "b", "c", "d"]));
    await asked;
    expect(ids(v)).toEqual(["d", "b", "c"]);
  });

  it("one_allowed_again_elsewhere_is_back_on_the_next_visit", async () => {
    let picks = ["a", "b", "c", "d"];
    const b = backend(async () => answer(picks));
    const v = new TonightVisit(b, 1, false, any);
    await v.open();
    await v.refuse("a");
    picks = ["b", "c", "d"];
    v.close();
    const next = new TonightVisit(b, 1, false, any);
    await next.open();
    expect(ids(next)).toEqual(["d", "b", "c"]);
    next.close();
    // "Allow again", on the For you page.
    picks = ["a", "b", "c", "d"];
    const back = new TonightVisit(b, 1, false, any);
    await back.open();
    expect(back.left.map((p) => p.meta.id)).toEqual(["a", "b", "c", "d"]);
  });

  it("one_that_could_not_be_saved_comes_back", async () => {
    const b = backend(async () => answer(["a", "b", "c", "d"]));
    b.mark.mockRejectedValueOnce(new Error("full"));
    const v = new TonightVisit(b, 1, false, any);
    await v.open();
    await expect(v.refuse("b")).rejects.toThrow("full");
    expect(ids(v)).toEqual(["a", "b", "c"]);
  });
});

describe("when there is nothing to show", () => {
  const opened = async (a: Tonight) => {
    forgetTonight();
    const v = new TonightVisit(backend(async () => a), 1, false, any);
    await v.open();
    return v.view;
  };
  it("it_says_why", async () => {
    expect(await opened(answer([]))).toBe("nothing");
    expect(await opened(answer([], { offline: true }))).toBe("unreachable");
    expect(await opened(answer([], { noCatalogs: true }))).toBe("noAddons");
    expect(await opened(answer([], { blocked: "resting" }))).toBe("blocked");
    // What was begun or saved needs no add-on to be suggested.
    expect(await opened(answer(["a"], { noCatalogs: true }))).toBe("cards");
  });

  it("nobody_answering_is_told_from_nothing_that_fits", async () => {
    const v = new TonightVisit(
      backend((_t, _m, _e, refresh) => (refresh ? Promise.reject(new Error("down")) : Promise.resolve(answer([], { stale: true })))),
      1,
      false,
      any,
    );
    await v.open();
    expect(v.view).toBe("unreachable");
  });

  it("a_device_that_cannot_be_read_can_be_asked_again", async () => {
    let broken = true;
    const v = new TonightVisit(
      backend(async () => {
        if (broken) throw new Error("database");
        return answer(["a", "b", "c"]);
      }),
      1,
      false,
      any,
    );
    await v.open();
    expect(v.view).toBe("unreachable");
    broken = false;
    await v.open();
    expect(v.view).toBe("cards");
  });
});

describe("surprise me", () => {
  it("every_title_comes_once_before_any_comes_again", () => {
    const picks = answer(["a", "b", "c"]).picks;
    const seen = new Set<string>();
    const first = [1, 2, 3].map(() => drawn(picks, seen, () => 0.5)!.meta.id);
    expect([...first].sort()).toEqual(["a", "b", "c"]);
    // Around again, but not with the one that is on screen.
    expect(drawn(picks, seen, () => 0.999)!.meta.id).not.toBe(first[2]);
  });

  it("the_best_ones_come_more_often", () => {
    const picks = answer(["a", "b", "c", "d", "e", "f"]).picks;
    const times = new Map<string, number>();
    for (let i = 0; i < 600; i++) {
      const id = drawn(picks, new Set(), () => (i + 0.5) / 600)!.meta.id;
      times.set(id, (times.get(id) ?? 0) + 1);
    }
    expect(times.get("a")!).toBeGreaterThan(times.get("f")!);
    expect([...times.keys()].sort(), "and any may come").toEqual(["a", "b", "c", "d", "e", "f"]);
  });

  it("nothing_to_draw_from_is_nothing", () => {
    expect(drawn([], new Set())).toBeNull();
  });

  it("what_was_turned_down_is_not_drawn", async () => {
    const v = new TonightVisit(backend(async () => answer(["a", "b"])), 1, false, any);
    await v.open();
    v.next("a");
    expect([v.surprise()?.meta.id, v.surprise()?.meta.id]).toEqual(["b", "b"]);
  });
});

describe("the last choice", () => {
  it("is_read_back_and_a_damaged_one_is_any", () => {
    expect(readWish('{"minutes":90,"mood":"laugh"}')).toEqual({ minutes: 90, mood: "laugh" });
    for (const bad of [null, "", "{", "[]", '{"minutes":"90"}', '{"minutes":7,"mood":"sad"}'])
      expect(readWish(bad)).toEqual({ minutes: null, mood: null });
  });

  it("a_link_with_a_time_goes_before_it", () => {
    const at = (q: string) => readWish('{"minutes":90,"mood":"laugh"}', new URLSearchParams(q));
    expect(at("time=45")).toEqual({ minutes: 45, mood: "laugh" });
    expect(at("time=any")).toEqual({ minutes: null, mood: "laugh" });
    expect(at("time=7")).toEqual({ minutes: 90, mood: "laugh" });
  });
});
