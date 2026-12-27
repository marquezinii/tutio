// Which of the library's titles are shown, and in what order.
import type { LibraryItem } from "./types";

/** Finding a title by the name shown takes the names of them all, and asking for more than this
 * many would keep the rest of the app waiting. */
export const MAX_NAMES = 500;

export type LibrarySort = "recent" | "oldest" | "name";

/** Every title, what is left to watch, or what was seen. */
export type LibrarySeen = "all" | "toWatch" | "seen";

interface View {
  /** One kind of title, or "all". */
  kind: string;
  seen: LibrarySeen;
  query: string;
  sort: LibrarySort;
  /** The name on the card: the official one in the app's language, or the add-on's. */
  nameOf: (item: LibraryItem) => string;
  /** Seen, by its id (lib/seenTitles.svelte.ts). */
  isSeen: (metaId: string) => boolean;
  locale: string;
}

/** As names are compared here: without accents or capitals (R-DESC-4 says the same of the search). */
const fold = (s: string) => s.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();

export function shownTitles(items: LibraryItem[], { kind, seen, query, sort, nameOf: read, isSeen, locale }: View): LibraryItem[] {
  // Each name once: sorting compares it with a dozen others, and the list is sorted again as
  // each few official names arrive.
  const names = new Map<LibraryItem, string>();
  const nameOf = (i: LibraryItem) => {
    let name = names.get(i);
    if (name === undefined) names.set(i, (name = read(i)));
    return name;
  };
  const q = fold(query).trim();
  const called = (name: string) => fold(name).includes(q);
  const wanted = (i: LibraryItem) => (kind === "all" || i.metaType === kind) && (seen === "all" || isSeen(i.metaId) === (seen === "seen"));
  const list = items.filter((i) => wanted(i) && (!q || called(nameOf(i)) || called(i.name)));
  if (sort === "name") {
    const collator = new Intl.Collator(locale, { sensitivity: "base", numeric: true });
    return list.sort((a, b) => collator.compare(nameOf(a), nameOf(b)));
  }
  return list.sort((a, b) => (sort === "oldest" ? a.addedAt - b.addedAt : b.addedAt - a.addedAt));
}
