import { beforeEach, describe, expect, it, vi } from "vitest";

// What the backend holds: the language of whoever is watching, and the device's.
let mine: string | null = null;
let device: string | null = null;
const setLanguage = vi.fn(async (l: string) => void (mine = l));
vi.mock("./api", () => ({
  api: {
    language: async () => mine ?? device,
    setLanguage,
    setting: async () => device,
    setSetting: async (_: string, v: string) => void (device = v),
  },
}));
vi.stubGlobal("navigator", { languages: ["pt-BR"], language: "pt-BR" });

const { chooseLanguage, showSavedLanguage, startLanguage } = await import("./savedLanguage");
const { locale, setLocale } = await import("./i18n/index.svelte");

beforeEach(async () => {
  mine = device = null;
  await setLocale("en");
});

describe("the language at the start", () => {
  it("a_first_launch_follows_the_system_and_the_device_remembers_it", async () => {
    expect(await startLanguage()).toBe(true);
    expect(locale()).toBe("pt-BR");
    expect([mine, device]).toEqual([null, "pt-BR"]);
    expect(await startLanguage()).toBe(false);
  });

  it("one_a_newer_version_saved_falls_back_to_the_devices", async () => {
    [mine, device] = ["ja", "fr"];
    expect(await startLanguage()).toBe(false);
    expect(locale()).toBe("fr");
    // It stays saved: the devices that know it go on in it.
    expect(mine).toBe("ja");
  });
});

it("somebody_elses_language_shows_when_they_start_watching", async () => {
  mine = "de";
  await showSavedLanguage();
  expect(locale()).toBe("de");
});

it("a_language_being_chosen_is_not_undone_by_an_older_read", async () => {
  mine = "en";
  const chosen = chooseLanguage("es");
  await showSavedLanguage();
  expect(await chosen).toBe(true);
  expect(locale()).toBe("es");
  setLanguage.mockRejectedValueOnce("storage_failed");
  expect(await chooseLanguage("fr")).toBe(false);
  expect(locale()).toBe("es");
});
