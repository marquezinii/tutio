import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { SoundDsp, UNTOUCHED, type SoundShape } from "./soundDsp";

// The numbers of the modes and what they measure on Windows: the core's own files.
const core = (path: string) => JSON.parse(readFileSync(new URL(`../../../../../crates/tutio-core/${path}`, import.meta.url), "utf8"));
const MODES = core("src/sound.json") as Record<string, SoundShape>;
const CASES = core("tests/sound-cases.json") as {
  mode: string;
  layout: string;
  tones: [number, number, number][];
  heard: [number, number][];
}[];

const RATE = 48_000;
const sine = (i: number, hz: number, db: number) => 10 ** (db / 20) * Math.SQRT2 * Math.sin((2 * Math.PI * hz * i) / RATE);
const planes = (n: number, frames: number, at: (i: number, c: number) => number) =>
  Array.from({ length: n }, (_, c) => Float32Array.from({ length: frames }, (_, i) => at(i, c)));

/** The film through `dsp` in the browser's blocks of 128, its delay taken off again. */
function play(dsp: SoundDsp, film: Float32Array[], shapeAt: (frame: number) => SoundShape = () => UNTOUCHED): Float32Array[] {
  const frames = film[0].length;
  const out = planes(dsp.outChannels, frames + 512, () => 0);
  for (let at = 0; at + 128 <= out[0].length; at += 128) {
    dsp.ask(shapeAt(at));
    dsp.process(
      at + 128 <= frames ? film.map((p) => p.subarray(at, at + 128)) : film.map((p) => Float32Array.from({ length: 128 }, (_, i) => p[at + i] ?? 0)),
      out.map((p) => p.subarray(at, at + 128)),
    );
  }
  return out.map((p) => p.slice(dsp.latency, dsp.latency + frames));
}

const level = (p: Float32Array, from: number, to: number) => {
  let sum = 0;
  for (let i = from; i < to; i++) sum += p[i] * p[i];
  return 10 * Math.log10(Math.max(sum / (to - from), 1e-12));
};

describe("the sound modes in the browser", () => {
  it("every_mode_sounds_as_it_does_on_windows", () => {
    expect(CASES).toHaveLength(36);
    for (const { mode, layout, tones, heard } of CASES) {
      const channels = layout === "5.1" ? 6 : 2;
      // The tones one after the other, a plane for the centre and one for each side.
      const line = (hz: number, which: 1 | 2) => {
        const all: number[] = [];
        for (const tone of tones) {
          const gain = 10 ** (tone[which] / 20) * Math.SQRT2;
          for (const end = all.length + tone[0] * RATE; all.length < end; ) all.push(gain * Math.sin((2 * Math.PI * hz * all.length) / RATE));
        }
        return Float32Array.from(all);
      };
      const sides = line(3000, 2);
      const none = new Float32Array(sides.length);
      const film = channels === 2 ? [sides, sides] : [sides, sides, line(1000, 1), none, none, none];
      const shape = MODES[mode];
      const [left] = play(new SoundDsp(RATE, channels, channels > 2, shape), film, () => shape);
      for (const [at, want] of heard) {
        const to = Math.floor(at * RATE);
        const got = level(left, to - 960, to);
        expect(Math.abs(got - want), `${mode} ${JSON.stringify(tones)} at ${at} s: ${got}, not ${want}`).toBeLessThan(0.4);
      }
    }
  }, 60_000);

  it("an_untouched_film_comes_out_as_it_went_in", () => {
    for (const channels of [1, 2, 6]) {
      const film = planes(channels, 12_800, (i, c) => Math.sin(i * 12.9898 + c * 78.233) * 1.2);
      expect(play(new SoundDsp(RATE, channels, false), film)).toEqual(film);
    }
  });

  it("nothing_ever_passes_the_ceiling", () => {
    for (const [channels, folds] of [[1, false], [2, false], [3, true], [4, true], [5, true], [6, true], [7, true], [8, true], [6, false]] as const) {
      const film = planes(channels, RATE / 2, (i) => (i < RATE / 4 ? 0 : sine(i, 440, -3.02)));
      for (const [mode, shape] of Object.entries(MODES)) {
        if (mode === "original" && !folds) continue;
        const out = play(new SoundDsp(RATE, channels, folds, shape), film, () => shape);
        const peak = Math.max(...out.map((p) => p.reduce((m, v) => Math.max(m, Math.abs(v)), 0)));
        expect(20 * Math.log10(peak), `${channels} ${mode}`).toBeLessThanOrEqual(-0.99);
      }
    }
  });

  it("a_change_during_the_film_is_a_fade_with_no_hole", () => {
    const film = planes(6, 4 * RATE, (i, c) => (c === 2 ? sine(i, 1000, -20) : 0));
    const order = ["original", "voices", "night", "original", "night", "even", "original", "even"];
    const [left] = play(new SoundDsp(RATE, 6, true, MODES.original), film, (at) => MODES[order[Math.min(order.length - 1, Math.floor((at * 2) / RATE))]]);
    const levels = Array.from({ length: (4 * RATE) / 240 }, (_, w) => level(left, w * 240, w * 240 + 240));
    const steps = levels.slice(1).map((l, i) => Math.abs(l - levels[i]));
    expect(Math.max(...steps.slice(2))).toBeLessThan(1.5);
  });

  it("silence_goes_through_a_paused_film", () => {
    const dsp = new SoundDsp(RATE, 2, false, MODES.night);
    const out = planes(2, 128, () => 1);
    dsp.process([], out);
    expect(out.every((p) => p.every((v) => v === 0))).toBe(true);
  });
});
