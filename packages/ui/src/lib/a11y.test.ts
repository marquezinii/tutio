// @vitest-environment happy-dom
import { describe, expect, it } from "vitest";
import { modal } from "./a11y";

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

  it("what_was_inert_before_stays_inert", () => {
    const { bar, dialog } = page();
    bar.inert = true;
    const m = modal(dialog("gate"));
    m.destroy();
    expect(bar.inert).toBe(true);
  });
});
