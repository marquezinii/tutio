import { describe, expect, it } from "vitest";
import { PHONE_MAX, phoneScreen } from "./layout.svelte";

describe("the layout in a browser", () => {
  it("is_the_phones_on_any_phone_upright_or_sideways", () => {
    expect(phoneScreen({ width: 390, shortSide: 390, touch: true })).toBe(true);
    expect(phoneScreen({ width: 844, shortSide: 390, touch: true })).toBe(true);
  });

  it("is_the_desktops_on_a_tablet_and_a_computer", () => {
    expect(phoneScreen({ width: 820, shortSide: 820, touch: true })).toBe(false);
    expect(phoneScreen({ width: 1440, shortSide: 900, touch: false })).toBe(false);
    // A small laptop screen is not a phone.
    expect(phoneScreen({ width: 1024, shortSide: 560, touch: false })).toBe(false);
  });

  it("follows_a_window_made_narrow", () => {
    expect(phoneScreen({ width: PHONE_MAX - 1, shortSide: 1080, touch: false })).toBe(true);
    expect(phoneScreen({ width: PHONE_MAX, shortSide: 1080, touch: false })).toBe(false);
  });
});
