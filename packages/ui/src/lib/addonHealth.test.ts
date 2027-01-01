import { describe, expect, test, vi } from "vitest";
import type { AddonHealth, HealthDay } from "./types";

// The key itself, then what it was filled with: the texts are the translators' business.
vi.mock("./i18n/index.svelte", () => {
  const t = (key: string, vars?: Record<string, string | number>) => (vars ? `${key} ${Object.values(vars).join("/")}` : key);
  return { t, tn: (key: string, n: number, vars = {}) => t(key, { ...vars, n }), locale: () => "en" };
});

const { healthDay, healthFigures, healthLine, healthMonth, seconds } = await import("./addonHealth");

const none: HealthDay = { asked: 0, answered: 0, answerMs: null };
const health = (over: Partial<AddonHealth> = {}): AddonHealth => ({
  addonUrl: "https://a/manifest.json",
  state: "good",
  asked: 10,
  answered: 9,
  answerMs: 1840,
  troubles: [],
  played: 0,
  failed: 0,
  broke: 0,
  pictureMs: null,
  watchedSecs: 0,
  stops: 0,
  days: Array(30).fill(none),
  ...over,
});
const names = (h: AddonHealth) => healthFigures(h).map(([name]) => name.replace("addons.health.", ""));
const value = (h: AddonHealth, name: string) => healthFigures(h).find(([n]) => n === `addons.health.${name}`)?.[1];

describe("a source add-on's health, in words", () => {
  test("the_line_says_how_it_is_and_how_long_it_takes", () => {
    expect(healthLine(health())).toBe("addons.health.good · addons.health.answersIn 1.8 sec");
    expect(healthLine(health({ answerMs: null }))).toBe("addons.health.good");
    // A time of before says nothing of one that is gone, nor does a single answer.
    for (const state of ["down", "refusing"] as const) expect(healthLine(health({ state }))).toBe(`addons.health.${state}`);
    expect(healthLine(health({ state: "unknown" }))).toBe("addons.health.unknown");
  });

  test("times_are_read_at_a_glance", () => {
    expect([12, 940, 1840, 12_640].map(seconds)).toEqual(["0.1 sec", "0.9 sec", "1.8 sec", "13 sec"]);
  });

  test("only_figures_there_is_something_to_say_of", () => {
    expect(names(health())).toEqual(["answered", "answerTime"]);
    const used = health({ played: 3, failed: 1, broke: 2, pictureMs: 3200, watchedSecs: 19_200, stops: 2, troubles: [{ trouble: "timeout", count: 1 }] });
    expect(names(used)).toEqual(["answered", "answerTime", "sources", "broke", "picture", "stops", "troubles"]);
    expect(value(used, "answered")).toBe("addons.health.ofRequests 9/10");
    expect(value(used, "sources")).toBe("addons.health.ofTries 3/4");
    expect(value(used, "broke")).toBe("2");
    expect(value(used, "stops")).toBe("addons.health.stopsIn 2/5h 20m");
    expect(value(health({ watchedSecs: 7200 }), "stops")).toBe("addons.health.stopsIn 0/2h");
    expect(value(health({ watchedSecs: 2400 }), "stops")).toBe("addons.health.stopsIn 0/40m");
    const troubles = health({ troubles: [{ trouble: "busy", count: 4 }, { trouble: "broken", count: 1 }] });
    expect(value(troubles, "troubles")).toBe("4× addons.health.busy\n1× addons.health.broken");
  });

  test("one_that_is_gone_says_when_it_last_answered", () => {
    const days = health().days.with(27, { asked: 3, answered: 1, answerMs: 900 });
    expect(value(health({ state: "down", days }), "lastAnswer")).toBe("2 days ago");
    expect(value(health({ state: "refusing" }), "lastAnswer")).toBe("addons.health.noAnswer");
  });

  test("a_day_by_its_date", () => {
    const now = new Date(2027, 0, 1, 0, 20);
    const days = [none, { asked: 2, answered: 0, answerMs: null }, { asked: 4, answered: 3, answerMs: 1500 }];
    expect([0, 1, 2].map((i) => healthDay(days, i, now))).toEqual([
      "addons.health.dayNone Dec 30",
      "Dec 31: addons.health.ofRequests 0/2",
      "Jan 1: addons.health.ofRequests 3/4, 1.5 sec",
    ]);
    expect(healthMonth(days)).toBe("addons.health.month: addons.health.ofRequests 3/6");
  });
});
