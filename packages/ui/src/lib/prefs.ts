/**
 * Saved preferences that a page edits: nothing is saved until the saved copy has been read
 * (or turned out unreadable), so a quick tap can't overwrite it with the defaults.
 */
export function settledStore<T>(load: () => Promise<T>, save: (value: T) => Promise<void>) {
  let settled = false;
  return {
    get settled() {
      return settled;
    },
    load: () =>
      load().finally(() => {
        settled = true;
      }),
    /** False (and nothing saved) while the saved copy is still loading. */
    async save(value: T): Promise<boolean> {
      if (!settled) return false;
      await save(value);
      return true;
    },
  };
}
