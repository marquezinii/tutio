import { describe, expect, it } from "vitest";
import { restoreMarks, saveMarks } from "./marks";

const ids = (s: Set<string>) => [...s].sort();

describe("seen marks after a failed save", () => {
  // Two quick marks: the first one failing must not wipe the second.
  it("only_the_failed_items_go_back", () => {
    const before = new Set(["a"]);
    const now = new Set(["a", "b", "c"]); // b: the failed save, c: a later mark
    expect(ids(restoreMarks(now, ["b"], before))).toEqual(["a", "c"]);
  });

  it("items_that_were_already_marked_stay_marked", () => {
    const before = new Set(["a", "b"]);
    const now = new Set(["a", "b", "c"]); // the whole season marked: a, b, c
    expect(ids(restoreMarks(now, ["a", "b", "c"], before))).toEqual(["a", "b"]);
  });

  it("an_unmark_that_failed_comes_back", () => {
    const before = new Set(["a", "b"]);
    const now = new Set(["b", "d"]);
    expect(ids(restoreMarks(now, ["a"], before))).toEqual(["a", "b", "d"]);
  });

  it("the_set_on_screen_is_not_changed_in_place", () => {
    const now = new Set(["a"]);
    restoreMarks(now, ["a"], new Set());
    expect(ids(now)).toEqual(["a"]);
  });
});

describe("saving seen marks", () => {
  /** A title page's marks: `title` is the one on screen now. */
  function screen(marks: string[]) {
    const s = { title: "X", marks: new Set(marks) };
    const on = (title: string) => ({
      current: () => s.title === title,
      get: () => s.marks,
      set: (m: Set<string>) => (s.marks = m),
    });
    return { s, on };
  }

  it("a_failed_save_goes_back_and_is_passed_on", async () => {
    const { s, on } = screen(["a", "b"]);
    const before = new Set(["a"]);
    await expect(saveMarks(async () => Promise.reject(new Error("disk full")), ["b"], before, on("X"))).rejects.toThrow("disk full");
    expect(ids(s.marks)).toEqual(["a"]);
  });

  // Marked on title X, then Y opened: X's save failing must not put X's marks on Y's screen.
  it("a_failure_landing_after_the_title_changed_leaves_the_new_titles_marks_alone", async () => {
    const { s, on } = screen(["x1"]);
    let fail!: (e: Error) => void;
    const saving = saveMarks(() => new Promise((_, rej) => (fail = rej)), ["x1"], new Set(), on("X"));
    s.title = "Y";
    s.marks = new Set(["y1", "y2"]);
    fail(new Error("offline"));
    await expect(saving).rejects.toThrow("offline");
    expect(ids(s.marks)).toEqual(["y1", "y2"]);
  });

  it("a_save_that_works_changes_nothing", async () => {
    const { s, on } = screen(["a", "b"]);
    await saveMarks(async () => {}, ["b"], new Set(["a"]), on("X"));
    expect(ids(s.marks)).toEqual(["a", "b"]);
  });
});
