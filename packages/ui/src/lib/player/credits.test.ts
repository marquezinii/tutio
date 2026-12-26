import { describe, expect, it } from "vitest";
import type { SkipSegment, Video } from "../types";
import { creditsAt, offerNext, sceneAfter, skipTarget, staysOver } from "./credits";

const seg = (kind: SkipSegment["kind"], start: number, end: number): SkipSegment => ({ kind, start, end, sure: true });
const LENGTH = 3000;
const credits = seg("credits", 2700, 3000);
// The credits run over a scene, as the core splits them.
const withScene = [seg("intro", 60, 120), seg("credits", 2700, 2850), seg("scene", 2850, 2900), seg("credits", 2900, 3000)];

describe("the credits playing", () => {
  it("are_the_part_the_film_is_in", () => {
    expect(creditsAt([credits], 2699, LENGTH)).toBeNull();
    expect(creditsAt([credits], 2700, LENGTH)).toBe(credits);
    expect(creditsAt([seg("intro", 60, 120)], 80, LENGTH)).toBeNull();
    // The scene is no credits: whoever watches it isn't in them.
    expect(creditsAt(withScene, 2860, LENGTH)).toBeNull();
    expect(creditsAt(withScene, 2950, LENGTH)).toBe(withScene[3]);
  });

  it("last_until_the_file_does_when_only_a_logo_comes_after", () => {
    const short = seg("credits", 2700, 2985);
    expect(creditsAt([short], 2990, LENGTH)).toBe(short);
    expect(creditsAt([short], LENGTH, LENGTH)).toBe(short);
    // More than a logo left (a preview, a scene nobody timed): they are over.
    const early = seg("credits", 2700, 2900);
    expect(creditsAt([early], 2901, LENGTH)).toBeNull();
    // A scene comes after them, however little is left.
    const tight = [seg("credits", 2700, 2985), seg("scene", 2988, 2998)];
    expect(creditsAt(tight, 2986, LENGTH)).toBeNull();
  });
});

describe("a scene after them", () => {
  it("is_the_next_one_still_to_come", () => {
    expect(sceneAfter(withScene, withScene[1])).toBe(withScene[2]);
    expect(sceneAfter(withScene, withScene[3])).toBeNull();
    expect(sceneAfter([credits], credits)).toBeNull();
    // One before the credits is over by then.
    expect(sceneAfter([seg("scene", 2650, 2700), credits], credits)).toBeNull();
  });

  it("is_where_skipping_the_credits_leads_when_nothing_else_is_between", () => {
    expect(skipTarget(withScene, withScene[1])).toEqual({ to: 2850, scene: true });
    expect(skipTarget(withScene, withScene[3])).toEqual({ to: 3000, scene: false });
    // Timed by different people, they may miss each other by a moment.
    expect(skipTarget([seg("credits", 2700, 2848), withScene[2]], seg("credits", 2700, 2848))).toEqual({ to: 2850, scene: true });
    // Two minutes nobody timed may well be another scene: skipping stops there.
    const apart = seg("credits", 2500, 2730);
    expect(skipTarget([apart, withScene[2]], apart)).toEqual({ to: 2730, scene: false });
    expect(skipTarget(withScene, withScene[0])).toEqual({ to: 120, scene: false });
  });
});

describe("the button without the controls", () => {
  it("is_over_the_credits_only_as_they_start", () => {
    expect(staysOver(credits, 2700, false)).toBe(true);
    expect(staysOver(credits, 2709, false)).toBe(true);
    expect(staysOver(credits, 2710, false)).toBe(false);
    // An intro's is there to the end: it is short, and it is why the button exists.
    expect(staysOver(withScene[0], 119, false)).toBe(true);
  });

  it("is_not_over_credits_somebody_chose_to_watch", () => {
    expect(staysOver(credits, 2701, true)).toBe(false);
    expect(staysOver(withScene[0], 61, true)).toBe(true);
  });
});

describe("the next episode during the credits", () => {
  const following = { id: "tt1:1:2" } as Video;
  const now = { segments: [credits], time: 2750, duration: LENGTH, following, autoNext: true, dismissed: false };

  it("is_offered_while_they_run", () => {
    expect(offerNext(now)).toBe(true);
    expect(offerNext({ ...now, time: 2600 })).toBe(false);
    // The end itself is the countdown's, and the card is there until it comes.
    expect(offerNext({ ...now, time: LENGTH })).toBe(true);
    expect(offerNext({ ...now, segments: withScene, time: 2860 })).toBe(false);
  });

  it("is_not_without_one_nor_for_who_turned_it_off_or_chose_the_credits", () => {
    expect(offerNext({ ...now, following: null })).toBe(false);
    expect(offerNext({ ...now, autoNext: false })).toBe(false);
    expect(offerNext({ ...now, dismissed: true })).toBe(false);
  });
});
