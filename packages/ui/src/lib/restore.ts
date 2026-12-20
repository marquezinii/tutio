import { api } from "./api";
import { t, tn } from "./i18n/index.svelte";
import { loadProfiles } from "./session.svelte";

/**
 * Restores a backup file the person picked (Settings › Data, the first-launch guide) and says
 * what came back. Restoring adds to what is there, never deletes (R-SET-3). Throws on failure.
 */
export async function restoreBackup(file: File): Promise<string> {
  const r = await api.importBackup(await file.text());
  await loadProfiles();
  return t("settings.backupRestored", { profiles: tn("count.profiles", r.profiles.length), addons: tn("count.addons", r.addonsAdded) });
}
