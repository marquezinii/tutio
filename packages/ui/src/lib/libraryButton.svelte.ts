import type { LibraryItem, MetaPreview } from "./types";

export interface LibraryBackend {
  list: () => Promise<LibraryItem[]>;
  add: (m: MetaPreview) => Promise<unknown>;
  remove: (metaId: string) => Promise<unknown>;
}

/**
 * Whether the title on screen is in the library, for its button. Unknown (`null`) until the
 * library answers for that title, and no click is taken meanwhile: it couldn't tell add from
 * remove. Every title change, read and click moves a revision on, and an answer or a failed
 * save only lands if nothing newer happened since it started: a late list for the previous
 * title, or one asked before a click, can't overwrite what the screen shows now.
 */
export class LibraryButton {
  /** In the library? `null`: not known yet, or it couldn't be read. */
  saved = $state<boolean | null>(null);
  /** The library couldn't be read for this title: the button can ask again (`refresh`). */
  failed = $state(false);
  #title: string | null = null;
  #rev = 0;
  // Titles with a save still out: a double click can't send add and remove in a race.
  #saving = new Set<string>();
  // With `remember`: the library's titles as last read, kept up to date by this button's own
  // saves, so a new title on screen needs no read (the hero changes title every few seconds).
  #known: Set<string> | null = null;

  constructor(
    private backend: LibraryBackend,
    private onReadFailed: (e: unknown) => void = () => {},
    private options: { remember?: boolean } = {},
  ) {}

  /** A title came on screen: its state is unknown until the library answers (or, with
   * `remember`, known from the last read). */
  open(metaId: string) {
    this.#title = metaId;
    if (this.#known) {
      ++this.#rev;
      this.failed = false;
      this.saved = this.#known.has(metaId);
      return;
    }
    this.saved = null;
    this.refresh();
  }

  /** Reads the library again (another device changed it, or the last read failed). */
  refresh() {
    const title = this.#title;
    if (title === null) return;
    const rev = ++this.#rev;
    this.failed = false;
    this.backend.list().then(
      (l) => {
        if (rev !== this.#rev) return;
        this.saved = l.some((x) => x.metaId === title);
        if (this.options.remember) this.#known = new Set(l.map((x) => x.metaId));
      },
      (e) => {
        if (rev !== this.#rev || this.saved !== null) return;
        this.failed = true;
        this.onReadFailed(e);
      },
    );
  }

  /** The button was pressed for `m`, the title on screen: while the library couldn't be read
   * it asks again; while its answer is still out nothing happens; else `toggle`. */
  async press(m: MetaPreview): Promise<void> {
    if (this.saved === null) {
      if (this.failed) this.refresh();
      return;
    }
    await this.toggle(m);
  }

  /** Adds or removes `m`, the title on screen. The button flips at once; if the save fails it
   * goes back (unless something newer landed meanwhile) and the error is passed on. */
  async toggle(m: MetaPreview): Promise<void> {
    if (this.saved === null || this.#saving.has(m.id)) return;
    const next = !this.saved;
    this.saved = next;
    const rev = ++this.#rev;
    this.#saving.add(m.id);
    try {
      await (next ? this.backend.add(m) : this.backend.remove(m.id));
      if (next) this.#known?.add(m.id);
      else this.#known?.delete(m.id);
    } catch (e) {
      if (rev === this.#rev) this.saved = !next;
      throw e;
    } finally {
      this.#saving.delete(m.id);
    }
  }
}
