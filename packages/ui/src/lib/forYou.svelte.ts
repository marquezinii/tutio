// The "For you" page's state (R-DESC-5 to R-DESC-9): what it shows while the backend looks for
// titles, what a "not interested" does at once, and the words of each reason. The rules
// (taste, ranking, what is true) are the core's (`taste`, `for_you.rs`).
import { genreLabel } from "./genres";
import { locale, t, tn, type Locale } from "./i18n/index.svelte";
import type { ForYou, Match, MetaPreview, Reason, SuggestionRow, TasteMark } from "./types";

export interface ForYouBackend {
  forYou: (refresh: boolean) => Promise<ForYou>;
  mark: (m: MetaPreview, opinion: TasteMark["opinion"]) => Promise<unknown>;
  unmark: (metaId: string) => Promise<unknown>;
}

/** How long a new favourite may hold the page back while titles like it are looked for; past
 * it, what was gathered before shows. */
export const FRESH_WAIT_MS = 2500;

/** The last page shown, per profile: coming back from a title paints it at once, in place. */
const shown = new Map<number, ForYou>();
/** Searches still out, per profile: leaving and coming back doesn't start another. */
const looking = new Map<number, Promise<ForYou>>();

/** For tests, and when the add-ons change: nothing remembered is good any more. */
export function forgetForYou() {
  shown.clear();
  looking.clear();
}

const hasTitles = (p: ForYou) => p.best.length > 0 || p.rows.length > 0;

/**
 * One visit to the page, for the profile that was active when it opened. A profile switch or
 * leaving ends it (`close`): an answer that comes later is dropped.
 */
export class ForYouVisit {
  page = $state.raw<ForYou | null>(null);
  /** Nobody could even read what this device keeps. */
  failed = $state(false);
  /** Asking add-ons and TMDB with nothing to show meanwhile. */
  searching = $state(false);
  /** Titles refused on this visit: gone at once, back on undo. */
  #gone = $state.raw<ReadonlySet<string>>(new Set());
  #turn = 0;

  constructor(
    private backend: ForYouBackend,
    private profile: number,
    private waitMs = FRESH_WAIT_MS,
  ) {
    this.page = shown.get(profile) ?? null;
  }

  /** The best match on show: the first one still wanted. With all of them refused, the rows
   * give the next, by their own reason: never a page without its opening while titles are left. */
  readonly best = $derived.by((): Match | null => {
    const wanted = (m: MetaPreview) => !this.#gone.has(m.id);
    const best = this.page?.best.find((b) => wanted(b.meta));
    if (best) return best;
    for (const { items, reason, shares } of this.page?.rows ?? []) {
      const left = items.filter(wanted);
      if (left.length) return { meta: left.find((m) => m.background) ?? left[0], reason, shares };
    }
    return null;
  });

  /** The rows without what was refused and without the best match, each title once. */
  readonly rows = $derived.by((): SuggestionRow[] => {
    const best = this.best?.meta.id;
    return (this.page?.rows ?? [])
      .map((r) => ({ ...r, items: r.items.filter((m) => m.id !== best && !this.#gone.has(m.id)) }))
      .filter((r) => r.items.length > 0);
  });

  /** Opens the page, or reads it again (the history, the add-ons or the picks changed). */
  async open(): Promise<void> {
    const turn = ++this.#turn;
    const late = () => turn !== this.#turn;
    this.failed = false;
    try {
      const kept = await this.backend.forYou(false);
      if (late()) return;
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
    let out = looking.get(this.profile);
    if (!out) {
      const mine = this.backend.forYou(true).finally(() => {
        if (looking.get(this.profile) === mine) looking.delete(this.profile);
      });
      // Whoever waits hears of the failure; nobody waiting is no error either.
      mine.catch(() => {});
      out = mine;
      looking.set(this.profile, out);
    }
    return out;
  }

  #show(page: ForYou) {
    this.page = page;
    shown.set(this.profile, page);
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
    shown.delete(this.profile);
  }

  async undo(metaId: string): Promise<void> {
    await this.backend.unmark(metaId);
    this.#back(metaId);
  }

  #back(metaId: string) {
    this.#gone = new Set([...this.#gone].filter((id) => id !== metaId));
  }
}

/** The answer if it comes within `ms`, else `null` (it goes on by itself). */
function soon<T>(answer: Promise<T>, ms: number): Promise<T | null> {
  let timer: ReturnType<typeof setTimeout>;
  const late = new Promise<null>((r) => (timer = setTimeout(() => r(null), ms)));
  return Promise.race([answer.catch(() => null), late]).finally(() => clearTimeout(timer));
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
  }
}
