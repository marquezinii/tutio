import { beforeEach, describe, expect, it, vi } from "vitest";
import { LibraryButton } from "./libraryButton.svelte";
import type { LibraryItem, MetaPreview } from "./types";

/** A promise the test settles by hand. */
function later<T>() {
  let resolve!: (v: T) => void;
  let reject!: (e: unknown) => void;
  const promise = new Promise<T>((res, rej) => ((resolve = res), (reject = rej)));
  return { promise, resolve, reject };
}
const flush = () => new Promise((r) => setTimeout(r, 0));
const item = (metaId: string) => ({ metaId, metaType: "movie", name: metaId, addedAt: 1 }) as LibraryItem;
const title = (id: string): MetaPreview => ({ id, type: "movie", name: id, genres: [] });

let reads: ReturnType<typeof later<LibraryItem[]>>[];
let saves: ReturnType<typeof later<void>>[];
const list = vi.fn(() => {
  const r = later<LibraryItem[]>();
  reads.push(r);
  return r.promise;
});
const add = vi.fn((_m: MetaPreview) => {
  const s = later<void>();
  saves.push(s);
  return s.promise;
});
const remove = vi.fn((_id: string) => {
  const s = later<void>();
  saves.push(s);
  return s.promise;
});
const readFailed = vi.fn();
const button = () => new LibraryButton({ list, add, remove }, readFailed);

beforeEach(() => {
  reads = [];
  saves = [];
  vi.clearAllMocks();
});

describe("the title page's library button", () => {
  it("is_unknown_until_the_library_answers", async () => {
    const b = button();
    b.open("A");
    expect(b.saved).toBeNull();
    reads[0].resolve([item("A")]);
    await flush();
    expect(b.saved).toBe(true);
  });

  it("a_title_change_forgets_the_previous_titles_state", async () => {
    const b = button();
    b.open("A");
    reads[0].resolve([item("A")]);
    await flush();
    expect(b.saved).toBe(true);
    b.open("B");
    expect(b.saved).toBeNull();
  });

  it("a_late_answer_for_an_older_title_is_ignored", async () => {
    const b = button();
    b.open("A");
    b.open("B");
    reads[0].resolve([item("A"), item("B")]);
    await flush();
    expect(b.saved).toBeNull();
    reads[1].resolve([]);
    await flush();
    expect(b.saved).toBe(false);
  });

  // While the state is unknown a click can't know whether it means add or remove.
  it("a_click_while_unknown_sends_nothing", async () => {
    const b = button();
    b.open("A");
    await b.toggle(title("A"));
    expect(add).not.toHaveBeenCalled();
    expect(remove).not.toHaveBeenCalled();
    expect(b.saved).toBeNull();
  });

  // The library is read again (sync landed): the click made before that answer wins.
  it("a_click_made_before_the_answer_wins_over_the_late_list", async () => {
    const b = button();
    b.open("A");
    reads[0].resolve([]);
    await flush();
    b.refresh();
    const click = b.toggle(title("A"));
    expect(add).toHaveBeenCalledTimes(1);
    expect(b.saved).toBe(true);
    reads[1].resolve([]);
    await flush();
    expect(b.saved).toBe(true);
    saves[0].resolve();
    await click;
    expect(b.saved).toBe(true);
  });

  it("a_failed_save_goes_back_and_is_reported", async () => {
    const b = button();
    b.open("A");
    reads[0].resolve([item("A")]);
    await flush();
    const click = b.toggle(title("A"));
    expect(remove).toHaveBeenCalledWith("A");
    expect(b.saved).toBe(false);
    saves[0].reject(new Error("disk full"));
    await expect(click).rejects.toThrow("disk full");
    expect(b.saved).toBe(true);
  });

  // A → B → A: the save made on the first visit failing must not undo what the second read.
  it("a_failed_save_from_an_earlier_visit_does_not_undo_a_newer_state", async () => {
    const b = button();
    b.open("A");
    reads[0].resolve([]);
    await flush();
    const click = b.toggle(title("A"));
    b.open("B");
    b.open("A");
    reads[2].resolve([item("A")]);
    await flush();
    expect(b.saved).toBe(true);
    saves[0].reject(new Error("offline"));
    await expect(click).rejects.toThrow("offline");
    expect(b.saved).toBe(true);
  });

  it("a_save_still_out_for_one_title_does_not_block_the_next", async () => {
    const b = button();
    b.open("A");
    reads[0].resolve([]);
    await flush();
    void b.toggle(title("A"));
    b.open("B");
    reads[1].resolve([item("B")]);
    await flush();
    void b.toggle(title("B"));
    expect(remove).toHaveBeenCalledWith("B");
    expect(b.saved).toBe(false);
  });

  it("a_double_click_sends_one_save", async () => {
    const b = button();
    b.open("A");
    reads[0].resolve([]);
    await flush();
    void b.toggle(title("A"));
    void b.toggle(title("A"));
    expect(add).toHaveBeenCalledTimes(1);
    expect(remove).not.toHaveBeenCalled();
    expect(b.saved).toBe(true);
  });

  it("a_failed_read_is_reported_and_can_be_asked_again", async () => {
    const b = button();
    b.open("A");
    reads[0].reject(new Error("store locked"));
    await flush();
    expect(b.saved).toBeNull();
    expect(b.failed).toBe(true);
    expect(readFailed).toHaveBeenCalledTimes(1);
    b.refresh();
    expect(b.failed).toBe(false);
    reads[1].resolve([item("A")]);
    await flush();
    expect(b.saved).toBe(true);
  });

  // The button's click: asks the library again after a failed read, sends nothing while the
  // answer is still out, adds or removes once it is known.
  it("a_press_after_a_failed_read_asks_again", async () => {
    const b = button();
    b.open("A");
    reads[0].reject(new Error("store locked"));
    await flush();
    await b.press(title("A"));
    expect(list).toHaveBeenCalledTimes(2);
    expect(add).not.toHaveBeenCalled();
    expect(b.failed).toBe(false);
  });

  it("a_press_while_the_read_is_out_does_nothing", async () => {
    const b = button();
    b.open("A");
    await b.press(title("A"));
    expect(list).toHaveBeenCalledTimes(1);
    expect(add).not.toHaveBeenCalled();
  });

  it("a_press_once_known_saves", async () => {
    const b = button();
    b.open("A");
    reads[0].resolve([]);
    await flush();
    const click = b.press(title("A"));
    expect(add).toHaveBeenCalledTimes(1);
    saves[0].resolve();
    await click;
    expect(b.saved).toBe(true);
  });
});

// An add-on lists a title as `tmdb:1` and its page answers with the IMDb id: saved from the hero
// it is kept under the first, saved from its page under the second.
describe("a title with two ids", () => {
  async function opened(saved: string[]) {
    const b = button();
    b.open("tt1", "tmdb:1");
    reads[0].resolve(saved.map(item));
    await flush();
    return b;
  }

  it("is_in_the_library_under_either", async () => {
    expect((await opened(["tmdb:1", "x"])).saved).toBe(true);
  });

  it("is_removed_from_where_it_was_saved_and_added_under_the_answered_id", async () => {
    const b = await opened(["tmdb:1"]);
    const off = b.toggle(title("tt1"));
    expect(b.saved).toBe(false);
    saves[0].resolve();
    await off;
    expect(remove.mock.calls).toEqual([["tmdb:1"]]);
    const on = b.toggle(title("tt1"));
    expect(add).toHaveBeenCalledWith(title("tt1"));
    saves[1].resolve();
    await on;
    void b.toggle(title("tt1"));
    expect(remove).toHaveBeenLastCalledWith("tt1");
  });

  it("saved_twice_goes_away_with_one_press", async () => {
    const b = await opened(["tmdb:1", "tt1"]);
    const click = b.toggle(title("tt1"));
    saves[0].resolve();
    await flush();
    saves[1].resolve();
    await click;
    expect(remove.mock.calls.flat().sort()).toEqual(["tmdb:1", "tt1"]);
    expect(b.saved).toBe(false);
  });

  it("a_removal_that_fails_halfway_leaves_what_is_left", async () => {
    const b = await opened(["tmdb:1", "tt1"]);
    const click = b.toggle(title("tt1"));
    saves[0].resolve();
    await flush();
    saves[1].reject(new Error("disk full"));
    await expect(click).rejects.toThrow("disk full");
    expect(b.saved).toBe(true);
    const removed = remove.mock.calls[0][0];
    void b.toggle(title("tt1"));
    expect(remove).toHaveBeenCalledTimes(3);
    expect(remove).not.toHaveBeenLastCalledWith(removed);
  });

  it("another_device_changing_either_is_followed", async () => {
    const b = await opened([]);
    expect(b.saved).toBe(false);
    b.refresh();
    reads[1].resolve([item("tmdb:1")]);
    await flush();
    expect(b.saved).toBe(true);
  });

  it("the_next_title_forgets_the_other_id", async () => {
    const b = await opened(["tmdb:1"]);
    b.open("tt2");
    reads[1].resolve([item("tmdb:1")]);
    await flush();
    expect(b.saved).toBe(false);
  });
});

// The home hero moves to another title every few seconds: it reads the library once and
// answers each slide from what it knows, following its own clicks and sync.
describe("a button that remembers the library (the hero)", () => {
  it("each_slide_answers_from_one_read", async () => {
    const b = new LibraryButton({ list, add, remove }, () => {}, { remember: true });
    b.open("a");
    reads[0].resolve([item("b")]);
    await flush();
    expect(b.saved).toBe(false);
    b.open("b");
    expect(b.saved).toBe(true);
    b.open("c");
    expect(b.saved).toBe(false);
    expect(list).toHaveBeenCalledTimes(1);
  });

  it("its_own_clicks_and_a_refresh_keep_it_current", async () => {
    const b = new LibraryButton({ list, add, remove }, () => {}, { remember: true });
    b.open("a");
    reads[0].resolve([]);
    await flush();
    const click = b.toggle(title("a"));
    saves[0].resolve();
    await click;
    b.open("b");
    b.open("a");
    expect(b.saved).toBe(true);
    // Another device removed it.
    b.refresh();
    reads[1].resolve([]);
    await flush();
    expect(b.saved).toBe(false);
  });
});
