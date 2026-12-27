import { describe, expect, it } from "vitest";
import { HeroPause } from "./heroPause.svelte";

describe("what pauses the home hero", () => {
  // A phone: the tap sends pointer events of type "touch" and focuses the button it hit, and
  // nothing blurs it afterwards. The hero must keep rotating.
  it("a_touch_tap_does_not_pause_it", () => {
    const p = new HeroPause();
    p.pointerEnter("touch");
    p.focusIn(false);
    expect(p.paused).toBe(false);
  });

  it("keyboard_focus_pauses_it_until_focus_leaves_the_hero", () => {
    const p = new HeroPause();
    p.focusIn(true);
    expect(p.paused).toBe(true);
    p.focusOut(false); // moved to another button inside
    expect(p.paused).toBe(true);
    p.focusOut(true);
    expect(p.paused).toBe(false);
  });

  it("the_mouse_over_it_pauses_it_until_it_leaves", () => {
    const p = new HeroPause();
    p.pointerEnter("mouse");
    expect(p.paused).toBe(true);
    p.pointerLeave("mouse");
    expect(p.paused).toBe(false);
  });

  it("the_mouse_leaving_does_not_resume_it_while_keyboard_focus_is_inside", () => {
    const p = new HeroPause();
    p.pointerEnter("mouse");
    p.focusIn(true);
    p.pointerLeave("mouse");
    expect(p.paused).toBe(true);
  });

  it("a_click_after_keyboard_focus_resumes_it", () => {
    const p = new HeroPause();
    p.focusIn(true);
    p.focusIn(false);
    expect(p.paused).toBe(false);
  });

  it("a_hidden_window_pauses_it", () => {
    const p = new HeroPause();
    p.visibility(true);
    expect(p.paused).toBe(true);
    p.visibility(false);
    expect(p.paused).toBe(false);
  });

  // Reading the rows below: the progress bar would animate out of sight.
  it("scrolling_it_out_of_sight_pauses_it_until_it_is_back", () => {
    const p = new HeroPause();
    p.inView(false);
    expect(p.paused).toBe(true);
    p.visibility(true);
    p.inView(true);
    expect(p.paused).toBe(true); // still hidden
    p.visibility(false);
    expect(p.paused).toBe(false);
  });
});
