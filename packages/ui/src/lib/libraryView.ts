// Which of the library's titles are shown, and in what order.
import type { LibraryItem } from "./types";

/** Finding a title by the name shown takes the names of them all, and asking for more than this
 * many would keep the rest of the app waiting. */
export const MAX_NAMES = 500;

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

export function shownTitles(items: LibraryItem[], { kind, query, sort, nameOf, locale }: View): LibraryItem[] {
  const fold = (text: string) => text.normalize("NFD").replace(/\p{M}/gu, "").toLocaleLowerCase(locale);
  const q = fold(query.trim());
  const called = (name: string) => fold(name).includes(q);
  const list = items.filter((i) => (kind === "all" || i.metaType === kind) && (!q || called(nameOf(i)) || called(i.name)));
  if (sort === "name") {
    const collator = new Intl.Collator(locale, { sensitivity: "base", numeric: true });
    return list.sort((a, b) => collator.compare(nameOf(a), nameOf(b)));
  }
  return list.sort((a, b) => (sort === "oldest" ? a.addedAt - b.addedAt : b.addedAt - a.addedAt));
}
