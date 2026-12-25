// Which of the library's titles are shown, and in what order.
import type { LibraryItem } from "./types";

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

export function shownTitles(items: LibraryItem[], { kind, seen, query, sort, nameOf, isSeen, locale }: View): LibraryItem[] {
  const q = query.trim().toLocaleLowerCase();
  const called = (name: string) => name.toLocaleLowerCase().includes(q);
  const wanted = (i: LibraryItem) => (kind === "all" || i.metaType === kind) && (seen === "all" || isSeen(i.metaId) === (seen === "seen"));
  const list = items.filter((i) => wanted(i) && (!q || called(nameOf(i)) || called(i.name)));
  if (sort === "name") {
    const collator = new Intl.Collator(locale, { sensitivity: "base", numeric: true });
    return list.sort((a, b) => collator.compare(nameOf(a), nameOf(b)));
  }
  return list.sort((a, b) => (sort === "oldest" ? a.addedAt - b.addedAt : b.addedAt - a.addedAt));
}
