import { beforeEach, describe, expect, it, vi } from "vitest";

// What the backend holds: the language of whoever is watching, the device's, and what the system
// said when the device's was last set from it.
let mine: string | null = null;
let device: string | null = null;
let followed: string | null = null;
let kids = false;
const setLanguage = vi.fn(async (l: string) => void (mine = l));
vi.mock("./api", () => ({
  api: {
    language: async () => mine ?? device,
    setLanguage,
    setting: async (key: string) => (key === "language" ? device : followed),
    setSetting: async (key: string, value: string) => {
      if (key !== "language") followed = value;
      else if (kids && device && device !== value) throw "kids_profile";
      else device = value;
    },
  },
}));
const system = { languages: ["pt-BR"], language: "pt-BR" };
vi.stubGlobal("navigator", system);
/** The person's computer or phone is in this language. */
const speaks = (tag: string) => Object.assign(system, { languages: [tag], language: tag });

const { chooseLanguage, showSavedLanguage, startLanguage } = await import("./savedLanguage");
const { locale, setLocale } = await import("./i18n/index.svelte");

beforeEach(async () => {
  mine = device = followed = null;
  kids = false;
  speaks("pt-BR");
  await setLocale("en");
});

describe("the language at the start", () => {
  it("a_first_launch_follows_the_system_and_the_device_remembers_it", async () => {
    expect(await startLanguage()).toBe(true);
    expect(locale()).toBe("pt-BR");
    expect([mine, device]).toEqual([null, "pt-BR"]);
  });

  it("a_system_in_a_language_tutio_does_not_speak_opens_in_english", async () => {
    speaks("ja-JP");
    await startLanguage();
    expect([locale(), device]).toEqual(["en", "en"]);
  });

  it("whoever_chose_none_follows_the_system_when_it_changes", async () => {
    await startLanguage();
    speaks("es-AR");
    expect(await startLanguage()).toBe(true);
    expect([locale(), mine, device]).toEqual(["es", null, "es"]);
    speaks("ko");
    await startLanguage();
    expect([locale(), device]).toEqual(["en", "en"]);
  });

  it("a_chosen_language_stays_whatever_the_system_says", async () => {
    await startLanguage();
    await chooseLanguage("fr");
    speaks("de-DE");
    await startLanguage();
    expect([locale(), mine]).toEqual(["fr", "fr"]);
  });

  it("an_install_from_before_keeps_a_language_the_system_does_not_say", async () => {
    // It may have been chosen: nothing told the two apart.
    device = "de";
    await startLanguage();
    await startLanguage();
    expect([locale(), device]).toEqual(["de", "de"]);
  });

  it("an_install_from_before_in_the_system_s_language_follows_it_from_then_on", async () => {
    device = "pt-BR";
    await startLanguage();
    speaks("fr-CA");
    await startLanguage();
    expect([locale(), device]).toEqual(["fr", "fr"]);
  });

  it("a_language_set_otherwise_on_this_device_stays", async () => {
    await startLanguage();
    // Signing out leaves the screen in the language of whoever left.
    device = "de";
    await startLanguage();
    expect([locale(), device]).toEqual(["de", "de"]);
  });

  it("a_kids_profile_keeps_the_language_its_titles_are_rated_in", async () => {
    await startLanguage();
    kids = true;
    speaks("en-US");
    expect(await startLanguage()).toBe(true);
    expect([locale(), device, followed]).toEqual(["pt-BR", "pt-BR", "pt-BR"]);
  });

  it("one_a_newer_version_saved_falls_back_to_the_devices", async () => {
    [mine, device] = ["ja", "fr"];
    expect(await startLanguage()).toBe(true);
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

it("texts_that_did_not_load_are_not_the_persons_language", async () => {
  // A language's texts are a file of their own, which a slow line can lose.
  vi.resetModules();
  vi.doMock("./i18n/de", () => {
    throw new Error("offline");
  });
  const again = await import("./savedLanguage");
  const screen = await import("./i18n/index.svelte");
  speaks("de-DE");
  expect(await again.startLanguage()).toBe(false);
  expect([screen.locale(), device]).toEqual(["en", "de"]);
});
