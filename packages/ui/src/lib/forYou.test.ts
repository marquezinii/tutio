import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ForYouVisit, forgetForYou, reasonText, type ForYouBackend } from "./forYou.svelte";
import { anyTitle } from "./refine";
import { setLocale } from "./i18n/index.svelte";
import type { ForYou, MetaPreview, Reason } from "./types";

const meta = (id: string): MetaPreview => ({ id, type: "series", name: `Title ${id}`, genres: [] });
const because: Reason = { why: "title", how: "finished", id: "s", type: "series", name: "Dark", poster: null, episodes: 26 };

function page(ids: string[], extra: Partial<ForYou> = {}): ForYou {
  return {
    knows: "enough",
    known: 9,
    best: ids.slice(0, 2).map((id) => ({ meta: meta(id), reason: because, shares: [] })),
    rows: ids.length > 1 ? [{ reason: because, shares: [], items: ids.slice(1).map(meta) }] : [],
    stale: null,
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

const backend = (forYou: ForYouBackend["forYou"]) => ({
  forYou: vi.fn(forYou),
  mark: vi.fn(async () => {}),
  unmark: vi.fn(async () => {}),
});
const ids = (v: ForYouVisit) => v.rows.flatMap((r) => r.items.map((m) => m.id));

beforeEach(() => {
  vi.useFakeTimers();
  forgetForYou();
});
afterEach(() => vi.useRealTimers());

it("filters both the featured title and the rows without changing taste or ranking", async () => {
  const p = page(["a", "b", "c", "d"]);
  for (const item of p.rows[0].items.slice(1)) Object.assign(item, { genres: ["Drama"], imdbRating: "8.3", releaseInfo: "2018–2022" });
  const b = backend(async () => p);
  const visit = new ForYouVisit(b, 1, false);
  await visit.open();
  visit.filters = { genre: "Drama", rating: 8, year: "2018" };
  expect(visit.highlight?.meta.id).toBe("c");
  expect(ids(visit)).toEqual(["d"]);
  visit.filters = { ...visit.filters, rating: 9 };
  expect(visit.highlight).toBeNull();
  expect(ids(visit)).toEqual([]);
  expect(visit.view(false)).toBe("page");
  expect(b.mark).not.toHaveBeenCalled();
});

// TMDB's suggestions come without IMDb's rating: "7+" can't tell a bad title from an unknown one.
it("counts_the_titles_a_rating_leaves_out_for_having_none", async () => {
  const p = page(["a", "b", "c", "d"]);
  const [b, c, d] = p.rows[0].items;
  Object.assign(b, { releaseInfo: "2018" });
  Object.assign(c, { releaseInfo: "2018", imdbRating: "8.3" });
  Object.assign(d, { releaseInfo: "2020" });
  const visit = new ForYouVisit(backend(async () => p), 1, false);
  await visit.open();
  expect(visit.unrated).toBe(0);
  visit.filters = { ...anyTitle, rating: 7 };
  // "b" is on the page twice, as the second best and in its row.
  expect(visit.unrated).toBe(3);
  visit.filters = { ...anyTitle, rating: 7, year: "2018" };
  expect(visit.unrated).toBe(1);
  await visit.refuse(b);
  expect(visit.unrated).toBe(0);
});

it("the_filters_are_back_with_the_page_and_only_with_it", async () => {
  const b = backend(async () => page(["a", "b"]));
  const visit = new ForYouVisit(b, 1, false);
  await visit.open();
  const chosen = { ...anyTitle, genre: "Comedy" };
  visit.filters = chosen;
  expect(new ForYouVisit(b, 1, false, true).filters).toEqual(chosen);
  expect(new ForYouVisit(b, 2, false, true).filters, "another profile's").toEqual(anyTitle);
  expect(new ForYouVisit(b, 1, false).filters, "opened from the menu").toEqual(anyTitle);
  expect(new ForYouVisit(b, 1, false, true).filters, "and nothing left of the old ones").toEqual(anyTitle);
});

describe("opening the For you page", () => {
  it("what_is_kept_shows_without_asking_anybody", async () => {
    const b = backend(async () => page(["a", "b", "c"]));
    const v = new ForYouVisit(b, 1, false);
    await v.open();
    expect(v.best?.meta.id).toBe("a");
    expect(ids(v)).toEqual(["b", "c"]);
    expect(b.forYou.mock.calls).toEqual([[false]]);
  });

  it("the_first_visit_says_it_is_looking_until_the_titles_come", async () => {
    const found = pending<ForYou>();
    const v = new ForYouVisit(backend((r) => (r ? found.promise : Promise.resolve(page([], { stale: "never" })))), 1, false);
    const opened = v.open();
    await vi.advanceTimersByTimeAsync(0);
    expect(v.searching).toBe(true);
    expect(v.page).toBeNull();
    found.answer(page(["a", "b"]));
    await opened;
    expect(v.searching).toBe(false);
    expect(v.best?.meta.id).toBe("a");
  });

  it("a_day_old_page_shows_at_once_and_refreshes_for_the_next_visit", async () => {
    const found = pending<ForYou>();
    const b = backend((r) => (r ? found.promise : Promise.resolve(page(["a", "b"], { stale: "age" }))));
    const v = new ForYouVisit(b, 1, false);
    await v.open();
    expect(v.best?.meta.id).toBe("a");
    found.answer(page(["x", "y"]));
    await vi.advanceTimersByTimeAsync(0);
    expect(v.best?.meta.id, "nothing moves under the eyes").toBe("a");
    expect(b.forYou.mock.calls).toEqual([[false], [true]]);
  });

  it("a_new_favourite_gets_a_moment_and_no_more", async () => {
    const quick = new ForYouVisit(
      backend(async (r) => (r ? page(["new", "b"]) : page(["a", "b"], { stale: "taste" }))),
      1,
      false,
    );
    await quick.open();
    expect(quick.best?.meta.id).toBe("new");

    const slow = new ForYouVisit(
      backend((r) => (r ? new Promise(() => {}) : Promise.resolve(page(["a", "b"], { stale: "taste" })))),
      2,
      false,
      false,
      2500,
    );
    const opened = slow.open();
    await vi.advanceTimersByTimeAsync(2400);
    expect(slow.page).toBeNull();
    await vi.advanceTimersByTimeAsync(200);
    await opened;
    expect(slow.best?.meta.id).toBe("a");
  });

  it("offline_with_nothing_kept_is_said", async () => {
    const v = new ForYouVisit(
      backend((r) => (r ? Promise.reject(new Error("no")) : Promise.resolve(page([], { stale: "never" })))),
      1,
      false,
    );
    await v.open();
    expect(v.page?.offline).toBe(true);
    expect(v.searching).toBe(false);
  });

  it("an_unreadable_database_fails_and_try_again_works", async () => {
    let broken = true;
    const v = new ForYouVisit(
      backend(async () => {
        if (broken) throw new Error("locked");
        return page(["a", "b"]);
      }),
      1,
      false,
    );
    await v.open();
    expect(v.failed).toBe(true);
    broken = false;
    await v.search();
    expect(v.failed).toBe(false);
    expect(v.best?.meta.id).toBe("a");
  });

  it("a_blocked_kids_profile_does_not_go_looking", async () => {
    const b = backend(async () => page([], { stale: "never", blocked: "no_tmdb" }));
    const v = new ForYouVisit(b, 1, false);
    await v.open();
    expect(v.page?.blocked).toBe("no_tmdb");
    expect(b.forYou).toHaveBeenCalledTimes(1);
  });
});

describe("a profile switched while it loads", () => {
  it("the_late_answer_is_dropped", async () => {
    const old = pending<ForYou>();
    const ana = new ForYouVisit(backend(() => old.promise), 1, false);
    const opened = ana.open();
    ana.close();
    const bia = new ForYouVisit(backend(async () => page(["hers", "b"])), 2, false);
    await bia.open();
    old.answer(page(["his", "b"]));
    await opened;
    expect(ana.page).toBeNull();
    expect(bia.best?.meta.id).toBe("hers");
    // And it isn't remembered for either of them.
    expect(new ForYouVisit(backend(() => old.promise), 1, false).page).toBeNull();
  });

  it("coming_back_paints_the_same_profiles_page_at_once", async () => {
    await new ForYouVisit(backend(async () => page(["a", "b"])), 1, false).open();
    expect(new ForYouVisit(backend(async () => page([])), 1, false).best?.meta.id).toBe("a");
    expect(new ForYouVisit(backend(async () => page([])), 2, false).page).toBeNull();
  });

  it("leaving_and_coming_back_asks_once", async () => {
    const found = pending<ForYou>();
    const b = backend((r) => (r ? found.promise : Promise.resolve(page([], { stale: "never" }))));
    const first = new ForYouVisit(b, 1, false);
    first.open();
    await vi.advanceTimersByTimeAsync(0);
    first.close();
    const second = new ForYouVisit(b, 1, false);
    const opened = second.open();
    await vi.advanceTimersByTimeAsync(0);
    found.answer(page(["a", "b"]));
    await opened;
    expect(second.best?.meta.id).toBe("a");
    expect(b.forYou.mock.calls.filter(([r]) => r)).toHaveLength(1);
  });
});

describe("what the page shows", () => {
  const view = async (kept: ForYou, adjusting = false) => {
    forgetForYou();
    const v = new ForYouVisit(backend(async () => kept), 1, false);
    await v.open();
    return v.view(adjusting);
  };

  it("a_blocked_kids_profile_sees_neither_the_page_nor_the_adjust_view", async () => {
    for (const blocked of ["no_tmdb", "off", "resting"] as const)
      for (const adjusting of [false, true]) {
        expect(await view(page([], { knows: "cold", blocked }), adjusting)).toBe("blocked");
        expect(await view(page(["a", "b"], { blocked }), adjusting)).toBe("blocked");
      }
  });

  it("each_state_has_its_view", async () => {
    expect(await view(page(["a", "b"]))).toBe("page");
    expect(await view(page(["a", "b"]), true)).toBe("adjust");
    expect(await view(page([], { knows: "cold" }))).toBe("pick");
    expect(await view(page([], { knows: "cold" }), true)).toBe("pick");
    expect(await view(page([], { knows: "cold", noCatalogs: true }))).toBe("noAddons");
    expect(await view(page([], { noCatalogs: true }))).toBe("noAddons");
    expect(await view(page([], { offline: true }))).toBe("unreachable");
    expect(await view(page([]))).toBe("nothing");
  });

  it("adjusting_does_not_wait_for_new_titles", async () => {
    const found = pending<ForYou>();
    const v = new ForYouVisit(
      backend((r) => (r ? found.promise : Promise.resolve(page([], { stale: "never" })))),
      1,
      false,
    );
    expect(v.view(true), "until this device answered, whether it may be shown isn't known").toBe("looking");
    v.open();
    await vi.advanceTimersByTimeAsync(0);
    expect(v.view(false)).toBe("looking");
    expect(v.view(true)).toBe("adjust");
  });

  it("a_page_from_before_the_kids_mark_is_not_painted_again", async () => {
    await new ForYouVisit(backend(async () => page(["a", "b"])), 1, false).open();
    const kid = new ForYouVisit(backend(async () => page([], { blocked: "resting" })), 1, true);
    expect(kid.page).toBeNull();
    expect(kid.view(true)).toBe("looking");
  });

  it("an_answer_is_remembered_for_whom_it_was_filtered", async () => {
    // The kids mark just came off by sync: the backend knows, this page's visit doesn't yet.
    const visit = new ForYouVisit(backend(async () => page(["grown", "up"], { kids: false })), 1, true);
    await visit.open();
    // The mark is on again: what was meant for the adult isn't painted.
    expect(new ForYouVisit(backend(async () => page([])), 1, true).page).toBeNull();
    expect(new ForYouVisit(backend(async () => page([])), 1, false).best?.meta.id).toBe("grown");
  });
});

describe("not interested", () => {
  it("the_title_goes_at_once_and_undo_brings_it_back", async () => {
    const b = backend(async () => page(["a", "b", "c"]));
    const v = new ForYouVisit(b, 1, false);
    await v.open();
    const saving = v.refuse(meta("a"));
    expect(v.best?.meta.id, "the next best opens the page").toBe("b");
    expect(ids(v), "and isn't repeated below").toEqual(["c"]);
    await saving;
    expect(b.mark).toHaveBeenCalledWith(expect.objectContaining({ id: "a" }), "notInterested");
    await v.undo("a");
    expect(b.unmark).toHaveBeenCalledWith("a");
    expect(v.best?.meta.id).toBe("a");
  });

  it("a_title_that_could_not_be_saved_comes_back", async () => {
    const b = backend(async () => page(["a", "b", "c"]));
    b.mark.mockRejectedValueOnce(new Error("disk full"));
    const v = new ForYouVisit(b, 1, false);
    await v.open();
    await expect(v.refuse(meta("c"))).rejects.toThrow();
    expect(ids(v)).toEqual(["b", "c"]);
  });

  it("a_title_allowed_again_in_the_adjust_view_is_back", async () => {
    const v = new ForYouVisit(backend(async () => page(["a", "b", "c"])), 1, false);
    await v.open();
    await v.refuse(meta("a"));
    // Taken back outside the page: what the backend answers now counts, not what was refused.
    await v.again();
    expect(v.best?.meta.id).toBe("a");
  });

  it("with_every_best_match_refused_the_rows_give_the_next", async () => {
    const v = new ForYouVisit(backend(async () => page(["a", "b", "c", "d"])), 1, false);
    await v.open();
    await v.refuse(meta("a"));
    await v.refuse(meta("b"));
    expect(v.best).toEqual({ meta: meta("c"), reason: because, shares: [] });
    expect(ids(v)).toEqual(["d"]);
  });

  it("a_row_left_empty_goes_away", async () => {
    const v = new ForYouVisit(backend(async () => page(["a", "b"])), 1, false);
    await v.open();
    await v.refuse(meta("b"));
    expect(v.rows).toEqual([]);
  });
});

describe("the words of a reason", () => {
  const name = (x: { name: string }) => x.name;
  afterEach(() => setLocale("en"));

  it("says_what_was_done_with_the_title", () => {
    const say = (r: Partial<Extract<Reason, { why: "title" }>>) =>
      reasonText({ ...because, ...r } as Reason, ["Mystery", "Crime"], name);
    expect(say({})).toEqual({ text: "Because you finished Dark", note: "Mystery, Crime" });
    expect(say({ how: "watched" }).text).toBe("Because you watched Dark");
    expect(say({ how: "episodes", episodes: 1 }).text).toBe("Because you watched 1 episode of Dark");
    expect(say({ how: "episodes", episodes: 12 }).text).toBe("Because you watched 12 episodes of Dark");
    expect(say({ how: "liked" }).text).toBe("Because you like Dark");
  });

  it("names_people_genres_and_languages", () => {
    const titles = ["Narcos", "The Last of Us"].map((n) => ({ id: n, type: "series", name: n }));
    expect(reasonText({ why: "person", name: "Pedro Pascal", directs: false, titles }, [], name)).toEqual({
      text: "With Pedro Pascal",
      note: "as in Narcos and The Last of Us",
    });
    const genre: Reason = { why: "genre", genre: "Crime", type: "series", decade: 2010, finished: true, count: 5 };
    expect(reasonText(genre, [], name).text).toBe("Crime series from the 2010s, like the ones you finish");
    expect(reasonText({ ...genre, decade: null, finished: false, type: "movie" }, [], name).text).toBe(
      "Crime movies, like the ones you watch",
    );
    expect(reasonText({ why: "origin", language: "ko", count: 3 }, [], name).text).toBe(
      "In Korean, like 3 titles you watched",
    );
  });

  it("says_what_makes_an_answer_for_tonight", async () => {
    vi.setSystemTime(new Date("2026-12-20T20:00:00Z"));
    const saved = (days: number) =>
      reasonText({ why: "saved", at: Date.now() / 1000 - days * 86_400 - 60 }, [], name).text;
    expect(reasonText({ why: "unfinished", minutes: 38 }, [], name).text).toBe("You stopped with 38 min to go");
    expect(reasonText({ why: "unfinished", minutes: 95 }, [], name).text).toBe("You stopped with 1h 35m to go");
    expect(reasonText({ why: "next" }, [], name).text).toBe("Next episode");
    expect([0, 1, 13, 21, 70, 800].map(saved)).toEqual([
      "Saved today",
      "Saved yesterday",
      "Saved 13 days ago",
      "Saved 3 weeks ago",
      "Saved 2 months ago",
      "Saved 2 years ago",
    ]);
    // Older libraries don't say when.
    expect(reasonText({ why: "saved", at: null }, [], name).text).toBe("Saved for later");
    const titles = ["Dark", "Narcos"].map((n) => ({ id: n, type: "series", name: n }));
    expect(reasonText({ why: "unlike", titles }, [], name)).toEqual({
      text: "Nothing like Dark or Narcos",
      note: "the last ones you watched",
    });
    await setLocale("de");
    expect(saved(21), "the sentence starts with a capital").toBe("Vor 3 Wochen gespeichert");
    await setLocale("pt-BR");
    expect(saved(40)).toBe("Salvo há 5 semanas");
  });

  it("reads_well_in_portuguese_and_spanish", async () => {
    const genre: Reason = { why: "genre", genre: "Horror", type: "movie", decade: null, finished: false, count: 5 };
    await setLocale("pt-BR");
    expect(reasonText(genre, [], name).text).toBe("Filmes de terror, como os que você assiste");
    expect(reasonText({ why: "origin", language: "ko", count: 3 }, [], name).text).toBe(
      "Em coreano, como 3 títulos que você viu",
    );
    await setLocale("es");
    expect(reasonText({ ...genre, genre: "War" }, [], name).text).toBe("Películas de guerra, como las que ves");
  });
});

it("clearing the cache retires both recommendations and pending lookups", async () => {
  const { cacheClear } = await import("./cache");
  const old = pending<ForYou>();
  const b = backend(() => old.promise);
  await new ForYouVisit(backend(async () => page(["old"])), 1, false).open();
  const pendingVisit = new ForYouVisit(b, 1, false).search();
  cacheClear();
  const fresh = new ForYouVisit(backend(async () => page(["new"])), 1, false);
  expect(fresh.page).toBeNull();
  await fresh.search();
  old.answer(page(["old"]));
  await pendingVisit;
  expect(new ForYouVisit(b, 1, false).best?.meta.id).toBe("new");
});
