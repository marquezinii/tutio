/**
 * Seen marks after a save of `items` failed: those items go back to how they were `before`
 * the save; every other mark stays as it is `now` (another mark made meanwhile may well have
 * been saved). A new set: the one on screen isn't changed in place.
 */
export function restoreMarks(now: Set<string>, items: string[], before: Set<string>): Set<string> {
  const out = new Set(now);
  for (const id of items) {
    if (before.has(id)) out.add(id);
    else out.delete(id);
  }
  return out;
}

/** The seen marks on screen, for `saveMarks`; `current`: still the title the save was for. */
export interface MarksOnScreen {
  current: () => boolean;
  get: () => Set<string>;
  set: (marks: Set<string>) => void;
}

/**
 * Runs `save` for `items` (already shown as marked or unmarked). If it fails, those items go
 * back to how they were `before` (see `restoreMarks`), unless the page moved on to another
 * title meanwhile, and the error is passed on.
 */
export async function saveMarks(save: () => Promise<unknown>, items: string[], before: Set<string>, screen: MarksOnScreen) {
  try {
    await save();
  } catch (e) {
    if (screen.current()) screen.set(restoreMarks(screen.get(), items, before));
    throw e;
  }
}
