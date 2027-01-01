import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { type BufferAsk, SmartBuffer } from "./buffer";
import { RunWatch } from "./run";
import { STALL_AFTER_MS, SWITCH_AFTER_MS } from "./stall";

const LENGTH = 7200;
const NORMAL: BufferAsk = { ahead: "normal", wait: 1 };
const MORE: BufferAsk = { ahead: "more", wait: 4 };
const MOST: BufferAsk = { ahead: "most", wait: 10 };

let asked: BufferAsk[];
let buffer: SmartBuffer;
let at: number;
let pos: number;

/** The film plays for `secs`, with `ahead` seconds loaded all the while. */
function play(secs: number, ahead: number, length = LENGTH, full = false) {
  for (let i = 0; i < secs * 4; i++) {
    at += 250;
    pos += 0.25;
    buffer.moved(pos, pos + ahead, length, true, full, at);
  }
}

beforeEach(() => {
  vi.useFakeTimers();
  asked = [];
  at = 1000;
  pos = 0;
  buffer = new SmartBuffer((ask) => asked.push(ask));
  buffer.opened(at);
});
afterEach(() => vi.useRealTimers());

describe("how much of the film is kept loaded", () => {
  it("a_connection_that_keeps_up_changes_nothing", () => {
    expect(asked).toEqual([NORMAL]);
    play(3600, 90);
    expect(asked).toEqual([NORMAL]);
  });

  it("each_stop_of_its_own_asks_for_more_up_to_a_limit", () => {
    buffer.waiting(true, true);
    expect(asked.at(-1)).toEqual(MORE);
    buffer.waiting(false, false);
    buffer.waiting(true, true);
    expect(asked.at(-1)).toEqual(MOST);
    buffer.waiting(false, false);
    asked = [];
    buffer.waiting(true, true);
    expect(asked).toEqual([]);
  });

  it("one_stop_told_twice_is_one", () => {
    buffer.waiting(true, true);
    buffer.waiting(true, true);
    expect(asked.at(-1)).toEqual(MORE);
  });

  it("the_wait_after_a_jump_or_the_opening_says_nothing_of_the_connection", () => {
    buffer.waiting(true, false);
    expect(asked).toEqual([NORMAL]);
  });

  it("what_is_loaded_running_thin_is_noticed_before_the_film_stops", () => {
    play(60, 40);
    play(5, 21);
    expect(asked).toEqual([NORMAL]);
    play(1, 19);
    expect(asked.at(-1)).toEqual(MORE);
    // The same dip, still going down, is the same trouble; another one isn't.
    for (const ahead of [12, 9, 4, 1]) play(5, ahead);
    expect(asked.at(-1)).toEqual(MORE);
    play(20, 30);
    play(1, 14);
    expect(asked.at(-1)).toEqual(MOST);
  });

  it("a_drop_that_ends_in_a_stop_counts_twice_the_warning_was_not_enough", () => {
    play(60, 40);
    for (let ahead = 39; ahead > 0; ahead--) play(1, ahead);
    expect(asked).toEqual([NORMAL, MORE]);
    buffer.waiting(true, true);
    expect(asked).toEqual([NORMAL, MORE, MOST]);
  });

  it("a_browser_that_loads_in_steps_is_no_trouble", () => {
    // hls.js at its 30 s, in pieces of 10 s; Firefox between 60 s and 30 s.
    for (let i = 0; i < 10; i++) {
      play(5, 30);
      play(5, 20);
    }
    for (let i = 0; i < 10; i++) {
      play(5, 60);
      play(5, 29);
    }
    // One that never has more than a few seconds.
    buffer.opened(at);
    asked = [NORMAL];
    play(30, 6);
    play(30, 2);
    expect(asked).toEqual([NORMAL]);
  });

  it("a_full_player_has_no_trouble_however_little_it_holds", () => {
    // 4K at 84 Mbps, 15 s in mpv's 150 MB: a quiet scene, then a heavy one.
    play(60, 45, LENGTH, true);
    play(60, 15, LENGTH, true);
    expect(asked).toEqual([NORMAL]);
    // Less than a full one held, on the same film, is trouble again.
    play(2, 7);
    expect(asked.at(-1)).toEqual(MORE);
    // A step back: it plays down to what it may hold now.
    play(601, 30, LENGTH, true);
    expect(asked.at(-1)).toEqual(NORMAL);
    for (let ahead = 30; ahead >= 15; ahead--) play(1, ahead, LENGTH, true);
    play(300, 15);
    expect(asked.at(-1)).toEqual(NORMAL);
  });

  it("the_last_minutes_of_a_film_and_a_live_channel_run_thin_by_nature", () => {
    pos = LENGTH - 60;
    buffer.moved(pos, LENGTH, LENGTH, true, false, at);
    at += 6000;
    for (; pos < LENGTH; pos += 0.25) buffer.moved(pos, LENGTH, LENGTH, true, false, (at += 250));
    pos = 0;
    play(30, 40, 0);
    play(30, 5, 0);
    expect(asked).toEqual([NORMAL]);
  });

  it("a_jump_starts_the_measure_over", () => {
    play(60, 200);
    // Back to a place loaded long ago; the player hasn't said yet how far it is loaded there.
    pos = 10;
    play(2, 8);
    play(20, 9);
    expect(asked).toEqual([NORMAL]);
  });

  it("so_does_a_change_that_has_the_film_fetched_again_where_it_is", () => {
    play(60, 80);
    // Another audio track in mpv: what was loaded goes, and comes back little by little.
    buffer.jumped(at);
    for (let ahead = 1; ahead < 15; ahead++) play(1, ahead);
    expect(asked).toEqual([NORMAL]);
  });

  it("a_player_that_does_not_say_how_far_it_is_loaded_is_not_empty", () => {
    play(60, 40);
    buffer.moved(pos, 0, LENGTH, true, false, at);
    expect(asked).toEqual([NORMAL]);
  });

  it("after_ten_good_minutes_it_takes_a_step_back", () => {
    buffer.waiting(true, true);
    buffer.waiting(false, false);
    buffer.waiting(true, true);
    buffer.waiting(false, false);
    play(9 * 60, 60);
    expect(asked.at(-1)).toEqual(MOST);
    play(61, 60);
    expect(asked.at(-1)).toEqual(MORE);
    play(601, 60);
    expect(asked.at(-1)).toEqual(NORMAL);
    asked = [];
    play(3600, 60);
    expect(asked).toEqual([]);
  });

  it("a_pause_is_not_good_minutes", () => {
    buffer.waiting(true, true);
    buffer.waiting(false, false);
    asked = [];
    // Paused for an hour, so that it loads.
    at += 3600_000;
    play(60, 60);
    expect(asked).toEqual([]);
  });

  it("a_device_with_little_memory_never_loads_the_most", () => {
    buffer = new SmartBuffer((ask) => asked.push(ask), true);
    for (let i = 0; i < 3; i++) {
      buffer.waiting(true, true);
      buffer.waiting(false, false);
    }
    // How long it waits is another matter.
    expect(asked.at(-1)).toEqual({ ahead: "more", wait: 10 });
  });
});

describe("how long a film that stopped waits for more", () => {
  it("goes_on_with_what_there_is_before_another_source_would_take_over", () => {
    buffer.waiting(true, true);
    vi.advanceTimersByTime(SWITCH_AFTER_MS - 2001);
    expect(asked.at(-1)).toEqual(MORE);
    vi.advanceTimersByTime(1);
    expect(asked.at(-1)).toEqual({ ...MORE, wait: 1 });
    // The next stop waits for more again.
    buffer.waiting(false, false);
    expect(asked.at(-1)).toEqual(MORE);
  });

  it("waits_longer_when_no_other_source_is_coming", () => {
    buffer.waiting(true, true, true);
    vi.advanceTimersByTime(SWITCH_AFTER_MS);
    expect(asked.at(-1)).toEqual(MORE);
    vi.advanceTimersByTime(STALL_AFTER_MS / 2);
    expect(asked.at(-1)).toEqual({ ...MORE, wait: 1 });
  });

  it("nothing_is_said_once_the_film_goes_on_or_is_left", () => {
    buffer.waiting(true, true);
    buffer.waiting(false, false);
    asked = [];
    vi.advanceTimersByTime(STALL_AFTER_MS);
    buffer.waiting(true, true);
    asked = [];
    buffer.left();
    vi.advanceTimersByTime(STALL_AFTER_MS);
    expect(asked).toEqual([]);
  });

  it("a_jump_or_an_opening_goes_on_as_soon_as_it_can_however_bad_the_connection_was", () => {
    buffer.waiting(true, true);
    buffer.waiting(false, false);
    asked = [];
    buffer.waiting(true, false);
    expect(asked).toEqual([{ ...MORE, wait: 1 }]);
    // Only that wait: the next stop of its own fills again, and the level is what it was.
    buffer.waiting(false, false);
    expect(asked.at(-1)).toEqual(MORE);
    vi.advanceTimersByTime(STALL_AFTER_MS);
    expect(asked).toHaveLength(2);
  });

  it("a_jump_in_the_middle_of_a_stop_ends_the_wait_for_more", () => {
    play(10, 40);
    buffer.waiting(true, true);
    asked = [];
    pos += 600;
    buffer.moved(pos, pos, LENGTH, false, false, (at += 250));
    expect(asked).toEqual([{ ...MORE, wait: 1 }]);
    vi.advanceTimersByTime(STALL_AFTER_MS);
    expect(asked).toHaveLength(1);
  });

  it("the_next_source_starts_from_what_was_learned", () => {
    buffer.waiting(true, true);
    vi.advanceTimersByTime(SWITCH_AFTER_MS);
    buffer.left();
    asked = [];
    // The player may be another one by now: it is always told.
    buffer.opened(at);
    expect(asked).toEqual([MORE]);
  });
});

// ---- the same evenings with and without it ---------------------------------------------------

/** How many seconds of film arrive in the second `s` of the evening. */
type Line = (s: number) => number;

/**
 * An hour of a film over `line`, on a player that keeps loaded what `most` seconds the bytes make
 * and goes on after a stop as it is asked. Answers how often it stopped and for how long in all.
 */
function evening(line: Line, smart: boolean, normalSecs: number) {
  const secsFor = { normal: normalSecs, more: normalSecs * 2, most: (normalSecs * 10) / 3 };
  let ask = NORMAL;
  const run = new RunWatch();
  const watch = new SmartBuffer((to) => void (smart && (ask = to)));
  const step = 0.25;
  let now = 1000;
  let film = 0;
  let loaded = 5;
  let dry = false;
  let [stops, waited] = [0, 0];
  run.shown(now);
  watch.opened(now);
  while (film < 3600) {
    now += step * 1000;
    vi.advanceTimersByTime(step * 1000);
    const most = film + Math.min(600, secsFor[ask.ahead]);
    loaded = Math.min(3600, loaded + line(now / 1000) * step, Math.max(loaded, most));
    if (dry) {
      waited += step;
      if (loaded - film < ask.wait && loaded < 3600) continue;
      dry = false;
      run.buffering(false, now);
      watch.waiting(false, false);
      continue;
    }
    if (loaded - film < step) {
      dry = true;
      stops++;
      run.buffering(true, now);
      watch.waiting(true, run.starved);
      continue;
    }
    film += step;
    run.moved(film, true, 1, now);
    watch.moved(film, loaded, 3600, true, loaded >= most, now);
  }
  return { stops, waited: Math.round(waited) };
}

describe("an evening with it and without", () => {
  const every = (secs: number, away: number, rate: number): Line => (s) => (s % secs < away ? 0 : rate);
  const lines: Record<string, { line: Line; normal: number }> = {
    "a line that keeps up": { line: () => 3, normal: 150 },
    "4K, nothing comes for 25 s every 3 min": { line: every(180, 25, 4), normal: 18 },
    "4K, nothing comes for 40 s every 5 min": { line: every(300, 40, 3), normal: 18 },
    "short gaps on a line that barely keeps up": { line: every(12, 4, 1.45), normal: 50 },
    "a line a little slower than the film": { line: () => 0.9, normal: 50 },
  };

  it("the_numbers_of_docs_smart_buffer", () => {
    const told = Object.entries(lines).map(([name, { line, normal }]) => {
      const [today, smart] = [false, true].map((on) => evening(line, on, normal));
      expect(smart.stops, name).toBeLessThanOrEqual(today.stops);
      return `${name}: ${today.stops} stops, ${today.waited} s -> ${smart.stops} stops, ${smart.waited} s`;
    });
    expect(told).toMatchInlineSnapshot(`
      [
        "a line that keeps up: 0 stops, 0 s -> 0 stops, 0 s",
        "4K, nothing comes for 25 s every 3 min: 21 stops, 164 s -> 1 stops, 19 s",
        "4K, nothing comes for 40 s every 5 min: 13 stops, 304 s -> 2 stops, 40 s",
        "short gaps on a line that barely keeps up: 120 stops, 92 s -> 20 stops, 117 s",
        "a line a little slower than the film: 316 stops, 316 s -> 64 stops, 382 s",
      ]
    `);
  });
});
