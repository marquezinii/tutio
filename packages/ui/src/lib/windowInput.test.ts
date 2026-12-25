// @vitest-environment happy-dom
import { describe, expect, it } from "vitest";
import { keepsMenu, windowKey } from "./windowInput";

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
