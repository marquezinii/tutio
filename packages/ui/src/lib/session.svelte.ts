import { api } from "./api";
import { profileAvatar } from "./avatars";
import { cacheClear, listsForKids } from "./cache";
import { inTab } from "./pageStorage";
import { pinAnswer, type PinAnswer } from "./pin";
import { askPin, closePin } from "./pin.svelte";
import type { Profile } from "./types";

/** Which profile "who's watching?" was answered with (its uid), for as long as the page lives. */
const CHOSEN_KEY = "tutio.profileChosen";
let profileRead = 0;
/** Reads of the list still out. */
let reading = 0;

/** Who is using the app right now. Shared by the top bar, the profile gate and pages. */
export const session = $state<{
  profiles: Profile[];
  active: number;
  ready: boolean;
  chosen: boolean;
  next: string | null;
  left: string | null;
  byHand: boolean;
}>({
  profiles: [],
  active: 1,
  ready: false,
  // Ask "who's watching?" once per launch when there is more than one profile. A page opened
  // again keeps the answer while the profile is the one it was about (`loadProfiles`).
  chosen: inTab.get(CHOSEN_KEY) !== null,
  // Where choosing somebody on "who's watching?" leads (see `askWhoIsWatching`).
  next: "/",
  // Who was watching when it was asked over their page, which waits for them (`pageWaits`).
  left: null,
  // The person asked for it: they may also change their mind (`mayGoBack`).
  byHand: false,
});

/** Profiles a device keeps: the backend's MAX_PROFILES (crates/tutio-core/src/store/mod.rs);
 * scripts/i18n.test.mjs checks they and the texts agree. */
export const MAX_PROFILES = 8;

export const PROFILE_COLORS = ["#8CA0C8", "#8CB476", "#C88CB4", "#D4A65A", "#6FB7B7", "#C87B6B", "#9B8CD4", "#B4B4B4"];

export function activeProfile(): Profile | undefined {
  return session.profiles.find((p) => p.id === session.active);
}

/** The profile in use is a kids profile: the interface leaves out what it can't do (the
 * backend refuses it anyway). */
export function isKids(): boolean {
  return !!activeProfile()?.kids;
}

// Row numbers can be reused on sign-out. A kids mark added or removed by sync also changes
// what the viewer may see. A rename leaves the same viewer and keeps the page in place.
const identity = $derived(JSON.stringify([session.active, activeProfile()?.uid, isKids()]));

export function viewer(): string {
  return identity;
}

/** Only a stable profile identity can own a search history across launches. */
export function viewerStorageKey(name: string): string | null {
  const uid = activeProfile()?.uid;
  return uid ? `tutio.${name}.${JSON.stringify([uid, isKids()])}` : null;
}

/** Somebody else is watching than `previous`: nothing kept for them is this one's. */
function forgetFor(previous: string) {
  if (previous === viewer()) return;
  listsForKids(isKids());
  cacheClear();
}

export async function loadProfiles() {
  const read = ++profileRead;
  ++reading;
  try {
    const { profiles, active } = await api.profiles().finally(() => --reading);
    if (read !== profileRead) return;
    const previous = viewer();
    // Nobody is left with a bare letter: a profile without an avatar of its own gets one.
    session.profiles = profiles.map((p) => ({ ...p, avatar: profileAvatar(p.avatar, p.uid || String(p.id)) }));
    session.active = active;
    forgetFor(previous);
    // A lone profile is already "chosen": adding a second one mid-session must not throw
    // the person out to "who's watching?". The question comes back on the next launch.
    if (profiles.length <= 1 && !activeProfile()?.locked) markChosen();
    // The backend went on as another profile by itself: the one in use was deleted, or signing
    // in replaced it with the account's first one. Nobody chose that one, and it may have a PIN.
    else if (session.chosen && inTab.get(CHOSEN_KEY) !== activeKey()) askWhoIsWatching();
  } finally {
    // Never leave the app blank: pages work with the default profile if this fails.
    if (read === profileRead) session.ready = true;
  }
}

/**
 * Use profile `id`. A locked one asks its PIN first (over the current screen) and again after a
 * wrong one; the backend decides (`pin_required`, `pin_wrong`, `pin_wait:<s>`), so a PIN set on
 * the account's web page a moment ago is asked even before this list knows it. An empty one asks
 * the backend again. Leaving a kids profile with no PIN to ask takes a grown-up all the same
 * (`grown_up_required`). Resolves false when the person gave up. On another failure (usually a
 * stale list: the profile was deleted on another device) the list is reloaded and the error
 * rethrown for the caller.
 */
export async function switchProfile(id: number): Promise<boolean> {
  const profile = session.profiles.find((p) => p.id === id);
  let note: PinAnswer | null = profile?.locked ? { kind: "required" } : null;
  // Leaving a kids profile for an open one asks the main profile's PIN, when it has one: whose it
  // is shows, since the wrong ones count against that profile.
  const grownUp = !profile?.locked && isKids() && !profile?.kids;
  let whose = profile;
  let pin: string | null = null;
  let answered = false;
  for (;;) {
    if (note && profile) {
      const said = await askPin(whose ?? profile, note, grownUp);
      if (said === null) return false;
      if (note.kind === "grownUp") answered = true;
      else pin = said;
    }
    try {
      await api.switchProfile(id, pin, answered);
      break;
    } catch (e) {
      const answer = pinAnswer(e);
      if (answer && profile) {
        if (grownUp && answer.kind !== "grownUp" && (!note || note.kind === "grownUp")) whose = await mainWithPin();
        note = answer;
        continue;
      }
      closePin();
      await loadProfiles().catch(() => {});
      throw e;
    }
  }
  closePin();
  // A list asked for before may still answer with the profile just left: dropped, and since it
  // was asked for a reason (a sync, a rename), asked again.
  const late = reading > 0;
  ++profileRead;
  const previous = viewer();
  session.active = id;
  forgetFor(previous);
  markChosen();
  if (late) loadProfiles().catch(() => {});
  return true;
}

/** The main profile, when the list says it has a PIN. Else the PIN asked is probably one just set
 * on the profile being chosen, which the list doesn't know yet. */
async function mainWithPin(): Promise<Profile | undefined> {
  const id = await api.addonsAccess().then((a) => a.mainId, () => null);
  return session.profiles.find((p) => p.id === id && p.locked);
}

/** Back to "who's watching?"; whoever is chosen lands on `next`. With null, whoever was watching
 * goes on where they were and another lands home. `byHand`: "Switch profile" on phones. */
export function askWhoIsWatching(next: string | null = "/", byHand = false) {
  session.chosen = false;
  session.next = next;
  session.left = next === null ? activeKey() : null;
  session.byHand = byHand;
  inTab.remove(CHOSEN_KEY);
}

/** The page under "who's watching?" is still the one of the profile in use: a sync may have
 * deleted that profile meanwhile, and nobody chose the one the backend went on as. */
export const pageWaits = () => session.left !== null && session.left === activeKey();

/** "Who's watching?" can be left without choosing: back to the page, asking its PIN again. */
export const mayGoBack = () => session.byHand && pageWaits();

/** "Who's watching?" is still to be answered: there is a choice to make, or a PIN to ask. */
export function gateNeeded(): boolean {
  return !session.chosen && (session.profiles.length > 1 || !!activeProfile()?.locked);
}

/** What tells the profile in use from the others, also once the database starts over. */
const activeKey = () => activeProfile()?.uid || String(session.active);

function markChosen() {
  session.chosen = true;
  session.next = "/";
  session.left = null;
  inTab.set(CHOSEN_KEY, activeKey());
}
