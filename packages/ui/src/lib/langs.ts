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

/** The code as Intl takes it. */
function tagOf(raw: string): string {
  // "ms-ind", "zh-yue": a macrolanguage and the language itself, as Android's player writes
  // some of them. Intl refuses that form, so name the language (the second part).
  const extlang = /^[a-z]{2,3}-([a-z]{3})$/i.exec(raw)?.[1];
  return ALIASES[(extlang ?? raw).toLowerCase()] ?? extlang ?? raw;
}

export function languageName(code: string | undefined | null, locale: string): string | null {
  if (!code) return null;
  const raw = code.trim();
  // Let the title or "Track N" speak.
  if (!raw || NAMELESS.includes(raw.toLowerCase())) return null;
  const tag = tagOf(raw);
  try {
    const name = new Intl.DisplayNames([locale], { type: "language" }).of(tag);
    if (name && name.toLowerCase() !== tag.toLowerCase()) return name.charAt(0).toLocaleUpperCase(locale) + name.slice(1);
  } catch {
    // Not a language tag ("und", free text): fall through.
  }
  return raw;
}

const plain = (text: string) => text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();

/** What a title may call the track's language, longest first: its name in the app's language, in
 * English and in itself ("Brazilian Portuguese", "Portuguese (Brazil)", "português (Brasil)"). */
const namesIn = new Map<string, string[]>();
function namesOf(code: string, locale: string): string[] {
  const key = `${code}|${locale}`;
  const known = namesIn.get(key);
  if (known) return known;
  const tag = tagOf(code);
  const names = new Set<string>();
  for (const language of [locale, "en", tag])
    for (const languageDisplay of ["dialect", "standard"] as const) {
      try {
        names.add(plain(new Intl.DisplayNames([language], { type: "language", languageDisplay }).of(tag) ?? ""));
      } catch {
        // Not a language tag.
      }
    }
  // An unknown code comes back as its own name.
  for (const none of ["", plain(tag)]) names.delete(none);
  const list = [...names].sort((a, b) => b.length - a.length);
  namesIn.set(key, list);
  return list;
}

/** What a title says besides the language's name at its start: "5.1" of "English 5.1". */
function besides(title: string, names: string[]): string {
  for (const name of names) {
    if (!plain(title).startsWith(name)) continue;
    let end = 1;
    while (plain(title.slice(0, end)).length < name.length) end++;
    const rest = title.slice(end);
    // "Englishman's commentary" is no "English".
    if (/^[\p{L}\p{N}]/u.test(rest)) continue;
    return rest.replace(/^[\s\p{M}:·|,–—-]+/u, "").replace(/^[([]([^()[\]]+)[)\]]$/, "$1").trim();
  }
  return title;
}

/** The same words more than once say which is which: "English", "English (2)", "English (3)". */
export function numbered(labels: string[]): string[] {
  const met = new Map<string, number>();
  return labels.map((label) => {
    const n = (met.get(label) ?? 0) + 1;
    met.set(label, n);
    return n > 1 ? `${label} (${n})` : label;
  });
}

/** "English", "English · SDH", "Português (Brasil) · OpenSubtitles". */
export function trackLabel(track: { title?: string | null; lang?: string | null }, locale: string, fallback: string): string {
  const name = languageName(track.lang, locale);
  // A blank title says nothing: "" would otherwise win over the fallback below.
  const title = track.title?.trim() || undefined;
  if (!name || !title) return name ?? title ?? fallback;
  const code = (track.lang ?? "").trim();
  const more = plain(title) === plain(code) ? "" : besides(title, namesOf(code, locale));
  return more ? `${name} · ${more}` : name;
}
