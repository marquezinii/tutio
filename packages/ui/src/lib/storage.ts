// Browser storage is optional. Even accessing the property can throw in a restricted WebView.
// These are conveniences only: the UI keeps working with the current page's values.
type Area = "localStorage" | "sessionStorage";

export function readStorage(area: Area, key: string): string | null {
  try {
    return globalThis[area].getItem(key);
  } catch {
    return null;
  }
}

export function writeStorage(area: Area, key: string, value: string | null): boolean {
  try {
    if (value === null) globalThis[area].removeItem(key);
    else globalThis[area].setItem(key, value);
    return true;
  } catch {
    return false;
  }
}

/** A normal sign-out or a fresh web database leaves no previous viewer's searches or add-on
 * choices on this device. Include legacy keys, but leave other apps on the origin alone. */
export function forgetViewerStorage() {
  for (const area of ["localStorage", "sessionStorage"] as const) {
    try {
      const store = globalThis[area];
      for (let i = store.length - 1; i >= 0; --i) {
        const key = store.key(i);
        if (key && (key.startsWith("tutio.recentSearches.") || key === "tutio.discover" || key.startsWith("tutio.discover."))) {
          writeStorage(area, key, null);
        }
      }
    } catch {
      // Storage itself can be unavailable. New viewers still have separate keys.
    }
  }
}
