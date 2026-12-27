import { describe, expect, it } from "vitest";
import { inSection } from "./nav";

describe("the navigation's current entry", () => {
  it("discover_covers_for_you_and_explore", () => {
    expect(inSection("/for-you", "/for-you")).toBe(true);
    expect(inSection("/discover", "/for-you")).toBe(true);
    expect(inSection("/tonight", "/for-you")).toBe(true);
    expect(inSection("/library", "/for-you")).toBe(false);
  });

  it("home_is_only_home", () => {
    expect(inSection("/", "/")).toBe(true);
    expect(inSection("/library", "/")).toBe(false);
  });

  it("a_section_covers_its_own_pages_only", () => {
    expect(inSection("/addons/x", "/addons")).toBe(true);
    expect(inSection("/addons-old", "/addons")).toBe(false);
  });

  it("a_page_without_an_entry_lights_the_one_that_leads_to_it", () => {
    expect(inSection("/import", "/addons")).toBe(true);
    expect(inSection("/addons", "/settings")).toBe(false);
    // A phone's bar has no Add-ons: they are reached from Settings.
    expect(inSection("/addons", "/settings", true)).toBe(true);
    expect(inSection("/import", "/settings", true)).toBe(true);
    expect(inSection("/library", "/settings", true)).toBe(false);
  });
});
