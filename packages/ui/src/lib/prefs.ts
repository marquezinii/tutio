/**
 * Saved preferences that a page edits: nothing is saved until the saved copy has been read
 * (or turned out unreadable), so a quick tap can't overwrite it with the defaults. A read the
 * app didn't answer doesn't count: the saved copy may be fine, and saving then would replace
 * it with the defaults. Callers read it again before saving (see `saveUi`).
 */
export function settledStore<T>(load: () => Promise<T>, save: (value: T) => Promise<void>) {
  let settled = false;
  let loading: Promise<T> | null = null;
  return {
    get settled() {
      return settled;
    },
    /** One read at a time: a call while one is running gets that one. */
    load: (): Promise<T> =>
      (loading ??= load()
        .then(
          (value) => {
            settled = true;
            return value;
          },
          (e) => {
            // Saved but not readable (bad JSON): nothing to keep, the defaults may replace it.
            if (e instanceof SyntaxError) settled = true;
            throw e;
          },
        )
        .finally(() => {
          loading = null;
        })),
    /** False (and nothing saved) while the saved copy hasn't been read. */
    async save(value: T): Promise<boolean> {
      if (!settled) return false;
      await save(value);
      return true;
    },
  };
}
