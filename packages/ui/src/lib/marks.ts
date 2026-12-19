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

/**
 * The seen marks a read brought, for the screen: items marked or unmarked on screen since the
 * read started (`touched`) keep what the screen shows `now`, since that click was saved after
 * or alongside the read; every other item comes from the read.
 */
export function landSeen(loaded: Iterable<string>, now: Set<string>, touched: Set<string>): Set<string> {
  return restoreMarks(new Set(loaded), [...touched], now);
}

/**
 * The seen marks changed on screen since a title's marks were asked for, for `landSeen`. Each
 * change gets a revision: when its save fails (the screen went back to what is saved), the read
 * decides those marks again, unless a newer change touched them since.
 */
export class TouchedMarks {
  #revs = new Map<string, number>();
  #rev = 0;

  /** `ids` were marked or unmarked on screen; the revision is for `release`. */
  touch(ids: string[]): number {
    const rev = ++this.#rev;
    for (const id of ids) this.#revs.set(id, rev);
    return rev;
  }

  /** The save of the change made at `rev` failed: its marks are the read's again. */
  release(ids: string[], rev: number) {
    for (const id of ids) if (this.#revs.get(id) === rev) this.#revs.delete(id);
  }

  get ids(): Set<string> {
    return new Set(this.#revs.keys());
  }
}
