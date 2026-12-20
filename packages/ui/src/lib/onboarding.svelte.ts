/**
 * Whether the first-launch guide (`components/Welcome.svelte`) is open. The layout opens it on
 * a device's first launch (the `welcome_done` rule, E-1); Settings › Profiles opens it again on
 * request. Kept in memory only: reopening it changes nothing that is stored.
 */
export const onboarding = $state<{ open: boolean; first: boolean }>({ open: false, first: false });

/** `first`: this device's first launch (no Esc to leave: the buttons say what happens). */
export function openOnboarding(first = false) {
  onboarding.first = first;
  onboarding.open = true;
}

export function closeOnboarding() {
  onboarding.open = false;
  onboarding.first = false;
}
