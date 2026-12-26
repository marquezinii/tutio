import { describe, expect, it } from "vitest";
import { setupPage } from "./addonSetup.ts";

describe("setupPage", () => {
  it("is the settings page beside the add-on's manifest", () => {
    expect(setupPage("https://addon.example/k=1/manifest.json")).toBe("https://addon.example/k=1/configure");
  });

  it("is found from what a person types too", () => {
    for (const typed of [
      " addon.example/k=1/manifest.json ",
      "stremio://addon.example/k=1/manifest.json",
      "https://addon.example/k=1/configure",
      "addon.example/k=1/",
    ])
      expect(setupPage(typed)).toBe("https://addon.example/k=1/configure");
    expect(setupPage("addon.example")).toBe("https://addon.example/configure");
  });

  it("is never one without https", () => {
    expect(setupPage("http://addon.example/manifest.json")).toBeNull();
    expect(setupPage("not an address")).toBeNull();
    expect(setupPage("")).toBeNull();
  });
});
