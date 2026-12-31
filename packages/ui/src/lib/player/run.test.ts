import { beforeEach, describe, expect, it } from "vitest";
import { RunWatch } from "./run";

let run: RunWatch;
let at: number;
let pos: number;

/** The film plays for `secs`, telling its position twice a second as the players do. */
function play(secs: number, speed = 1) {
  run.moved(pos, true, speed, at);
  for (let i = 0; i < secs * 2; i++) {
    at += 500;
    pos += 0.5 * speed;
    run.moved(pos, true, speed, at);
  }
}

/** It stands still for want of data. */
function wait(secs: number) {
  run.buffering(true, at);
  at += secs * 1000;
  run.buffering(false, at);
}

beforeEach(() => {
  run = new RunWatch();
  at = 1000;
  pos = 0;
  run.shown(at);
});

describe("how a source goes on", () => {
  it("a_film_that_never_stops_is_told_by_how_long_it_was_watched", () => {
    play(200);
    expect(run.take(at)).toEqual({ secs: 200, waits: 0, waited: 0 });
    // Once.
    expect(run.take(at)).toBeNull();
  });

  it("what_smart_buffer_waits_for_beyond_enough_is_not_the_sources_doing", () => {
    play(200);
    run.buffering(true, at);
    at += 1500;
    run.hold("filling", true, at);
    at += 4000;
    expect(run.starved).toBe(true);
    run.buffering(false, at);
    run.hold("filling", false, at);
    play(10);
    expect(run.take(at)).toEqual({ secs: 210, waits: 1, waited: 1.5 });
  });

  it("a_film_is_starved_only_while_it_stands_still_by_itself", () => {
    run.buffering(true, at);
    expect(run.starved).toBe(false); // it has just opened
    run.buffering(false, at);
    play(20);
    run.buffering(true, at);
    expect(run.starved).toBe(true);
    run.buffering(false, at);
    expect(run.starved).toBe(false);
    run.jumped(at);
    run.buffering(true, at);
    expect(run.starved).toBe(false);
  });

  it("every_stop_for_data_counts_with_how_long_it_took", () => {
    play(60);
    wait(4);
    play(60);
    wait(6);
    play(60);
    expect(run.take(at)).toEqual({ secs: 180, waits: 2, waited: 10 });
  });

  it("one_left_while_it_waits_counts_the_wait_so_far", () => {
    play(60);
    run.buffering(true, at);
    expect(run.take(at + 30_000)).toEqual({ secs: 60, waits: 1, waited: 30 });
  });

  it("the_wait_before_the_picture_and_the_one_after_a_jump_are_nobodys", () => {
    run = new RunWatch();
    run.buffering(true, at);
    at += 8000;
    run.shown(at);
    at += 1000;
    run.buffering(false, at);
    play(60);
    run.jumped(at);
    pos += 600;
    wait(7);
    play(60);
    expect(run.take(at)).toEqual({ secs: 120, waits: 0, waited: 0 });
  });

  it("a_jump_ends_the_wait_it_interrupts", () => {
    play(60);
    run.buffering(true, at);
    run.jumped(at + 3000);
    run.buffering(false, at + 9000);
    expect(run.take(at + 9000)).toEqual({ secs: 60, waits: 1, waited: 3 });
  });

  it("a_jump_the_page_never_heard_of_is_known_by_the_position", () => {
    play(60);
    pos += 600;
    run.moved(pos, true, 1, at);
    wait(4);
    play(60);
    expect(run.take(at)).toMatchObject({ waits: 0, waited: 0 });
  });

  it("a_paused_film_or_a_device_without_network_waits_for_nothing", () => {
    play(60);
    run.buffering(true, at);
    run.hold("paused", true, at + 2000);
    run.hold("paused", false, at + 60_000);
    run.buffering(false, at + 61_000);
    // One wait, of the seconds nobody had it paused.
    expect(run.take(at + 61_000)).toEqual({ secs: 60, waits: 1, waited: 3 });

    run.shown(at);
    play(60);
    run.hold("offline", true, at);
    wait(20);
    run.hold("offline", false, at);
    play(60);
    expect(run.take(at)).toEqual({ secs: 120, waits: 0, waited: 0 });
  });

  it("a_pause_in_the_middle_of_a_wait_is_still_one_wait_on_Android", () => {
    play(60);
    run.buffering(true, at);
    // Pausing, its player says that it waits no more; going on, that it does again.
    run.hold("paused", true, at + 11_000);
    run.buffering(false, at + 11_000);
    run.hold("paused", false, at + 30_000);
    run.buffering(true, at + 30_000);
    run.buffering(false, at + 41_000);
    at += 41_000;
    expect(run.take(at)).toEqual({ secs: 60, waits: 1, waited: 22 });

    // One that ended while paused is over: the next is another.
    run.shown(at);
    play(60);
    run.buffering(true, at);
    run.hold("paused", true, at + 4000);
    run.buffering(false, at + 4000);
    at += 60_000;
    run.hold("paused", false, at);
    play(60);
    wait(4);
    expect(run.take(at)).toEqual({ secs: 120, waits: 2, waited: 8 });
  });

  it("a_pause_does_not_make_a_jumps_wait_count", () => {
    for (const android of [false, true]) {
      run.shown(at);
      play(60);
      run.jumped(at);
      run.buffering(true, at);
      run.hold("paused", true, at + 2000);
      if (android) run.buffering(false, at + 2000);
      run.hold("paused", false, at + 8000);
      if (android) run.buffering(true, at + 8000);
      run.buffering(false, at + 14_000);
      at += 14_000;
      expect(run.take(at)).toEqual({ secs: 60, waits: 0, waited: 0 });
    }
  });

  it("a_stop_at_twice_the_speed_says_nothing_of_the_film_and_none_at_all_does", () => {
    play(60, 2);
    wait(4);
    expect(run.take(at)).toBeNull();
    run.shown(at);
    play(60, 2);
    expect(run.take(at)).toEqual({ secs: 60, waits: 0, waited: 0 });
  });

  it("the_next_source_starts_from_nothing", () => {
    play(60);
    run.buffering(true, at);
    run.take(at);
    // Its own opening wait, still without a picture.
    run.buffering(true, at);
    at += 9000;
    run.buffering(false, at);
    run.shown(at);
    play(10);
    expect(run.take(at)).toEqual({ secs: 10, waits: 0, waited: 0 });
  });
});

describe("a source that keeps stopping", () => {
  it("is one that stopped three times in five minutes", () => {
    play(60);
    wait(4);
    play(60);
    wait(4);
    play(60);
    expect(run.struggling(at)).toBe(false);
    run.buffering(true, at);
    expect(run.struggling(at)).toBe(true);
  });

  it("isn't one that stops now and then", () => {
    for (let i = 0; i < 6; i++) {
      play(200);
      wait(4);
    }
    expect(run.struggling(at)).toBe(false);
  });

  it("isn't one somebody jumps about in", () => {
    for (let i = 0; i < 5; i++) {
      run.jumped(at);
      wait(4);
      play(20);
    }
    expect(run.struggling(at)).toBe(false);
  });

  it("says whether the wait under way is a jump's", () => {
    play(60);
    run.buffering(true, at);
    expect(run.jumping).toBe(false);
    run.buffering(false, at);
    play(10);
    run.jumped(at);
    run.buffering(true, at);
    expect(run.jumping).toBe(true);
  });

  it("a source that stops as soon as it shows a picture isn't waited for like a jump", () => {
    run.take(at);
    run.shown(at);
    run.buffering(true, at + 500);
    expect(run.jumping).toBe(false);
    expect(run.struggling(at + 500)).toBe(false);
  });

  it("is forgotten with the source", () => {
    for (let i = 0; i < 3; i++) {
      play(30);
      wait(4);
    }
    expect(run.struggling(at)).toBe(true);
    run.take(at);
    run.shown(at);
    expect(run.struggling(at)).toBe(false);
  });
});
