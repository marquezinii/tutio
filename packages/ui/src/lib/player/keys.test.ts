import { describe, expect, it } from "vitest";
import { playerKeyAction, type KeyContext } from "./keys";

const ctx: KeyContext = { step: 10, duration: 3600, menuOpen: false, fullscreen: false, onButton: false, f11: false };
const key = (k: string, extra: { shiftKey?: boolean; ctrlKey?: boolean; altKey?: boolean; metaKey?: boolean } = {}) => ({
  key: k,
  shiftKey: false,
  ctrlKey: false,
  altKey: false,
  metaKey: false,
  ...extra,
});

describe("player keys", () => {
  it("play_and_pause", () => {
    for (const k of [" ", "k", "K"]) expect(playerKeyAction(key(k), ctx)).toEqual({ kind: "toggle" });
    // On a focused button Space presses the button instead.
    expect(playerKeyAction(key(" "), { ...ctx, onButton: true })).toBeNull();
    expect(playerKeyAction(key("k"), { ...ctx, onButton: true })).toEqual({ kind: "toggle" });
  });

  it("seeking", () => {
    expect(playerKeyAction(key("ArrowRight"), ctx)).toEqual({ kind: "seek", by: 10 });
    expect(playerKeyAction(key("ArrowLeft"), ctx)).toEqual({ kind: "seek", by: -10 });
    expect(playerKeyAction(key("ArrowRight", { shiftKey: true }), ctx)).toEqual({ kind: "seek", by: 60 });
    expect(playerKeyAction(key("ArrowLeft", { shiftKey: true }), ctx)).toEqual({ kind: "seek", by: -60 });
    expect(playerKeyAction(key("l"), { ...ctx, step: 15 })).toEqual({ kind: "seek", by: 15 });
    expect(playerKeyAction(key("J"), ctx)).toEqual({ kind: "seek", by: -10 });
  });

  it("numbers_jump_through_the_title", () => {
    expect(playerKeyAction(key("3"), ctx)).toEqual({ kind: "jump", fraction: 0.3 });
    expect(playerKeyAction(key("0"), ctx)).toEqual({ kind: "jump", fraction: 0 });
    expect(playerKeyAction(key("5"), { ...ctx, duration: 0 })).toBeNull();
  });

  it("volume_mute_subtitles_speed", () => {
    expect(playerKeyAction(key("ArrowUp"), ctx)).toEqual({ kind: "volume", by: 5 });
    expect(playerKeyAction(key("ArrowDown"), ctx)).toEqual({ kind: "volume", by: -5 });
    expect(playerKeyAction(key("m"), ctx)).toEqual({ kind: "mute" });
    expect(playerKeyAction(key("C"), ctx)).toEqual({ kind: "subtitles" });
    expect(playerKeyAction(key(">"), ctx)).toEqual({ kind: "speed", by: 1 });
    expect(playerKeyAction(key("<"), ctx)).toEqual({ kind: "speed", by: -1 });
  });

  it("z_and_x_shift_the_subtitles", () => {
    expect(playerKeyAction(key("z"), ctx)).toEqual({ kind: "subDelay", by: -1 });
    expect(playerKeyAction(key("X", { shiftKey: true }), ctx)).toEqual({ kind: "subDelay", by: 1 });
    // A menu owns the keyboard (its own buttons change the delay there).
    expect(playerKeyAction(key("x"), { ...ctx, menuOpen: true })).toBeNull();
    expect(playerKeyAction(key("z", { ctrlKey: true }), ctx)).toBeNull();
  });

  it("esc_closes_the_next_episodes_card_before_anything_else", () => {
    expect(playerKeyAction(key("Escape"), { ...ctx, cardOpen: true })).toEqual({ kind: "closeCard" });
    expect(playerKeyAction(key("Escape"), { ...ctx, cardOpen: true, fullscreen: true })).toEqual({ kind: "closeCard" });
    // A menu open over it goes first.
    expect(playerKeyAction(key("Escape"), { ...ctx, cardOpen: true, menuOpen: true })).toEqual({ kind: "closeMenu" });
    expect(playerKeyAction(key("Escape"), ctx)).toEqual({ kind: "back" });
  });

  it("s_skips_the_part_playing", () => {
    expect(playerKeyAction(key("s"), ctx)).toEqual({ kind: "skip" });
    expect(playerKeyAction(key("S", { shiftKey: true }), ctx)).toEqual({ kind: "skip" });
    expect(playerKeyAction(key("s"), { ...ctx, menuOpen: true })).toBeNull();
    expect(playerKeyAction(key("s", { ctrlKey: true }), ctx)).toBeNull();
  });

  it("f11_is_full_screen_only_in_the_windows_app", () => {
    const app = { ...ctx, f11: true };
    expect(playerKeyAction(key("F11"), app)).toEqual({ kind: "fullscreen" });
    expect(playerKeyAction(key("F11"), { ...app, fullscreen: true })).toEqual({ kind: "fullscreen" });
    // In a browser the key is the browser's: both at once would undo each other.
    expect(playerKeyAction(key("F11"), ctx)).toBeNull();
  });

  it("next_fullscreen_and_escape", () => {
    expect(playerKeyAction(key("N", { shiftKey: true }), ctx)).toEqual({ kind: "nextEpisode" });
    expect(playerKeyAction(key("n"), ctx)).toBeNull();
    expect(playerKeyAction(key("f"), ctx)).toEqual({ kind: "fullscreen" });
    expect(playerKeyAction(key("Escape"), { ...ctx, menuOpen: true })).toEqual({ kind: "closeMenu" });
    // The rest of the player's shortcuts are off while a menu is open.
    for (const k of ["3", " ", "m", "f", "k", "c", "z", "ArrowUp"]) {
      expect(playerKeyAction(key(k), { ...ctx, menuOpen: true })).toBeNull();
    }
    expect(playerKeyAction(key("Escape"), { ...ctx, fullscreen: true })).toEqual({ kind: "fullscreen" });
    expect(playerKeyAction(key("Escape"), ctx)).toEqual({ kind: "back" });
  });

  it("system_shortcuts_are_left_alone", () => {
    expect(playerKeyAction(key("f", { ctrlKey: true }), ctx)).toBeNull();
    expect(playerKeyAction(key("ArrowLeft", { altKey: true }), ctx)).toBeNull();
    expect(playerKeyAction(key("k", { metaKey: true }), ctx)).toBeNull();
  });
});
