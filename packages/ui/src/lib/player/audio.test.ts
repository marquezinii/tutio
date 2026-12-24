import { describe, expect, it } from "vitest";
import { AudioAutoChoice, bestAudioTrack, rememberAudioChoice } from "./audio";

const tracks = [
  { id: 1, type: "audio" as const, lang: "eng", title: "English", selected: true },
  { id: 2, type: "audio" as const, lang: "por", title: "Português" },
  { id: 3, type: "audio" as const, lang: "pt-BR", title: "Português (Brasil)" },
];

describe("real Brazilian audio tracks", () => {
  it("prefers an explicit Brazilian track over generic Portuguese", () => {
    expect(bestAudioTrack("pt-BR,pob,pt,por,en", tracks)?.id).toBe(3);
    expect(bestAudioTrack("pt,por,en", tracks)?.id).toBe(2);
    expect(bestAudioTrack("en,por", tracks)?.id).toBe(1);
  });

  it("doesn't call unknown or European Portuguese Brazilian", () => {
    const unknown = [{ id: 4, type: "audio" as const, lang: "und" }, { id: 5, type: "audio" as const, lang: "pt-PT" }];
    expect(bestAudioTrack("pt-BR,pob", unknown)).toBeNull();
    expect(bestAudioTrack("pt,en", unknown)?.id).toBe(5);
  });

  it("remembers language and label, never the numeric id", () => {
    expect(rememberAudioChoice(tracks, 1)).toEqual({ language: "eng", label: "English" });
    expect(rememberAudioChoice(tracks, 99)).toBeNull();
  });

  it("puts Portuguese tiers first, and other preferences in their configured order", () => {
    expect(bestAudioTrack("pt,en,pt-BR", tracks)?.id).toBe(3);
    expect(bestAudioTrack("en,pt,pt-BR", tracks)?.id).toBe(1);
    expect(bestAudioTrack("pt-BR", [{ id: 4, type: "audio", lang: "pt-PT", title: "Português (Brasil)" }])).toBeNull();
  });

  it("applies once per file, preserving manual English and ignoring an old source", () => {
    const choice = new AudioAutoChoice("pt-BR,en");
    expect(choice.choose(1, tracks)?.id).toBe(3);
    choice.manual(1, tracks, 1);
    expect(choice.choose(1, tracks)).toBeNull();
    expect(choice.choose(2, tracks)?.id).toBe(1);
    choice.manual(2, tracks, 1);
    expect(choice.choose(1, tracks)).toBeNull();
    expect(choice.choose(2, tracks)).toBeNull();
  });
});
