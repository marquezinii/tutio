import type { AddonsAccess } from "./types";

// Who may change which profile, as the core decides it (tutio-core store/household.rs,
// R-PROF-6): the screens offer only what the backend would accept. `access` unknown (still
// loading or failed): everything is offered and the backend still decides.

/** Only the main profile edits the main profile. */
export function mayEditProfile(access: AddonsAccess | null, id: number): boolean {
  return !access || access.isMain || id !== access.mainId;
}

/** Never the main profile; with the family lock on, only the main one deletes someone else. */
export function mayDeleteProfile(access: AddonsAccess | null, id: number, active: number): boolean {
  if (!access) return true;
  if (id === access.mainId) return false;
  return !access.locked || access.isMain || id === active;
}
