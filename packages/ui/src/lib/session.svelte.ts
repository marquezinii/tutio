import { api } from "./api";
import { profileAvatar } from "./avatars";
import { pinAnswer, type PinAnswer } from "./pin";
import { askPin, closePin } from "./pin.svelte";
import type { Profile } from "./types";

/** Who is using the app right now. Shared by the top bar, the profile gate and pages. */
export const session = $state<{ profiles: Profile[]; active: number; ready: boolean; chosen: boolean }>({
  profiles: [],
  active: 1,
  ready: false,
  // Ask "who's watching?" once per launch when there is more than one profile.
  chosen: typeof sessionStorage !== "undefined" && sessionStorage.getItem("tutio.profileChosen") === "1",
});

/** Profiles a device keeps: the backend's MAX_PROFILES (crates/tutio-core/src/store/mod.rs);
 * scripts/i18n.test.mjs checks they and the texts agree. */
export const MAX_PROFILES = 8;

export const PROFILE_COLORS = ["#8CA0C8", "#8CB476", "#C88CB4", "#D4A65A", "#6FB7B7", "#C87B6B", "#9B8CD4", "#B4B4B4"];

export function activeProfile(): Profile | undefined {
  return session.profiles.find((p) => p.id === session.active);
}

export async function loadProfiles() {
  try {
    const { profiles, active } = await api.profiles();
    // Nobody is left with a bare letter: a profile without an avatar of its own gets one.
    session.profiles = profiles.map((p) => ({ ...p, avatar: profileAvatar(p.avatar, p.uid || String(p.id)) }));
    session.active = active;
    // A lone profile is already "chosen": adding a second one mid-session must not throw
    // the person out to "who's watching?". The question comes back on the next launch.
    if (profiles.length <= 1) markChosen();
  } finally {
    // Never leave the app blank: pages work with the default profile if this fails.
    session.ready = true;
  }
}

/**
 * Use profile `id`. A locked one asks its PIN first (over the current screen) and again after a
 * wrong one; the backend decides (`pin_required`, `pin_wrong`, `pin_wait:<s>`), so a PIN set on
 * the account's web page a moment ago is asked even before this list knows it. Resolves false
 * when the person gave up on the PIN. On another failure (usually a stale list: the profile
 * was deleted on another device) the list is reloaded and the error rethrown for the caller.
 */
export async function switchProfile(id: number): Promise<boolean> {
  const profile = session.profiles.find((p) => p.id === id);
  let note: PinAnswer | null = profile?.locked ? { kind: "required" } : null;
  let pin: string | null = null;
  for (;;) {
    if (note && profile) {
      pin = await askPin(profile, note);
      if (pin === null) return false;
    }
    try {
      await api.switchProfile(id, pin);
      break;
    } catch (e) {
      const answer = pinAnswer(e);
      if (answer && profile) {
        note = answer;
        continue;
      }
      closePin();
      await loadProfiles().catch(() => {});
      throw e;
    }
  }
  closePin();
  session.active = id;
  markChosen();
  return true;
}

/** "Switch profile" on phones: back to "who's watching?", as Netflix does. */
export function askWhoIsWatching() {
  session.chosen = false;
  sessionStorage.removeItem("tutio.profileChosen");
}

export function markChosen() {
  session.chosen = true;
  sessionStorage.setItem("tutio.profileChosen", "1");
}
