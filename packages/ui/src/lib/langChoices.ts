// The languages Settings offers for audio and for subtitles. A choice is saved as the list of
// codes a track may carry for it (add-ons and files spell languages in several ways), with
// English always there as the fallback.

/** Each choice: the codes it stands for, and its name in its own language. */
export const LANG_CHOICES: [codes: string, name: string][] = [
  ["pt-BR,pob,pt,por", "Português (Brasil)"],
  ["pt-PT,pt,por", "Português (Portugal)"],
  ["en,eng", "English"],
  ["es,spa,es-419", "Español"],
  ["fr,fre,fra", "Français"],
  ["de,ger,deu", "Deutsch"],
  ["it,ita", "Italiano"],
  ["ja,jpn", "日本語"],
  ["ko,kor", "한국어"],
  ["zh,chi,zho", "中文"],
];

/** A choice as it is saved: its codes, then English. */
export const withFallback = (codes: string) => (codes.includes("en,eng") ? codes : `${codes},en,eng`);

// Older copies saved Brazilian Portuguese as "pt-BR,pt,por,pob": still the same choice.
const normLang = (saved: string) => saved.replace("pt-BR,pt,por,pob", "pt-BR,pob,pt,por");

// A value saved without the fallback (an older copy, an edited backup) is still its choice.
const choiceOf = (saved: string) => LANG_CHOICES.find(([codes]) => withFallback(codes) === withFallback(normLang(saved)))?.[0];

/**
 * The choice a saved value selects in the list: its codes, "" for none saved (the app's
 * language), or the value itself when it is none of the choices, so the list can show it as
 * it is.
 */
export const langValue = (saved: string | undefined) => (saved ? (choiceOf(saved) ?? saved) : "");

/** Whether a saved value is one of the choices (or none saved). */
export const isKnownLang = (saved: string | undefined) => !saved || choiceOf(saved) !== undefined;
