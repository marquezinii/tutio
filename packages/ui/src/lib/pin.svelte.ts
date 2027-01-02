// The PIN question, asked over whatever screen is open: choosing a locked profile anywhere
// ("Who's watching?", the profile menu, Settings) goes through `askPin`, and PinPrompt.svelte
// (mounted once by the layout) shows it.
import type { PinAnswer } from "./pin";
import type { Profile } from "./types";

/** The profile asked for, and what the last try said (`required` on the first ask).
 * `grownUp`: leaving a kids profile, the PIN asked is the main profile's (R-PROF-10); `profile` is
 * then that one, or, when it isn't known to have a PIN, the one being chosen. With no PIN to ask
 * (`note` is `grownUp`), the prompt asks for numbers written out and answers once they are right. */
export const pinPrompt = $state<{ profile: Profile | null; note: PinAnswer | null; at: number; grownUp: boolean }>({
  profile: null,
  note: null,
  at: 0,
  grownUp: false,
});

let settle: ((pin: string | null) => void) | null = null;

/** Opens the question for `profile`; resolves with the PIN typed, or null when cancelled. */
export function askPin(profile: Profile, note: PinAnswer, grownUp = false): Promise<string | null> {
  settle?.(null);
  pinPrompt.profile = profile;
  pinPrompt.grownUp = grownUp;
  pinPrompt.note = note;
  pinPrompt.at = Date.now();
  return new Promise((resolve) => (settle = resolve));
}

/** The prompt's answer: a PIN to try, or null (cancel), which also closes it. */
export function answerPin(pin: string | null) {
  const done = settle;
  settle = null;
  if (pin === null) pinPrompt.profile = null;
  done?.(pin);
}

/** Closes the prompt (the profile was opened). */
export function closePin() {
  settle = null;
  pinPrompt.profile = null;
}
