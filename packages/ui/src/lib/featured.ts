import type { CatalogRef, MetaPreview } from "./types";

/** How many home rows are read looking for wide artwork before the hero gives up. */
const HERO_ROWS = 8;
/** How long a row may take before the next one is asked too: add-ons on free hosting fall asleep. */
const LATE_MS = 1500;

/** The titles a catalog can show in the hero: wide artwork, each title once, at most `max`. */
export function wideTitles(items: MetaPreview[], max = 6): MetaPreview[] {
  return items.filter((m, i) => m.background && items.findIndex((x) => x.id === m.id) === i).slice(0, max);
}

/**
 * The hero's titles: the top of the first home catalog (in board order, up to `HERO_ROWS`)
 * that has wide artwork. A row that fails, has none or is late (`LATE_MS`) has the next one
 * asked, so the first answer with artwork is always the first in order that isn't holding the
 * page back. `[]`: nothing to feature (no row has any, or they all failed), so the page can
 * drop the hero instead of waiting for it. `undefined`: a newer load took over (`stale`),
 * nothing to apply.
 */
export async function pickFeatured(
  board: CatalogRef[],
  load: (c: CatalogRef) => Promise<MetaPreview[]>,
  stale: () => boolean,
): Promise<MetaPreview[] | undefined> {
  let found: MetaPreview[] | undefined;
  let settle = () => {};
  const some = new Promise<void>((done) => (settle = done));
  const asked: Promise<void>[] = [];
  for (const c of board.slice(0, HERO_ROWS)) {
    const answer = load(c)
      // A row that fails is skipped like one without artwork: the next one may have some.
      .catch(() => [] as MetaPreview[])
      .then((items) => {
        const wide = wideTitles(items);
        if (!wide.length) return;
        found ??= wide;
        settle();
      });
    asked.push(answer);
    await Promise.race([answer, some, new Promise((late) => setTimeout(late, LATE_MS))]);
    if (stale()) return undefined;
    if (found) return found;
  }
  await Promise.race([some, Promise.all(asked)]);
  return stale() ? undefined : (found ?? []);
}
