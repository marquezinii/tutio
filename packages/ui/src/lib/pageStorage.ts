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
    /** False when it is only kept while the page lives. */
    set(key: string, value: string): boolean {
      try {
        storage().setItem(key, value);
        here.delete(key);
        return true;
      } catch {
        here.set(key, value);
        return false;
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
    keys(): string[] {
      const kept = [...here.keys()];
      try {
        const store = storage();
        for (let i = 0; i < store.length; i++) kept.push(store.key(i) ?? "");
      } catch {
        // Only the page's own.
      }
      return kept;
    },
  };
}

/** Kept on this device. */
export const onDevice = remembered(() => localStorage);
/** Kept while this tab (or the app) is open, reloads included. */
export const inTab = remembered(() => sessionStorage);

/** A normal sign-out or a fresh web database leaves no previous viewer's searches, Discover or
 * Tonight choices on this device, nor which titles were opened (`titleIds.ts`). Keys from before they were kept per viewer count too; other apps on
 * the origin are left alone. */
export function forgetViewerStorage() {
  for (const kept of [onDevice, inTab]) {
    for (const key of kept.keys()) {
      if (key === "tutio.discover" || key === "tutio.titleIds" || ["recentSearches", "discover", "tonight"].some((k) => key.startsWith(`tutio.${k}.`))) kept.remove(key);
    }
  }
}
