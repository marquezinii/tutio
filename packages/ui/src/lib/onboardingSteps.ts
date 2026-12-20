// Which steps the first-launch guide shows, and how, from what the device already has. The
// guide is for the configurator (GLOSSARY): bring the add-ons, make the profiles, put the family
// on every device. Whatever is already done turns into a quick confirmation, and a step with
// nothing left for this profile to do or confirm is left out. The guide asks again after every
// action inside it (a sign-in, an import, a restore), so it follows what just arrived.

export type StepId = "addons" | "people" | "family";

/** What the device has right now, as the guide reads it. */
export interface SetupFacts {
  /** An enabled add-on gives sources (`nothingPlays` is false); null while unknown. */
  plays: boolean | null;
  /** Profiles on this device. */
  profiles: number;
  /** An account server is configured in this build. */
  syncAvailable: boolean;
  /** This device is signed in to an account. */
  signedIn: boolean;
}

export type Step =
  /** `offer`: nothing plays yet, so the ways to bring add-ons lead; `ready`: something plays. */
  | { id: "addons"; mode: "offer" | "ready"; signIn: boolean }
  /** `create`: only the seeded profile; `confirm`: profiles already exist (made, imported, synced). */
  | { id: "people"; mode: "create" | "confirm" }
  /** `offer`: may sign in or create an account; `signedIn`: already is (a quick confirmation).
   * The family's own choices (the add-on lock among them) live in the account at tutio.online. */
  | { id: "family"; account: "offer" | "signedIn" };

export const STEP_ORDER: StepId[] = ["addons", "people", "family"];

/** The steps that apply, in order. Never empty: the profiles step always applies. */
export function setupSteps(f: SetupFacts): Step[] {
  const steps: Step[] = [
    // Signing in brings an account's add-ons: offered here too, for whoever already has one.
    { id: "addons", mode: f.plays ? "ready" : "offer", signIn: f.syncAvailable && !f.signedIn },
    // Any profile may add a profile (R-PROF-7), so this one always applies.
    { id: "people", mode: f.profiles > 1 ? "confirm" : "create" },
  ];
  // No account server in this build and no account: nothing in this step could happen.
  if (f.signedIn || f.syncAvailable) steps.push({ id: "family", account: f.signedIn ? "signedIn" : "offer" });
  return steps;
}

/** The step to show for `wanted`: itself, or the next one that applies; null when none is left. */
export function settle(steps: Step[], wanted: StepId): Step | null {
  const from = STEP_ORDER.indexOf(wanted);
  return steps.find((s) => STEP_ORDER.indexOf(s.id) >= from) ?? null;
}

/**
 * The step after (`1`) or before (`-1`) `current` among those that apply, by their order (so it
 * works when `current` itself no longer applies); null past either end.
 */
export function neighbour(steps: Step[], current: StepId, dir: 1 | -1): StepId | null {
  const at = STEP_ORDER.indexOf(current);
  const side = steps.filter((s) => (STEP_ORDER.indexOf(s.id) - at) * dir > 0);
  return (dir === 1 ? side[0] : side.at(-1))?.id ?? null;
}

/** "Step n of total" for `current`. */
export function position(steps: Step[], current: StepId): { n: number; total: number } {
  return { n: steps.findIndex((s) => s.id === current) + 1, total: steps.length };
}
