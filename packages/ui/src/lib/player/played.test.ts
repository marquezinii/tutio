import { describe, expect, it } from "vitest";
import { PlayedTime } from "./played.ts";

/** A player reporting its position every `every` seconds; `now` is the clock, in seconds. */
class Player {
  readonly time = new PlayedTime();
  now = 100;
  pos = 0;

  constructor(private every = 0.25) {}

  play(secs: number, { speed = 1, running = true } = {}): this {
    for (let left = secs; left > 1e-9; left -= this.every) {
      this.now += this.every;
      if (running) this.pos += this.every * speed;
      this.time.moved(this.pos, running, speed, this.now * 1000);
    }
    return this;
  }

  jump(to: number): this {
    this.pos = to;
    this.time.moved(to, true, 1, this.now * 1000);
    return this;
  }

  wait(secs: number): this {
    this.now += secs;
    return this;
  }
}

/** To the second or so: up to one report is lost where the picture starts moving again. */
function about(time: PlayedTime, secs: number) {
  expect(Math.abs(time.secs - secs), `${time.secs} for ${secs}`).toBeLessThan(1.5);
}

describe("PlayedTime", () => {
  it.each([0.25, 0.5, 1])("counts what plays, reported every %s s", (every) => {
    about(new Player(every).play(60).time, 60);
  });

  it("counts no pause, however long, whether or not the player goes on reporting", () => {
    const silent = new Player().play(30);
    silent.time.rest();
    silent.wait(3600);
    silent.time.rest();
    about(silent.play(30).time, 60);
    // Android says where it is while it stands still.
    about(new Player(0.5).play(30).play(600, { running: false }).play(30).time, 60);
  });

  it("counts no stall, told or not", () => {
    const told = new Player().play(30);
    told.time.rest();
    about(told.wait(40).play(30).time, 60);
    // The player never said it was waiting: the position stood still, or nothing came.
    about(new Player().play(30).wait(40).play(30).time, 60);
    const still = new Player().play(30);
    for (let i = 0; i < 80; i++) still.wait(0.5).jump(still.pos);
    about(still.play(30).time, 60);
  });

  it("counts nothing a jump skipped, forwards or back", () => {
    const p = new Player().play(30).jump(3000).play(30).jump(10).play(30).jump(20).play(30);
    about(p.time, 120);
    // A hundred taps on "10 s ahead" without watching.
    const taps = new Player().play(1);
    for (let i = 0; i < 100; i++) taps.wait(0.1).jump(taps.pos + 10);
    expect(taps.time.secs).toBeLessThan(12);
  });

  it("counts the person's time, not the film's, at another speed", () => {
    const p = new Player().play(60, { speed: 2 });
    expect(p.pos).toBeCloseTo(120);
    about(p.time, 60);
    about(new Player().play(60, { speed: 0.5 }).time, 60);
  });

  it("counts everything on a page that hears late, all at once or once a minute", () => {
    const busy = new Player().play(10);
    // Two seconds of positions delivered together.
    busy.wait(2);
    for (let i = 0; i < 8; i++) busy.jump(busy.pos + 0.25);
    about(busy.play(10).time, 22);
    about(new Player(60).play(600).time, 540);
  });

  it("counts a live channel whose window moves on under the picture", () => {
    const p = new Player(0.5);
    for (let i = 0; i < 20; i++) p.play(6).jump(p.pos - 6);
    about(p.time, 120);
  });

  it("starts over with each source, keeping what was watched", () => {
    const p = new Player().play(30);
    p.time.rest();
    p.pos = 0;
    about(p.wait(20).play(30).time, 60);
  });

  it("hands out whole seconds once, and takes back what wasn't saved", () => {
    const p = new Player().play(10.75);
    const first = p.time.take();
    expect(first.secs).toBe(10);
    expect(first.utcOffset).toBe(-new Date().getTimezoneOffset());
    expect(p.time.take().secs).toBe(0);
    p.time.giveBack(first);
    expect(p.play(0.75).time.take().secs).toBe(11);
  });

  it("forgets what wasn't the title", () => {
    const p = new Player().play(15);
    p.time.drop();
    expect(p.time.take().secs).toBe(0);
  });
});
