// Which of the library's titles are shown, and in what order.
import type { LibraryItem } from "./types";

export type LibrarySort = "recent" | "oldest" | "name";

interface View {
  /** One kind of title, or "all". */
  kind: string;
  query: string;
  sort: LibrarySort;
  /** The name on the card: the official one in the app's language, or the add-on's. */
  nameOf: (item: LibraryItem) => string;
  locale: string;
}

/** As names are compared here: without accents or capitals (R-DESC-4 says the same of the search). */
const fold = (s: string) => s.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();

export function shownTitles(items: LibraryItem[], { kind, query, sort, nameOf, locale }: View): LibraryItem[] {
  const q = fold(query).trim();
  const called = (name: string) => fold(name).includes(q);
  const list = items.filter((i) => (kind === "all" || i.metaType === kind) && (!q || called(nameOf(i)) || called(i.name)));
  if (sort === "name") {
    const collator = new Intl.Collator(locale, { sensitivity: "base", numeric: true });
    return list.sort((a, b) => collator.compare(nameOf(a), nameOf(b)));
  }
  return list.sort((a, b) => (sort === "oldest" ? a.addedAt - b.addedAt : b.addedAt - a.addedAt));
}
