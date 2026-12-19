import type { CatalogRef, MetaPreview } from "./types";

/** How many home rows are read looking for wide artwork before the hero gives up. */
export const HERO_ROWS = 8;

/** The titles a catalog can show in the hero: wide artwork, each title once, at most `max`. */
export function wideTitles(items: MetaPreview[], max = 6): MetaPreview[] {
  return items.filter((m, i) => m.background && items.findIndex((x) => x.id === m.id) === i).slice(0, max);
}

/**
 * The hero's titles: the top of the first home catalog (in board order, up to `HERO_ROWS`)
 * that has wide artwork. `[]`: nothing to feature (no row has any, or they all failed), so
 * the page can drop the hero instead of waiting for it. `undefined`: a newer load took over
 * (`stale`), nothing to apply.
 */
export async function pickFeatured(
  board: CatalogRef[],
  load: (c: CatalogRef) => Promise<MetaPreview[]>,
  stale: () => boolean,
): Promise<MetaPreview[] | undefined> {
  for (const c of board.slice(0, HERO_ROWS)) {
    // A row that fails is skipped like one without artwork: the next one may have some.
    const items = await load(c).catch(() => [] as MetaPreview[]);
    if (stale()) return undefined;
    const wide = wideTitles(items);
    if (wide.length) return wide;
  }
  return stale() ? undefined : [];
}
