import type { LibraryItem, MetaPreview } from "./types";

interface LibraryBackend {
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
  /** Which of the title's ids the library has it under. `null`: not known yet, or it couldn't
   * be read. */
  #under = $state.raw<string[] | null>(null);
  /** The library couldn't be read for this title: the button can ask again (`refresh`). */
  failed = $state(false);
  #ids: string[] = [];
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

  /** In the library? `null`: not known yet, or it couldn't be read. */
  get saved(): boolean | null {
    return this.#under && this.#under.length > 0;
  }

  /** A title came on screen: its state is unknown until the library answers (or, with
   * `remember`, known from the last read). `alsoKnownAs`: the id its card had, when its page
   * answered with another; it may have been saved under either. */
  open(metaId: string, alsoKnownAs?: string) {
    this.#ids = alsoKnownAs ? [metaId, alsoKnownAs] : [metaId];
    const known = this.#known;
    if (known) {
      ++this.#rev;
      this.failed = false;
      this.#under = this.#ids.filter((id) => known.has(id));
      return;
    }
    this.#under = null;
    this.refresh();
  }

  /** Reads the library again (another device changed it, or the last read failed). */
  refresh() {
    const ids = this.#ids;
    if (!ids.length) return;
    const rev = ++this.#rev;
    this.failed = false;
    this.backend.list().then(
      (l) => {
        if (rev !== this.#rev) return;
        this.#under = ids.filter((id) => l.some((x) => x.metaId === id));
        if (this.options.remember) this.#known = new Set(l.map((x) => x.metaId));
      },
      (e) => {
        if (rev !== this.#rev || this.#under !== null) return;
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

  /** Adds `m`, the title on screen, or removes it (under every id it was saved by). The button
   * flips at once; if the save fails it goes back (unless something newer landed meanwhile) and
   * the error is passed on. */
  async toggle(m: MetaPreview): Promise<void> {
    if (this.#under === null || this.#saving.has(m.id)) return;
    const adding = !this.#under.length;
    // Still in the library if a save fails.
    const left = [...this.#under];
    this.#under = adding ? [m.id] : [];
    const rev = ++this.#rev;
    this.#saving.add(m.id);
    try {
      if (adding) {
        await this.backend.add(m);
        this.#known?.add(m.id);
      }
      while (left.length) {
        await this.backend.remove(left[0]);
        this.#known?.delete(left[0]);
        left.shift();
      }
    } catch (e) {
      if (rev === this.#rev) this.#under = left;
      throw e;
    } finally {
      this.#saving.delete(m.id);
    }
  }
}
