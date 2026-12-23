// What the page itself remembers in the browser (small choices; everything else is in the core's
// database). A browser told to keep nothing throws on the very mention of its storage, and a full
// one when something is saved: the choice then lasts while the page does.

function remembered(storage: () => Storage) {
  const here = new Map<string, string>();
  return {
    get(key: string): string | null {
      try {
        return here.get(key) ?? storage().getItem(key);
      } catch {
        return null;
      }
    },
    set(key: string, value: string) {
      try {
        storage().setItem(key, value);
        here.delete(key);
      } catch {
        here.set(key, value);
      }
    },
    remove(key: string) {
      here.delete(key);
      try {
        storage().removeItem(key);
      } catch {
        // Nothing was kept.
      }
    },
  };
}

/** Kept on this device. */
export const onDevice = remembered(() => localStorage);
/** Kept while this tab (or the app) is open, reloads included. */
export const inTab = remembered(() => sessionStorage);
