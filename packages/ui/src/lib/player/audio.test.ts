import { describe, expect, it } from "vitest";
import { type AudioTrack, DubChoice, wantedRegion } from "./audio";

/** The audio of a file, numbered from 1; `playing`: the number of the one the player started. */
const file = (playing: number, ...tracks: [lang: string | undefined, title?: string][]): AudioTrack[] =>
  tracks.map(([lang, title], i) => ({ id: i + 1, type: "audio", lang, title, selected: i + 1 === playing }));

const brazilian = () => {
  const dub = new DubChoice();
  dub.region = "BR";
  return dub;
};

describe("the Portuguese asked for", () => {
  it("is the one Settings names, else the app language's", () => {
    expect(wantedRegion("pt-BR,pob,pt,por,en,eng", "en")).toBe("BR");
    expect(wantedRegion("pt-PT,pt,por,en,eng", "pt-BR")).toBe("PT");
    expect(wantedRegion(undefined, "pt-BR")).toBe("BR");
    expect(wantedRegion("", "pt-BR")).toBe("BR");
    expect(wantedRegion("en,eng", "pt-BR")).toBeNull();
    expect(wantedRegion(undefined, "en")).toBeNull();
    // An older choice that names no country.
    expect(wantedRegion("pt,por,en", "en")).toBeNull();
  });
});

describe("the Brazilian dub", () => {
  it("is found by name when both dubs carry the same code", () => {
    const names = ["Dublado", "Português (Brasil)", "Portuguese (Brazil)", "Brazilian Portuguese", "Dublagem 5.1", "Português BR", "PT-BR", "ptbr"];
    for (const name of names) {
      expect(brazilian().settle(1, file(2, ["eng", "English"], ["por", "Português"], ["por", name]))?.id, name).toBe(3);
    }
    expect(brazilian().settle(1, file(1, ["por", "European Portuguese"], ["por"]))?.id).toBe(2);
    expect(brazilian().settle(1, file(1, ["pt-PT"], ["pob"]))?.id).toBe(2);
  });

  it("stays as the player started it when nothing says there is a better one", () => {
    expect(brazilian().settle(1, file(2, ["por"], ["por"]))).toBeNull();
    // The second of two Brazilian ones (a better codec, say).
    expect(brazilian().settle(1, file(2, ["pt-BR"], ["por", "Dublado"]))).toBeNull();
    // Another language is playing because the file has no Portuguese, or the person asked for it.
    expect(brazilian().settle(1, file(1, ["eng"], ["por", "Brasil"]))).toBeNull();
  });

  it("is never guessed from a track that names no language", () => {
    expect(brazilian().settle(1, file(1, ["por"], ["und", "Português (Brasil)"], [undefined, "Dublado"]))).toBeNull();
  });

  it("isn't the commentary or the described one", () => {
    expect(brazilian().settle(1, file(1, ["por"], ["por", "Comentários (Brasil)"], ["pt-BR", "Audiodescrição"]))).toBeNull();
    expect(brazilian().settle(1, file(1, ["por", "Commentary"], ["por"]))?.id).toBe(2);
  });

  it("is only looked for when Portuguese has a country", () => {
    expect(new DubChoice().settle(1, file(1, ["por", "Portugal"], ["por", "Brasil"]))).toBeNull();
    const european = new DubChoice();
    european.region = "PT";
    expect(european.settle(1, file(1, ["por", "Brasil"], ["por", "Portugal"]))?.id).toBe(2);
  });
});

describe("once per file", () => {
  it("waits for the player to have a track playing, then never comes back", () => {
    const dub = brazilian();
    expect(dub.settle(1, [])).toBeNull();
    expect(dub.settle(1, file(0, ["por", "Portugal"], ["por", "Brasil"]))).toBeNull();
    expect(dub.settle(1, file(1, ["por", "Portugal"], ["por", "Brasil"]))?.id).toBe(2);
    // Subtitles arriving send the whole list again.
    expect(dub.settle(1, file(1, ["por", "Portugal"], ["por", "Brasil"]))).toBeNull();
    expect(dub.settle(2, file(1, ["por", "Portugal"], ["por", "Brasil"]))?.id).toBe(2);
  });

  it("leaves a track picked by hand alone", () => {
    const dub = brazilian();
    const tracks = file(1, ["por", "Portugal"], ["por", "Brasil"]);
    dub.pick(1, tracks[0]);
    expect(dub.settle(1, tracks)).toBeNull();
  });
});

describe("a track picked by hand", () => {
  const picked = (lang: string | undefined, title?: string) => {
    const dub = brazilian();
    dub.pick(1, { id: 9, type: "audio", lang, title });
    return dub;
  };

  it("is followed into the next file by language, whatever its code, name or number", () => {
    expect(picked("eng", "Surround 5.1").settle(2, file(1, ["pt-BR"], ["fre"], ["en", "Original"]))?.id).toBe(3);
    expect(picked("jpn").settle(2, file(2, ["ja"], ["eng"]))?.id).toBe(1);
  });

  it("prefers the same name, then the same Portuguese", () => {
    expect(picked("eng", "Stereo").settle(2, file(1, ["eng", "Atmos"], ["eng", "Stereo"]))?.id).toBe(2);
    expect(picked("pt-PT").settle(2, file(1, ["por", "Brasil"], ["por", "Portugal"]))?.id).toBe(2);
    expect(picked("por").settle(2, file(1, ["por", "Portugal"], ["por", "Brasil"]))?.id).toBe(2);
  });

  it("keeps the one playing between equals", () => {
    expect(picked("eng", "Surround 5.1").settle(2, file(2, ["eng"], ["eng"]))).toBeNull();
  });

  it("follows a commentary only to a commentary", () => {
    expect(picked("eng", "Commentary").settle(2, file(1, ["eng"], ["eng", "Director's commentary"]))?.id).toBe(2);
    expect(picked("eng").settle(2, file(1, ["por"], ["eng", "Commentary"], ["eng"]))?.id).toBe(3);
  });

  it("without a language is known only by its name", () => {
    expect(picked("und", "Japonês").settle(2, file(1, ["por"], ["und", "Japonês"]))?.id).toBe(2);
    expect(picked("und").settle(2, file(1, ["por"], ["und"]))).toBeNull();
  });

  it("goes back to the usual choice where the next file doesn't have it", () => {
    expect(picked("jpn").settle(2, file(1, ["por", "Portugal"], ["por", "Brasil"]))?.id).toBe(2);
  });
});
