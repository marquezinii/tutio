import { describe, expect, it } from "vitest";
import { TouchedMarks, landSeen, restoreMarks, saveMarks } from "./marks";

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

describe("seen marks read when the title opens", () => {
  // The read and a click race: the click is saved, so the screen must keep it.
  it("a_mark_clicked_before_the_read_answers_is_kept", () => {
    expect(ids(landSeen(["a", "b"], new Set(["c"]), new Set(["c"])))).toEqual(["a", "b", "c"]);
  });

  it("an_unmark_clicked_before_the_read_answers_is_kept", () => {
    // Marked, then unmarked again before the read was in: the read still has it.
    expect(ids(landSeen(["a", "b", "c"], new Set(), new Set(["c"])))).toEqual(["a", "b"]);
  });

  it("marks_nobody_touched_come_from_the_read", () => {
    expect(ids(landSeen(["a", "b"], new Set(), new Set()))).toEqual(["a", "b"]);
  });
});

describe("marks changed on screen while the read is out", () => {
  it("a_change_counts_as_touched", () => {
    const t = new TouchedMarks();
    t.touch(["a", "b"]);
    expect(ids(t.ids)).toEqual(["a", "b"]);
  });

  // Clicked before the read, then the save failed: the screen went back to before the read
  // (nothing), so the read must decide that mark again.
  it("a_failed_save_lets_the_read_decide_again", () => {
    const t = new TouchedMarks();
    const rev = t.touch(["a"]);
    t.release(["a"], rev);
    expect(ids(landSeen(["a"], new Set(), t.ids))).toEqual(["a"]);
  });

  it("a_failed_save_does_not_release_a_newer_change", () => {
    const t = new TouchedMarks();
    const first = t.touch(["a", "b"]);
    t.touch(["b"]);
    t.release(["a", "b"], first);
    expect(ids(t.ids)).toEqual(["b"]);
  });
});

// A read that lands between a click and its failed save says what is really saved: the mark
// goes back to that, not to what the screen showed before the click (the read hadn't come).
describe("what a failed mark goes back to", () => {
  it("a_read_that_landed_after_the_click_decides", () => {
    const marks = new TouchedMarks();
    const rev = marks.touch(["e1"]);
    marks.landed(["e1", "e2"]);
    expect([...marks.savedBefore(rev, new Set())]).toEqual(["e1", "e2"]);
  });

  it("before_any_read_or_with_an_older_one_the_screen_before_the_click_decides", () => {
    const marks = new TouchedMarks();
    const prev = new Set(["e3"]);
    expect(marks.savedBefore(marks.touch(["e1"]), prev)).toBe(prev);
    marks.landed(["e9"]);
    expect(marks.savedBefore(marks.touch(["e1"]), prev)).toBe(prev);
  });
});
