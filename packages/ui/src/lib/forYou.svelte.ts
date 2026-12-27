// The "For you" page's state (R-DESC-5, R-DESC-7 to R-DESC-10, R-DESC-15): what it shows while the backend looks for
// titles, what a "not interested" does at once, and the words of each reason. The rules
// (taste, ranking, what is true) are the core's (`taste`, `for_you.rs`).
import { perCache } from "./cache";
import { genreLabel } from "./genres";
import { locale, t, tn, type Locale } from "./i18n/index.svelte";
import { runtimeText } from "./playback.svelte";
import { anyTitle, matches, ratingOf, type Filters } from "./refine";
import { soon } from "./soon";
import type { ForYou, Match, MetaPreview, Reason, SuggestionRow, TasteMark } from "./types";

export interface ForYouBackend {
  forYou: (refresh: boolean) => Promise<ForYou>;
  mark: (m: MetaPreview, opinion: TasteMark["opinion"]) => Promise<unknown>;
  unmark: (metaId: string) => Promise<unknown>;
}

/** How long a new favourite may hold the page back while titles like it are looked for; past
 * it, what was gathered before shows. */
const FRESH_WAIT_MS = 2500;

/** The last page shown, per profile and whether it was filtered for a kids one, as the answer
 * itself says: right after a sync the backend knows of the kids mark before the interface.
 * Coming back from a title paints it at once, in place, with the filters it had. */
const pages = perCache(() => ({
  shown: new Map<string, ForYou>(),
  filters: new Map<string, Filters>(),
  looking: new Map<string, Promise<ForYou>>(),
}));

/** For tests, and when the add-ons change: nothing remembered is good any more. */
export function forgetForYou() {
  pages().shown.clear();
  pages().looking.clear();
}

/** What the page has to show. */
type View =
  /** Nothing yet: it is being looked for. */
  | "looking"
  /** A kids profile that can be shown nothing: said why, and nothing else, not even its picks. */
  | "blocked"
  /** Too little to go by: pick a few titles. */
  | "pick"
  /** The picks and refusals, to change them. */
  | "adjust"
  | "page"
  | "noAddons"
  /** Nobody answered, and nothing was kept. */
  | "unreachable"
  /** Everything that fits was seen, saved or refused. */
  | "nothing";

const keyOf = (profile: number, kids: boolean) => `${profile}${kids ? "|kids" : ""}`;
const hasTitles = (p: ForYou) => p.best.length > 0 || p.rows.length > 0;

/**
 * One visit to the page, for the profile that was active when it opened. A profile switch, its
 * kids mark going on or off, or leaving ends it (`close`): an answer that comes later is dropped.
 */
export class ForYouVisit {
  page = $state.raw<ForYou | null>(null);
  /** What this device answered last, while `page` may still wait for titles. */
  #kept = $state.raw<ForYou | null>(null);
  /** Nobody could even read what this device keeps. */
  failed = $state(false);
  /** Asking add-ons and TMDB with nothing to show meanwhile. */
  searching = $state(false);
  /** Titles refused on this visit: gone at once, back on undo. */
  #gone = $state.raw<ReadonlySet<string>>(new Set());
  #filters = $state.raw<Filters>(anyTitle);
  #turn = 0;
  readonly #who: string;
  readonly #pages = pages();

  constructor(
    private backend: ForYouBackend,
    private profile: number,
    kids: boolean,
    /** Gone back to: with the filters it was left with. */
    back = false,
    private waitMs = FRESH_WAIT_MS,
  ) {
    this.#who = keyOf(profile, kids);
    this.page = this.#kept = this.#pages.shown.get(this.#who) ?? null;
    if (!back) this.#pages.filters.delete(this.#who);
    this.#filters = this.#pages.filters.get(this.#who) ?? anyTitle;
  }

  get filters(): Filters {
    return this.#filters;
  }
  set filters(filters: Filters) {
    this.#filters = filters;
    this.#pages.filters.set(this.#who, filters);
  }

  /** What to show; `adjusting`: the person asked to change the picks and refusals. */
  view(adjusting: boolean): View {
    if (this.failed) return "unreachable";
    const now = adjusting ? this.#kept : this.page;
    if (!now) return "looking";
    if (now.blocked) return "blocked";
    if (now.knows === "cold") return now.noCatalogs ? "noAddons" : "pick";
    if (adjusting) return "adjust";
    if (this.best) return "page";
    if (now.noCatalogs) return "noAddons";
    return now.offline ? "unreachable" : "nothing";
  }

  /** Why a kids profile can be shown nothing (`view`: "blocked"). */
  get blocked(): ForYou["blocked"] {
    return (this.page ?? this.#kept)?.blocked ?? null;
  }

  /** The first title still wanted, whatever the filters say: there is a page to show. */
  readonly best = $derived(this.#first(anyTitle));
  /** The best match on show, the first one the filters let through. With all of them refused, the
   * rows give the next, by their own reason: never a page without its opening while titles are left. */
  readonly highlight = $derived(this.#first(this.#filters));

  #first(filters: Filters): Match | null {
    const wanted = (m: MetaPreview) => !this.#gone.has(m.id) && matches(m, filters);
    const best = this.page?.best.find((b) => wanted(b.meta));
    if (best) return best;
    for (const { items, reason, shares } of this.page?.rows ?? []) {
      const left = items.filter(wanted);
      if (left.length) return { meta: left.find((m) => m.background) ?? left[0], reason, shares };
    }
    return null;
  }

  /** The rows without what was refused and without the best match, each title once. */
  readonly rows = $derived.by((): SuggestionRow[] => {
    const best = this.highlight?.meta.id;
    return (this.page?.rows ?? [])
      .map((r) => ({ ...r, items: r.items.filter((m) => m.id !== best && !this.#gone.has(m.id) && matches(m, this.#filters)) }))
      .filter((r) => r.items.length > 0);
  });

  /** How many titles only the rating leaves out, for having none: TMDB's suggestions come without
   * IMDb's, which says nothing about them. */
  readonly unrated = $derived.by(() => {
    if (!this.#filters.rating) return 0;
    const others = { ...this.#filters, rating: 0 };
    const all = [...(this.page?.best.map((b) => b.meta) ?? []), ...(this.page?.rows.flatMap((r) => r.items) ?? [])];
    return new Set(all.filter((m) => !this.#gone.has(m.id) && ratingOf(m) === null && matches(m, others)).map((m) => m.id)).size;
  });

  /** Opens the page, or reads it again (the history, the add-ons or the picks changed). */
  async open(): Promise<void> {
    const turn = ++this.#turn;
    const late = () => turn !== this.#turn;
    this.failed = false;
    try {
      const kept = await this.backend.forYou(false);
      if (late()) return;
      this.#kept = kept;
      if (!kept.stale || kept.blocked) return this.#show(kept);
      if (hasTitles(kept)) {
        const fresh = this.#look();
        // A day old: as good as it was, and the new titles are for the next visit.
        const now = kept.stale === "age" ? null : await soon(fresh, this.waitMs);
        if (!late()) this.#show(now ?? kept);
        return;
      }
      // Nothing to show yet: the page says it is looking.
      this.page = null;
      this.searching = true;
      const found = await this.#look().catch(() => null);
      if (!late()) this.#show(found ?? { ...kept, offline: true });
    } catch {
      if (!late() && !this.page) this.failed = true;
    } finally {
      if (!late()) this.searching = false;
    }
  }

  /** After the picks changed: the page anew, by what the backend knows now. */
  again(): Promise<void> {
    this.page = null;
    this.#gone = new Set();
    return this.open();
  }

  /** Looks for new titles now (Try again). */
  async search(): Promise<void> {
    const turn = ++this.#turn;
    this.failed = false;
    this.searching = true;
    this.page = null;
    const found = await this.#look().catch(() => null);
    if (turn !== this.#turn) return;
    this.searching = false;
    if (found) this.#show(found);
    else this.failed = true;
  }

  close() {
    ++this.#turn;
  }

  #look(): Promise<ForYou> {
    const { looking } = this.#pages;
    let out = looking.get(this.#who);
    if (!out) {
      const mine = this.backend.forYou(true).finally(() => {
        if (looking.get(this.#who) === mine) looking.delete(this.#who);
      });
      // Whoever waits hears of the failure; nobody waiting is no error either.
      mine.catch(() => {});
      out = mine;
      looking.set(this.#who, out);
    }
    return out;
  }

  #show(page: ForYou) {
    this.page = this.#kept = page;
    this.#pages.shown.set(keyOf(this.profile, page.kids), page);
  }

  /** "Not interested": off the page at once, and back if it couldn't be saved. */
  async refuse(m: MetaPreview): Promise<void> {
    this.#gone = new Set([...this.#gone, m.id]);
    try {
      await this.backend.mark(m, "notInterested");
    } catch (e) {
      this.#back(m.id);
      throw e;
    }
    this.#pages.shown.delete(this.#who);
  }

  async undo(metaId: string): Promise<void> {
    await this.backend.unmark(metaId);
    this.#back(metaId);
  }

  #back(metaId: string) {
    this.#gone = new Set([...this.#gone].filter((id) => id !== metaId));
  }
}

/** A genre in the middle of a sentence: "Filmes de terror", "Películas de guerra". */
function genreInText(genre: string, lang: Locale): string {
  if (lang === "es" && genre === "War") return "guerra";
  const label = genreLabel(genre, lang);
  // English, French and German start the sentence with it (or always write it capitalised).
  return lang === "pt-BR" || lang === "es" ? label.charAt(0).toLowerCase() + label.slice(1) : label;
}

function languageName(code: string, lang: Locale): string {
  try {
    return new Intl.DisplayNames([lang], { type: "language" }).of(code) ?? code;
  } catch {
    return code;
  }
}

/** A length in minutes: "45 min", "1h 30m". */
export const lengthText = (minutes: number) =>
  minutes < 60
    ? new Intl.NumberFormat(locale(), { style: "unit", unit: "minute", unitDisplay: "short" }).format(minutes)
    : runtimeText(`${minutes} min`);

/** How long ago something was saved, by days, months or years: "yesterday", "3 weeks ago". */
function longAgo(seconds: number, lang: Locale): string {
  const days = Math.max(0, Math.floor((Date.now() / 1000 - seconds) / 86_400));
  // Only days have words that fit in the sentence ("Salvo mês passado" doesn't).
  const ago = (n: number, unit: "day" | "week" | "month" | "year") =>
    new Intl.RelativeTimeFormat(lang, { numeric: unit === "day" ? "auto" : "always" }).format(-Math.floor(n), unit);
  if (days < 14) return ago(days, "day");
  if (days < 61) return ago(days / 7, "week");
  return days < 730 ? ago(days / 30.44, "month") : ago(days / 365, "year");
}

/** A title of the profile, by the name the app shows it with. */
export type NameOf = (title: { id: string; type: string; name: string }) => string;

/** The sentence of a reason, and the small text beside it (what the titles share, or where the
 * person was seen). */
export function reasonText(reason: Reason, shares: string[], nameOf: NameOf): { text: string; note: string } {
  const lang = locale();
  const list = (names: string[]) => new Intl.ListFormat(lang, { type: "conjunction" }).format(names);
  switch (reason.why) {
    case "title": {
      const title = nameOf(reason);
      const text =
        reason.how === "episodes"
          ? tn("forYou.why.episodes", reason.episodes, { title })
          : t(`forYou.why.${reason.how}`, { title });
      return { text, note: shares.map((g) => genreLabel(g, lang)).join(", ") };
    }
    case "person":
      return {
        text: t(reason.directs ? "forYou.why.directed" : "forYou.why.with", { name: reason.name }),
        note: t("forYou.why.asIn", { titles: list(reason.titles.map(nameOf)) }),
      };
    case "genre": {
      const kind = reason.type === "movie" ? "movies" : "series";
      const how = reason.finished ? "finish" : "watch";
      const genre = genreInText(reason.genre, lang);
      const text = reason.decade
        ? t(`forYou.why.${kind}From.${how}`, { genre, decade: reason.decade })
        : t(`forYou.why.${kind}.${how}`, { genre });
      return { text, note: "" };
    }
    case "origin":
      return { text: t("forYou.why.origin", { language: languageName(reason.language, lang), n: reason.count }), note: "" };
    case "popular":
      return { text: t("forYou.why.popular"), note: t("forYou.popularNote") };
    case "unfinished":
      return { text: t("forYou.why.unfinished", { time: lengthText(reason.minutes) }), note: "" };
    case "next":
      return { text: t("resume.upNext"), note: "" };
    case "saved": {
      const text = reason.at ? t("forYou.why.saved", { when: longAgo(reason.at, lang) }) : t("forYou.why.savedOnce");
      // "vor 3 Wochen gespeichert" starts the sentence in German.
      return { text: text.charAt(0).toLocaleUpperCase(lang) + text.slice(1), note: "" };
    }
    case "unlike": {
      const either = new Intl.ListFormat(lang, { type: "disjunction" }).format(reason.titles.map(nameOf));
      return { text: t("forYou.why.unlike", { titles: either }), note: t("forYou.why.unlikeNote") };
    }
  }
}
