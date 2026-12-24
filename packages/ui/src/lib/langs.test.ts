import { describe, expect, it } from "vitest";
import { genreLabel } from "./genres";
import { baseLang, languageName, trackLabel } from "./langs";

describe("baseLang", () => {
  it("is one for every spelling and region of a language", () => {
    for (const code of ["por", "pob", "pb", "pt", "pt-BR", "pt_br", " PT-pt "]) expect(baseLang(code), code).toBe("pt");
    for (const code of ["spa", "spl", "es-419"]) expect(baseLang(code), code).toBe("es");
    expect(baseLang("jpn")).toBe("ja");
  });
  it("is null when the code names no language", () => {
    for (const code of ["und", "", "  ", null, undefined]) expect(baseLang(code)).toBeNull();
  });
});

describe("languageName", () => {
  it("track_codes_are_shown_by_name_in_the_apps_language", () => {
    expect(languageName("pob", "en")).toBe("Brazilian Portuguese");
    expect(languageName("eng", "pt-BR")).toBe("Inglês");
    expect(languageName("spl", "en")).toBe("Latin American Spanish");
    expect(languageName(" fr ", "de")).toBe("Französisch");
    expect(languageName("pt-BR", "en")).toBe("Brazilian Portuguese");
  });

  it("a_macrolanguage_with_its_language_is_named_by_the_language", () => {
    expect(languageName("ms-ind", "en")).toBe("Indonesian");
    expect(languageName("zh-yue", "en")).toBe("Cantonese");
    expect(languageName("ms-ind", "pt-BR")).toBe("Indonésio");
  });

  it("codes_that_say_nothing_give_no_name", () => {
    for (const code of [undefined, null, "", "  ", "und", "UND", "unk", "mul", "zxx", "root"]) {
      expect(languageName(code, "en"), String(code)).toBeNull();
    }
  });

  it("unknown_codes_and_free_text_are_shown_as_given", () => {
    expect(languageName("xyz", "en")).toBe("xyz");
    expect(languageName("Klingon text", "en")).toBe("Klingon text");
  });
});

describe("trackLabel", () => {
  it("joins_the_language_and_a_title_that_adds_something", () => {
    expect(trackLabel({ lang: "eng", title: "SDH" }, "en", "Track 1")).toBe("English · SDH");
    // A title that only repeats the code or the name adds nothing.
    expect(trackLabel({ lang: "eng", title: "eng" }, "en", "T")).toBe("English");
    expect(trackLabel({ lang: "eng", title: "English" }, "en", "T")).toBe("English");
  });

  it("falls_back_to_the_title_then_to_the_given_text", () => {
    expect(trackLabel({ lang: "und", title: "Commentary" }, "en", "T")).toBe("Commentary");
    expect(trackLabel({}, "en", "Track 2")).toBe("Track 2");
  });

  // Was a bug: a blank title trimmed to "", which `??`
  // kept, so the track showed no label at all instead of "Track N".
  it("a_blank_title_falls_back_to_the_given_text", () => {
    expect(trackLabel({ lang: null, title: "  " }, "en", "Track 3")).toBe("Track 3");
    expect(trackLabel({ lang: "eng", title: " " }, "en", "Track 3")).toBe("English");
  });
});

describe("genreLabel", () => {
  it("translates_the_label_and_leaves_unknown_genres_as_sent", () => {
    expect(genreLabel("Horror", "pt-BR")).toBe("Terror");
    expect(genreLabel("Sci-Fi", "de")).toBe("Science-Fiction");
    expect(genreLabel("Horror", "en")).toBe("Horror");
    expect(genreLabel("Anime", "fr")).toBe("Anime");
    expect(genreLabel("Telenovela", "es")).toBe("Telenovela");
    expect(genreLabel("horror", "pt-BR")).toBe("horror");
  });
});
