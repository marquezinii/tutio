import { api } from "./api";
import { cached, listMs } from "./cache";
import type { MetaPreview } from "./types";

const HOUR = 60 * 60_000;

/**
 * What's popular, shown on Search while the box is empty: the top titles of the first movie
 * catalog on the home screen (else the first one). Kept in the shared cache, so whatever
 * clears it (an add-on installed, removed, switched off or reordered, an import, "Clear saved
 * catalogs") makes it read again.
 */
export async function loadTrending(): Promise<MetaPreview[]> {
  try {
    return await cached("trending", listMs(6 * HOUR), async () => {
      const board = await api.board();
      const c = board.find((x) => x.type === "movie") ?? board[0];
      // No add-on yet (first launch installs one in the background): ask again next time
      // rather than keep "nothing" for the whole run. A failed load isn't cached.
      if (!c) throw NONE;
      const items = await api.catalog(c);
      return items.filter((m, i) => items.findIndex((x) => x.id === m.id) === i).slice(0, 18);
    });
  } catch (e) {
    if (e === NONE) return [];
    throw e;
  }
}

const NONE = Symbol("no catalog");
