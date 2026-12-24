import { api } from "./api";
import { t, tn } from "./i18n/index.svelte";
import { loadPlayerPrefs } from "./playerPrefs.svelte";
import { showSavedLanguage } from "./savedLanguage";
import { loadProfiles } from "./session.svelte";
import { loadUi } from "./ui.svelte";

/**
 * Restores a backup file the person picked (Settings › Data, the first-launch guide) and says
 * what came back; `complete` is false when something didn't, and the text then names it.
 * Restoring adds to what is there, never deletes (R-SET-3). Throws on failure.
 */
export async function restoreBackup(file: File): Promise<{ text: string; complete: boolean }> {
  const r = await api.importBackup(await file.text());
  // The settings came too: on screen now, or the next change would save the old ones over them.
  await Promise.all([loadUi(), loadPlayerPrefs(), showSavedLanguage()]);
  await loadProfiles();
  const text = t("settings.backupRestored", { profiles: tn("count.profiles", r.profiles.length), addons: tn("count.addons", r.addonsAdded) });
  const missing: string[] = [];
  if (r.addonsFailed.length) missing.push(tn("import.addonsFailed", r.addonsFailed.length, { list: r.addonsFailed.join(", ") }));
  const lists = r.profiles.reduce((n, p) => n + p.listsLeftOut, 0);
  if (lists) missing.push(tn("settings.listsLeftOut", lists));
  return missing.length ? { text: `${text}. ${missing.join(" ")}`, complete: false } : { text, complete: true };
}
