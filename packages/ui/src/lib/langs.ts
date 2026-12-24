/** Track languages from files and add-ons come as "eng", "pob", "pt-BR"…: show them by name. */
const ALIASES: Record<string, string> = {
  eng: "en", por: "pt", pob: "pt-BR", pb: "pt-BR", spa: "es", spl: "es-419", spn: "es-419",
  fre: "fr", fra: "fr", ger: "de", deu: "de", ita: "it", jpn: "ja", kor: "ko", chi: "zh",
  zho: "zh", rus: "ru", dut: "nl", nld: "nl", pol: "pl", tur: "tr", ara: "ar", ind: "id",
  hin: "hi", swe: "sv", nor: "no", dan: "da", fin: "fi", gre: "el", ell: "el", heb: "he",
  hun: "hu", cze: "cs", ces: "cs", rum: "ro", ron: "ro", tha: "th", vie: "vi", ukr: "uk",
};

/** "und" (undetermined) and friends name no language. */
const NAMELESS = ["und", "unk", "mul", "zxx", "root"];

/** The language under a code, whatever its spelling or region: "por", "pob" and "pt-BR" are all
 * "pt". Null when the code names none. */
export function baseLang(code: string | undefined | null): string | null {
  const raw = (code ?? "").trim().toLowerCase().replaceAll("_", "-");
  if (!raw || NAMELESS.includes(raw)) return null;
  const first = raw.split("-")[0];
  return (ALIASES[first] ?? first).split("-")[0];
}

export function languageName(code: string | undefined | null, locale: string): string | null {
  if (!code) return null;
  const raw = code.trim();
  // Let the title or "Track N" speak.
  if (!raw || NAMELESS.includes(raw.toLowerCase())) return null;
  // "ms-ind", "zh-yue": a macrolanguage and the language itself, as Android's player writes
  // some of them. Intl refuses that form, so name the language (the second part).
  const extlang = /^[a-z]{2,3}-([a-z]{3})$/i.exec(raw)?.[1];
  const key = (extlang ?? raw).toLowerCase();
  const tag = ALIASES[key] ?? extlang ?? raw;
  try {
    const name = new Intl.DisplayNames([locale], { type: "language" }).of(tag);
    if (name && name.toLowerCase() !== tag.toLowerCase()) return name.charAt(0).toLocaleUpperCase(locale) + name.slice(1);
  } catch {
    // Not a language tag ("und", free text): fall through.
  }
  return raw;
}

/** "English", "English · SDH", "Português (Brasil) · OpenSubtitles". */
export function trackLabel(track: { title?: string | null; lang?: string | null }, locale: string, fallback: string): string {
  const name = languageName(track.lang, locale);
  // A blank title says nothing: "" would otherwise win over the fallback below.
  const title = track.title?.trim() || undefined;
  if (name && title && title.toLowerCase() !== (track.lang ?? "").toLowerCase() && title !== name) return `${name} · ${title}`;
  return name ?? title ?? fallback;
}
