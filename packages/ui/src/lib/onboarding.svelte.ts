import { api } from "./api";
import { t } from "./i18n/index.svelte";

/**
 * Whether the first-launch guide (`components/Welcome.svelte`) is open. The layout opens it on
 * a device's first launch (the `welcome_done` rule, E-1); Settings › Profiles opens it again on
 * request. Kept in memory only: reopening it changes nothing that is stored.
 */
export const onboarding = $state<{ open: boolean; first: boolean }>({ open: false, first: false });

/**
 * Nobody has set this device up: no guide gone through, no account. A setting that can't be read
 * counts as done: the guide is never forced on someone who may have used the app for months. A real
 * first launch still gets the home's own guide (no catalogs, nothing plays yet), so nobody is left
 * without a way in.
 */
export async function notSetUp(): Promise<boolean> {
  const [done, sync] = await Promise.all([
    api.setting("welcome_done").catch(() => "1"),
    api.syncStatus().catch(() => null),
  ]);
  return !done && !sync?.email;
}

/**
 * The database seeds one profile called "Principal": until the guide is done, it takes a name in the
 * language on screen, which must be the person's. Its avatar is drawn at random until somebody picks one.
 */
export async function nameDefaultProfile() {
  const { profiles } = await api.profiles();
  const first = profiles.find((p) => p.id === 1);
  if (first && first.name === "Principal" && !first.avatar) {
    await api.updateProfile(1, t("profile.default"), first.color, null);
  }
}

/** `first`: this device's first launch (no Esc to leave: the buttons say what happens). */
export function openOnboarding(first = false) {
  onboarding.first = first;
  onboarding.open = true;
}

export function closeOnboarding() {
  onboarding.open = false;
  onboarding.first = false;
}
