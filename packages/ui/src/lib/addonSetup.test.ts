import { describe, expect, it } from "vitest";
import { needsApp, setupPage } from "./addonSetup.ts";

it("only_an_http_address_typed_on_an_https_page_needs_the_app", () => {
  expect(needsApp(" http://192.168.0.10:7000/manifest.json", "https:")).toBe(true);
  // Tutio fills in https where none is typed.
  for (const typed of ["https://addon.example/manifest.json", "stremio://addon.example/manifest.json", "addon.example/manifest.json"])
    expect(needsApp(typed, "https:")).toBe(false);
  expect(needsApp("http://192.168.0.10:7000/manifest.json", "http:")).toBe(false);
});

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
