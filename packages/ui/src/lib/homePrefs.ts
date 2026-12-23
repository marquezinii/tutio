// Which catalogs the home screen leaves out (Settings › Home screen). Saved as the `home`
// setting, shared by every profile on this device (it doesn't sync), so a save made on defaults
// would hide-list nothing for all of them.
import { api } from "./api";
import { inOrder, settledStore } from "./prefs";
import type { HomePrefs } from "./types";

const run = inOrder();
const store = settledStore<HomePrefs>(api.homePrefs, async (p) => {
  await api.saveHomePrefs(p);
});

/** The hidden rows' keys (`transportUrl|type|id`); unreadable saved rows count as none. */
export async function loadHiddenRows(): Promise<string[]> {
  try {
    return (await store.load()).hidden ?? [];
  } catch (e) {
    if (store.settled) return [];
    throw e;
  }
}

/**
 * Shows or hides one row and saves. The saved copy is read again first, so the change lands
 * on what is saved now (another device may have changed it) and not on what the page showed;
 * null (nothing saved) when it can't be read.
 */
export function toggleHomeRow(key: string): Promise<string[] | null> {
  return run(() => toggle(key));
}

async function toggle(key: string) {
  const saved = await store.load().catch((): HomePrefs | null => (store.settled ? {} : null));
  if (!saved) return null;
  const hidden = saved.hidden ?? [];
  const next = hidden.includes(key) ? hidden.filter((h) => h !== key) : [...hidden, key];
  return (await store.save({ ...saved, hidden: next })) ? next : null;
}
