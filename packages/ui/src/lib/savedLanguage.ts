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
 * The language at the start. The first launch follows the system's (English when unsupported) and
 * the device remembers it, for whoever hasn't chosen one. Whether this was that first launch.
 */
export const startLanguage = () =>
  run(async () => {
    try {
      const code = await saved();
      await setLocale(code ?? systemLocale());
      if (!code) await api.setSetting("language", locale());
      return !code;
    } catch {
      await setLocale(systemLocale()).catch(() => {});
      return false;
    }
  });
