// @vitest-environment happy-dom
import { describe, expect, it } from "vitest";
import { focusIn, menuKey, modal } from "./a11y";

const tick = () => new Promise((r) => setTimeout(r, 0));

function page() {
  document.body.innerHTML = `<div id="app"><header id="bar"><button>menu</button></header><main id="main"></main></div>`;
  const main = document.getElementById("main")!;
  const dialog = (id: string) => {
    const d = document.createElement("div");
    d.id = id;
    d.innerHTML = `<button>${id}</button>`;
    main.append(d);
    return d;
  };
  return { bar: document.getElementById("bar")!, dialog };
}

describe("modal", () => {
  it("stacked_dialogs_closed_out_of_order_keep_the_top_one_working", () => {
    const { bar, dialog } = page();
    const lower = dialog("gate");
    const a = modal(lower);
    const upper = dialog("install");
    const b = modal(upper);
    expect(bar.inert).toBe(true);
    expect(lower.inert).toBe(true);
    // The lower dialog goes first (the profile gate closes while installing).
    a.destroy();
    expect(bar.inert).toBe(true);
    expect(upper.inert).toBe(false);
    b.destroy();
    expect(bar.inert).toBe(false);
  });

  it("content_added_while_open_is_inert_too", async () => {
    const { dialog } = page();
    const d = dialog("gate");
    const m = modal(d);
    const toast = document.createElement("div");
    document.getElementById("app")!.append(toast);
    await tick();
    expect(toast.inert).toBe(true);
    m.destroy();
    expect(toast.inert).toBe(false);
  });

  it("a_kept_sibling_stays_usable", async () => {
    const { bar, dialog } = page();
    bar.setAttribute("data-modal-keep", "");
    const m = modal(dialog("gate"));
    expect(bar.inert).toBe(false);
    // Also when it arrives while the dialog is open (the title bar re-rendered).
    const late = document.createElement("header");
    late.setAttribute("data-modal-keep", "");
    document.getElementById("app")!.append(late);
    await tick();
    expect(late.inert).toBe(false);
    m.destroy();
    expect(bar.inert).toBe(false);
  });

  it("only_the_kept_part_of_a_sibling_stays_usable", () => {
    const { bar, dialog } = page();
    // The Windows app's bar: the window's own buttons at the end of it.
    bar.innerHTML = `<nav><a href="/">home</a></nav><div class="end"><button id="me">me</button><div id="controls" data-modal-keep><button>close</button></div></div>`;
    const [nav, me, controls] = ["nav", "#me", "#controls"].map((s) => bar.querySelector<HTMLElement>(s)!);
    const lower = modal(dialog("trailer"));
    const upper = modal(dialog("pin"));
    // An inert ancestor would take the buttons with it.
    expect([bar.inert, bar.querySelector<HTMLElement>(".end")!.inert, controls.inert]).toEqual([false, false, false]);
    expect([nav.inert, me.inert]).toEqual([true, true]);
    lower.destroy();
    expect([nav.inert, me.inert]).toEqual([true, true]);
    upper.destroy();
    expect([nav.inert, me.inert]).toEqual([false, false]);
  });

  it("focus_self_focuses_the_dialog_not_its_first_control", async () => {
    const { dialog } = page();
    const d = dialog("gate");
    d.tabIndex = -1;
    const m = modal(d, { focusSelf: true });
    await tick();
    expect(document.activeElement).toBe(d);
    m.destroy();
  });

  it("without_focus_self_the_first_control_gets_focus", async () => {
    const { dialog } = page();
    const d = dialog("gate");
    const m = modal(d);
    await tick();
    expect(document.activeElement).toBe(d.querySelector("button"));
    m.destroy();
  });

  it("what_was_inert_before_stays_inert", () => {
    const { bar, dialog } = page();
    bar.inert = true;
    const m = modal(dialog("gate"));
    m.destroy();
    expect(bar.inert).toBe(true);
  });
});

describe("menu keys", () => {
  /** A menu of three profiles (the second one unavailable) and a link, as the top bar's. */
  function menu() {
    document.body.innerHTML = `<div id="menu">
      <button role="menuitemradio" aria-checked="false">Ana</button>
      <button role="menuitemradio" aria-checked="false" disabled>Bia</button>
      <button role="menuitemradio" aria-checked="true">Caio</button>
      <a role="menuitem" href="/settings">Manage</a>
    </div>`;
    const el = document.getElementById("menu")!;
    const item = (name: string) => [...el.children].find((c) => c.textContent === name) as HTMLElement;
    let closed = 0;
    const press = (key: string) => {
      const e = new KeyboardEvent("keydown", { key, cancelable: true });
      const handled = menuKey(e, el, () => closed++);
      return { handled, prevented: e.defaultPrevented };
    };
    return { el, item, press, closed: () => closed };
  }
  const focused = () => document.activeElement?.textContent;

  it("arrows_walk_the_items_skipping_disabled_ones_and_wrap_around", () => {
    const { press } = menu();
    expect(press("ArrowDown")).toEqual({ handled: true, prevented: true });
    expect(focused()).toBe("Ana");
    press("ArrowDown");
    expect(focused()).toBe("Caio");
    press("ArrowDown");
    expect(focused()).toBe("Manage");
    press("ArrowDown");
    expect(focused()).toBe("Ana");
    press("ArrowUp");
    expect(focused()).toBe("Manage");
  });

  it("arrow_up_with_nothing_focused_starts_at_the_last_item", () => {
    const { press } = menu();
    press("ArrowUp");
    expect(focused()).toBe("Manage");
  });

  it("home_and_end_jump_to_the_first_and_last_item", () => {
    const { item, press } = menu();
    item("Caio").focus();
    press("Home");
    expect(focused()).toBe("Ana");
    press("End");
    expect(focused()).toBe("Manage");
  });

  it("escape_closes_and_other_keys_are_left_to_the_page", () => {
    const { item, press, closed } = menu();
    item("Ana").focus();
    expect(press("Escape")).toEqual({ handled: true, prevented: true });
    expect(closed()).toBe(1);
    expect(press("Enter")).toEqual({ handled: false, prevented: false });
    expect(press("a")).toEqual({ handled: false, prevented: false });
    expect(focused()).toBe("Ana");
    expect(closed()).toBe(1);
  });

  it("a_menu_that_opens_focuses_its_chosen_item_else_the_first", async () => {
    const { el, item } = menu();
    focusIn(el);
    await tick();
    expect(focused()).toBe("Caio");
    item("Caio").setAttribute("aria-checked", "false");
    focusIn(el);
    await tick();
    expect(focused()).toBe("Ana");
  });
});
