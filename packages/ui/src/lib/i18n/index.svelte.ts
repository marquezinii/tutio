// Tiny reactive i18n: English is bundled as the fallback, the other languages load on
// demand so only the one in use takes memory. First launch follows the system language.
import { en, type MessageKey, type Messages } from "./en";

export type Locale = "en" | "pt-BR" | "es" | "fr" | "de";

export const LOCALES: { code: Locale; label: string }[] = [
  { code: "en", label: "English" },
  { code: "pt-BR", label: "Português (Brasil)" },
  { code: "es", label: "Español" },
  { code: "fr", label: "Français" },
  { code: "de", label: "Deutsch" },
];

const loaders: Record<Exclude<Locale, "en">, () => Promise<{ default: Messages }>> = {
  "pt-BR": () => import("./pt-BR"),
  es: () => import("./es"),
  fr: () => import("./fr"),
  de: () => import("./de"),
};

const state = $state<{ locale: Locale; messages: Messages }>({ locale: "en", messages: {} });

/** Map a BCP 47 tag (from the OS) to a supported locale; English when nothing matches. */
export function matchLocale(tags: readonly string[]): Locale {
  for (const raw of tags) {
    const tag = raw.toLowerCase();
    if (tag.startsWith("pt")) return "pt-BR";
    if (tag.startsWith("es")) return "es";
    if (tag.startsWith("fr")) return "fr";
    if (tag.startsWith("de")) return "de";
    if (tag.startsWith("en")) return "en";
  }
  return "en";
}

export function systemLocale(): Locale {
  if (typeof navigator === "undefined") return "en";
  return matchLocale(navigator.languages?.length ? navigator.languages : [navigator.language]);
}

export async function setLocale(locale: Locale) {
  const messages = locale === "en" ? {} : (await loaders[locale]()).default;
  state.messages = messages;
  state.locale = locale;
  if (typeof document !== "undefined") document.documentElement.lang = locale;
}

export function locale(): Locale {
  return state.locale;
}

/** Translate `key`, filling `{name}` placeholders. Reactive inside components. */
export function t(key: MessageKey, vars?: Record<string, string | number>): string {
  let text: string = state.messages[key] ?? en[key] ?? key;
  if (vars) {
    // A function replacement: names and queries ("R$ 10", "AC$$DC") are filled in as typed,
    // never read as `$&`-style patterns.
    for (const [k, v] of Object.entries(vars)) text = text.replaceAll(`{${k}}`, () => String(v));
  }
  return text;
}

/** Base keys that have `.one` and `.other` forms. */
type PluralKey = { [K in MessageKey]: K extends `${infer B}.one` ? B : never }[MessageKey];

/**
 * A text with a count, in the form the current language uses for it (`key.one`, `key.other`;
 * French and Portuguese say 0 in the singular). `{n}` is the count.
 */
export function tn(key: PluralKey, count: number, vars: Record<string, string | number> = {}): string {
  const form = new Intl.PluralRules(state.locale).select(count);
  const exact = `${key}.${form}` as MessageKey;
  return t(exact in en ? exact : (`${key}.other` as MessageKey), { n: count, ...vars });
}

/** Turn a backend error into a sentence in the current language when it carries a known code. */
export function errorText(e: unknown): string {
  const raw = String(e);
  const code = raw.match(/\b([a-z]+(?:_[a-z]+)+)\b/)?.[1];
  const key = code ? (`err.${code}` as MessageKey) : null;
  return key && key in en ? t(key) : raw;
}

/** Like `errorText`, but an error with no known code reads as `fallback` instead of the
 * backend's own words (English, technical): the same failure says the same thing everywhere. */
export function errorTextOr(e: unknown, fallback: MessageKey): string {
  const text = errorText(e);
  return text === String(e) ? t(fallback) : text;
}

/**
 * How long ago `seconds` (Unix time) was, in the current language: "5 minutes ago",
 * "3 hours ago", "yesterday". Under a minute is "just now" (`sync.justNow`).
 */
export function timeAgo(seconds: number, now = Date.now() / 1000): string {
  const mins = Math.floor((now - seconds) / 60);
  if (mins < 1) return t("sync.justNow");
  const rtf = new Intl.RelativeTimeFormat(state.locale, { numeric: "auto" });
  if (mins < 60) return rtf.format(-mins, "minute");
  const hours = Math.floor(mins / 60);
  if (hours < 24) return rtf.format(-hours, "hour");
  return rtf.format(-Math.floor(hours / 24), "day");
}

/** A date with no time of its own (`2026-12-20`, or midnight UTC): its day is the same everywhere. */
export function isDayOnly(iso: string): boolean {
  return /T00:00(:00(\.0+)?)?(Z|[+-]00:?00)$/.test(iso) || /^\d{4}-\d{2}-\d{2}$/.test(iso);
}

/**
 * `Intl` date in the current language. Add-ons send release days as midnight UTC, which
 * west of Greenwich is still the evening before: those are shown as the day they name.
 * Empty for what isn't a date (add-ons also send "TBA").
 */
export function formatDate(iso: string, opts: Intl.DateTimeFormatOptions) {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return "";
  return date.toLocaleDateString(state.locale, isDayOnly(iso) ? { ...opts, timeZone: "UTC" } : opts);
}
