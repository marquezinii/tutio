import { describe, expect, test } from "vitest";
import { LANG_CHOICES, isKnownLang, langValue, withFallback } from "./langChoices";

describe("language choices", () => {
  test("english_is_added_as_the_fallback_once", () => {
    expect(withFallback("fr,fre,fra")).toBe("fr,fre,fra,en,eng");
    expect(withFallback("en,eng")).toBe("en,eng");
    expect(withFallback(withFallback("ja,jpn"))).toBe("ja,jpn,en,eng");
  });

  test("every_choice_is_found_again_from_what_it_saves", () => {
    for (const [codes] of LANG_CHOICES) {
      expect(langValue(withFallback(codes))).toBe(codes);
      expect(isKnownLang(withFallback(codes))).toBe(true);
    }
    // Each choice has its own entry in the list.
    expect(new Set(LANG_CHOICES.map(([codes]) => codes)).size).toBe(LANG_CHOICES.length);
  });

  test("nothing_saved_is_the_apps_language", () => {
    expect(langValue("")).toBe("");
    expect(langValue(undefined)).toBe("");
    expect(isKnownLang("")).toBe(true);
    expect(isKnownLang(undefined)).toBe(true);
  });

  test("the_older_spelling_of_brazilian_portuguese_is_the_same_choice", () => {
    expect(langValue("pt-BR,pt,por,pob,en,eng")).toBe("pt-BR,pob,pt,por");
    expect(isKnownLang("pt-BR,pt,por,pob,en,eng")).toBe(true);
  });

  test("a_value_that_is_no_choice_is_shown_as_it_is", () => {
    expect(langValue("ru,rus,en,eng")).toBe("ru,rus,en,eng");
    expect(isKnownLang("ru,rus,en,eng")).toBe(false);
  });

  // An older copy, or a backup edited by hand, may hold a choice without English after it.
  // It is still that choice: listed once, not a second time as an unknown value.
  test("a_choice_saved_without_its_fallback_is_still_that_choice", () => {
    expect(langValue("fr,fre,fra")).toBe("fr,fre,fra");
    expect(isKnownLang("fr,fre,fra")).toBe(true);
    expect(langValue("pt-BR,pt,por,pob")).toBe("pt-BR,pob,pt,por");
    expect(isKnownLang("pt-BR,pt,por,pob")).toBe(true);
    // Not a choice with or without it.
    expect(isKnownLang("ru,rus")).toBe(false);
  });
});
