// @vitest-environment happy-dom
import { describe, expect, it } from "vitest";
import { keepsMenu, wheelNotches, windowKey, zoomed } from "./windowInput";

const key = (k: string, extra: Partial<{ code: string; ctrlKey: boolean; altKey: boolean; shiftKey: boolean; metaKey: boolean }> = {}) => ({
  key: k,
  code: "",
  ctrlKey: false,
  altKey: false,
  shiftKey: false,
  metaKey: false,
  ...extra,
});

describe("the window's keys", () => {
  it("back_and_forward_still_walk_the_pages", () => {
    expect(windowKey(key("ArrowLeft", { altKey: true }))).toBe("back");
    expect(windowKey(key("ArrowRight", { altKey: true }))).toBe("forward");
    expect(windowKey(key("BrowserBack"))).toBe("back");
    expect(windowKey(key("BrowserForward"))).toBe("forward");
  });

  it("other_combinations_are_left_alone", () => {
    for (const k of ["ArrowLeft", "ArrowRight", "F5", "a"]) expect(windowKey(key(k))).toBeNull();
    expect(windowKey(key("r", { ctrlKey: true }))).toBeNull();
    // AltGr arrives as Ctrl + Alt.
    expect(windowKey(key("ArrowLeft", { altKey: true, ctrlKey: true }))).toBeNull();
    expect(windowKey(key("ArrowLeft", { altKey: true, shiftKey: true }))).toBeNull();
  });
});

describe("the size of everything", () => {
  it("ctrl_plus_minus_and_zero_on_any_keyboard", () => {
    const ctrl = (k: string, extra = {}) => windowKey(key(k, { ctrlKey: true, ...extra }));
    // "+" is Shift + "=" on many keyboards: both do, as in every browser.
    for (const pressed of [ctrl("+"), ctrl("="), ctrl("+", { shiftKey: true })]) expect(pressed).toBe("larger");
    expect(ctrl("-")).toBe("smaller");
    expect(ctrl("0")).toBe("normal");
    // A French keyboard has à there, and the digit under Shift.
    expect(ctrl("à", { code: "Digit0" })).toBe("normal");
    for (const k of ["+", "-", "0"]) expect(windowKey(key(k))).toBeNull();
    // AltGr + 0 types a "}" on a German keyboard.
    expect(ctrl("}", { code: "Digit0", altKey: true })).toBeNull();
  });

  it("goes_step_by_step_and_stops_at_the_ends", () => {
    expect(zoomed(1, "larger")).toBe(1.1);
    expect(zoomed(1.1, "smaller")).toBe(1);
    expect(zoomed(1.5, "normal")).toBe(1);
    let size = 1;
    for (let i = 0; i < 20; i++) size = zoomed(size, "larger");
    expect(size).toBe(2);
    for (let i = 0; i < 20; i++) size = zoomed(size, "smaller");
    expect(size).toBe(0.8);
  });

  it("a_touchpads_small_steps_add_up_to_whole_notches", () => {
    const notches = wheelNotches();
    const by = (deltaY: number, deltaMode = 0) => notches({ deltaY, deltaMode });
    expect(by(100)).toBe(1);
    expect(by(-250)).toBe(-2);
    expect(by(-49) + 0).toBe(0);
    expect(by(-1)).toBe(-1);
    // Lines, three to a notch.
    expect([by(3, 1), by(3, 1)]).toEqual([0, 1]);
  });
});

describe("the right-click menu", () => {
  const at = (html: string, selector: string) => {
    document.body.innerHTML = html;
    return document.querySelector(selector)!;
  };

  it("stays_where_text_is_typed", () => {
    expect(keepsMenu(at(`<input type="text" />`, "input"))).toBe(true);
    expect(keepsMenu(at(`<input type="password" />`, "input"))).toBe(true);
    expect(keepsMenu(at(`<textarea></textarea>`, "textarea"))).toBe(true);
    expect(keepsMenu(at(`<div contenteditable="true"><b>x</b></div>`, "b"))).toBe(true);
  });

  it("goes_everywhere_else", () => {
    expect(keepsMenu(at(`<main><p>text</p></main>`, "p"))).toBe(false);
    expect(keepsMenu(at(`<a href="/x">x</a>`, "a"))).toBe(false);
    expect(keepsMenu(at(`<input type="range" />`, "input"))).toBe(false);
    expect(keepsMenu(at(`<input type="checkbox" />`, "input"))).toBe(false);
    expect(keepsMenu(null)).toBe(false);
  });

  it("stays_over_selected_text_only", () => {
    const p = at(`<p id="a">copy me</p><p id="b">not me</p>`, "#a");
    const range = document.createRange();
    range.selectNodeContents(p);
    const selection = document.getSelection()!;
    selection.removeAllRanges();
    selection.addRange(range);
    expect(keepsMenu(p)).toBe(true);
    expect(keepsMenu(document.querySelector("#b"))).toBe(false);
    selection.removeAllRanges();
    expect(keepsMenu(p)).toBe(false);
  });
});
