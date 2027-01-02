import { describe, expect, it } from "vitest";
import { SOUND_MODES, dragCeiling, maxVolume, soundMode, soundPatch } from "./sound";
import type { SoundMode } from "../types";

describe("sound modes", () => {
  it("the_old_switch_is_night_until_a_mode_is_chosen", () => {
    expect(soundMode({})).toBe("original");
    expect(soundMode({ normalize: false })).toBe("original");
    expect(soundMode({ normalize: true })).toBe("night");
    expect(soundMode({ normalize: true, soundMode: "original" })).toBe("original");
    expect(soundMode({ normalize: false, soundMode: "voices" })).toBe("voices");
  });

  it("a_mode_this_version_doesnt_know_counts_as_not_chosen", () => {
    expect(soundMode({ soundMode: "cinema" as SoundMode })).toBe("original");
    expect(soundMode({ soundMode: "cinema" as SoundMode, normalize: true })).toBe("night");
  });

  it("what_is_saved_reads_back_and_an_older_app_gets_its_switch", () => {
    for (const [mode] of SOUND_MODES) {
      const saved = soundPatch(mode);
      expect(soundMode(saved)).toBe(mode);
      expect(saved.normalize).toBe(mode === "night" || mode === "even");
    }
  });
});

describe("volume above 100 %", () => {
  it("only_where_the_player_can_amplify", () => {
    expect(maxVolume(true)).toBe(100);
    expect(maxVolume(false)).toBe(130);
  });

  it("takes_a_second_drag_to_go_past_the_films_own_loudness", () => {
    expect(dragCeiling(40, 130)).toBe(100);
    expect(dragCeiling(100, 130)).toBe(130);
    expect(dragCeiling(120, 130)).toBe(130);
    expect(dragCeiling(100, 100)).toBe(100);
  });
});
