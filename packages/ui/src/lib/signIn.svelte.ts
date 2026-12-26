// The account stopped accepting this device's sign-in (its password changed, somebody signed the
// device out, the account was deleted): nothing travels until the person signs in again (E-4).
// Home and the profile menu say so; Settings › Account has the form.
import { api } from "./api";
import { onDevice } from "./pageStorage";
import { isKids } from "./session.svelte";

/** "Later" hides Home's notice this long: who deleted the account may stay as they are. */
const LATER_MS = 7 * 86_400_000;
const LATER_KEY = "tutio.signInLater";

const signIn = $state({ ended: false, later: Number(onDevice.get(LATER_KEY)) || 0 });

/** Read as the app opens and whenever a sync changed something, that included. */
export async function readSignIn() {
  const s = await api.syncStatus().catch(() => null);
  if (!s) return;
  signIn.ended = !!(s.email && s.needsSignIn);
  // Synced again: the next time is another matter.
  if (signIn.later && s.lastSync && !s.needsSignIn) {
    signIn.later = 0;
    onDevice.remove(LATER_KEY);
  }
}

/** Whoever is watching may sign this device in again. A child manages no account (R-PROF-10). */
export const signInEnded = () => signIn.ended && !isKids();

/** A "later" from the future (the clock was put back) has run out. */
export function signInNoticeDue(now = Date.now()): boolean {
  return signInEnded() && !(signIn.later && now >= signIn.later && now - signIn.later < LATER_MS);
}

export function snoozeSignIn() {
  signIn.later = Date.now();
  onDevice.set(LATER_KEY, String(signIn.later));
}
