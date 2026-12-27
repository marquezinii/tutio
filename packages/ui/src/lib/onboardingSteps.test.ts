import { describe, expect, it } from "vitest";
import { neighbour, position, settle, setupSteps, type SetupFacts } from "./onboardingSteps";

// A real first launch: the seeded profile, only catalog and subtitles add-ons, no account yet.
const first: SetupFacts = { plays: false, profiles: 1, syncAvailable: true, signedIn: false };

describe("onboarding steps", () => {
  it("a_first_launch_offers_all_three_steps", () => {
    expect(setupSteps(first)).toEqual([
      { id: "addons", mode: "offer", signIn: true },
      { id: "people", mode: "create" },
      { id: "family", account: "offer" },
    ]);
  });

  it("add_ons_that_already_play_turn_the_first_step_into_a_confirmation", () => {
    expect(setupSteps({ ...first, plays: true })[0]).toEqual({ id: "addons", mode: "ready", signIn: true });
  });

  it("an_unknown_add_on_list_still_offers_the_ways_in", () => {
    expect(setupSteps({ ...first, plays: null })[0]).toMatchObject({ mode: "offer" });
  });

  it("profiles_that_already_exist_are_confirmed_not_created", () => {
    expect(setupSteps({ ...first, profiles: 3 })[1]).toEqual({ id: "people", mode: "confirm" });
  });

  it("signing_in_drops_the_sign_in_offers_and_turns_the_family_step_into_a_confirmation", () => {
    expect(setupSteps({ ...first, signedIn: true, plays: true, profiles: 4 })).toEqual([
      { id: "addons", mode: "ready", signIn: false },
      { id: "people", mode: "confirm" },
      { id: "family", account: "signedIn" },
    ]);
  });

  it("without_an_account_server_there_is_no_family_step", () => {
    const steps = setupSteps({ ...first, syncAvailable: false });
    expect(steps[0]).toMatchObject({ signIn: false });
    expect(steps.map((s) => s.id)).toEqual(["addons", "people"]);
  });

  it("a_step_that_no_longer_applies_moves_on_to_the_next_or_ends", () => {
    const steps = setupSteps({ ...first, syncAvailable: false });
    expect(settle(steps, "people")?.id).toBe("people");
    expect(settle(steps, "family")).toBeNull();
    expect(settle(setupSteps(first), "family")?.id).toBe("family");
  });

  it("moving_between_steps_stops_at_both_ends", () => {
    const steps = setupSteps(first);
    expect(neighbour(steps, "addons", -1)).toBeNull();
    expect(neighbour(steps, "addons", 1)).toBe("people");
    expect(neighbour(steps, "people", 1)).toBe("family");
    expect(neighbour(steps, "family", 1)).toBeNull();
    expect(neighbour(steps.slice(0, 2), "people", 1)).toBeNull();
    expect(neighbour(steps, "family", -1)).toBe("people");
  });

  it("moving_on_from_a_step_that_just_stopped_applying_still_finds_its_neighbours", () => {
    const steps = setupSteps({ ...first, syncAvailable: false });
    expect(neighbour(steps, "family", -1)).toBe("people");
    expect(neighbour(steps, "family", 1)).toBeNull();
  });

  it("counts_only_the_steps_that_apply", () => {
    expect(position(setupSteps(first), "people")).toEqual({ n: 2, total: 3 });
    expect(position(setupSteps({ ...first, syncAvailable: false }), "people")).toEqual({ n: 2, total: 2 });
  });
});
