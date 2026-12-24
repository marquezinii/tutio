import { api } from "./api";
import { LOCALES, locale, setLocale, systemLocale, type Locale } from "./i18n/index.svelte";
import { switchLanguage } from "./language";
import { inOrder } from "./prefs";

// One at a time: a language read while another is being chosen would put the old one back.
const run = inOrder();

/** A saved language this version has: a newer one may have saved one it doesn't know. */
const known = (code: string | null): Locale | null => LOCALES.find((l) => l.code === code)?.code ?? null;

/** The language of whoever is using Tutio (R-SET-6), else what this device opened in. */
const saved = async () => known(await api.language()) ?? known(await api.setting("language"));

/**
 * Puts Tutio in the language of whoever is using it: they switched profile, or it changed on
 * another device or in a backup. One that can't be read or loaded now is there at the next start.
 */
export const showSavedLanguage = () =>
  run(async () => {
    const code = await saved();
    if (code && code !== locale()) await setLocale(code);
  }).catch(() => {});

/** The person picks another language: false when it couldn't be shown or saved. */
export const chooseLanguage = (code: Locale) => run(() => switchLanguage(code, locale(), setLocale, api.setLanguage));

/**
 * The language at the start (R-SET-1). Whoever chose one has it. Everybody else has the device's,
 * which follows the system's at every start (English when Tutio doesn't speak it). Whether this
 * was the first launch.
 */
export const startLanguage = () =>
  run(async () => {
    const system = systemLocale();
    try {
      const first = !(await saved());
      // A kids profile may not change the device's (R-PROF-10): what is saved stays then.
      await followSystem(system).catch(() => {});
      await setLocale((await saved()) ?? system);
      return first;
    } catch {
      await setLocale(system).catch(() => {});
      return false;
    }
  });

/**
 * Keeps the device's language on the system's while Tutio is the one that set it: nothing saved
 * yet, or still what the system said last time (`language.system`). A different one was put there
 * by somebody (an older version's Settings, or whoever signed out) and stays.
 */
async function followSystem(system: Locale) {
  const [device, followed] = await Promise.all([api.setting("language"), api.setting("language.system")]);
  if (device && device !== followed && device !== system) return;
  if (device !== system) await api.setSetting("language", system);
  if (followed !== system) await api.setSetting("language.system", system);
}
