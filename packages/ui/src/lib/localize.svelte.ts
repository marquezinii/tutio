// Official titles, synopses, posters and logos in the app's language (TMDB, through the
// backend), laid over the add-on's data only when drawing. What is stored and synced (library,
// progress, seen marks) keeps the add-on's own names.
//
// Cards ask when they come into view, and from then on whenever the answer may be another (the
// language changed, a title that couldn't be asked may be asked again); asks are gathered every
// few milliseconds. Answers are kept per language (the backend keeps them up to a month).
import { untrack } from "svelte";
import { SvelteMap } from "svelte/reactivity";
import { api } from "./api";
import { locale } from "./i18n/index.svelte";
import type { Localized, LocalizeItem } from "./types";
import { ui } from "./ui.svelte";

/** A title as the cards know it. */
export interface Titled {
  type: string;
  id: string;
  moviedbId?: string | null;
}

/** Titles per backend call: as many as the backend asks TMDB about at once (`PARALLEL`,
 * crates/tutio-core/src/tmdb_service.rs; scripts/model.test.mjs checks it). A call is answered
 * when its last title is, and the calls share one line, first come, first served: with all of its
 * titles in line at once, the first cards get their answer in the first round. */
const BATCH = 6;
/** Calls out at once: one being answered, one in line right behind it, and one more for when a slow
 * title holds one up. The others wait here: hundreds of cards in the backend's line would go
 * before whatever a title page opened meanwhile asks TMDB. */
const CALLS = 3;
const MAX_TITLES = 2000;
/** How long a title that couldn't be asked (offline, TMDB resting) waits before it is asked again. */
export const RETRY_MS = 60_000;
const GATHER_MS = 24;

/** Each language and title has its own answer. A missing entry is still unknown. */
const known = new SvelteMap<string, Localized | null>();
let available = $state(false);
/** When a title whose answer couldn't be had (null from the backend, a failed call) may be asked again. */
const retryAt = new Map<string, number>();
const queue = new Map<string, { lang: string; item: LocalizeItem }>();
const pending = new Set<string>();
/** The calls to make next: the latest asked for first, being what is on screen now. */
type Call = { lang: string; titles: [string, LocalizeItem][] };
const line: Call[] = [];
let out = 0;
/** The titles asked for, the latest last: past MAX_TITLES the ones nobody asked for longest go. */
const used = new Set<string>();
let timer: ReturnType<typeof setTimeout> | undefined;
/** Moves on when titles in `retryAt` are due: whoever shows one asks from an effect. */
let round = $state(0);
let nextRound: ReturnType<typeof setTimeout> | undefined;

/** Asks the backend once whether this build can localize (it has a TMDB token). */
export async function loadLocalize() {
  available = await api.localizeAvailable().catch(() => false);
}

/** This build can show official titles and art in the app's language. */
export function canLocalize(): boolean {
  return available;
}

/** Titles are being localized: the build can, the setting is on, the language isn't English. */
function localizing(): boolean {
  return available && ui.localizedArt && !locale().toLowerCase().startsWith("en");
}

/** TMDB knows IMDb (`tt…`) and its own (`tmdb:…`) ids, for movies and series. */
function supported(t: Titled): boolean {
  if (t.type !== "movie" && t.type !== "series") return false;
  return !!t.moviedbId || /^tt\d+$/.test(t.id) || /^tmdb:\d+/.test(t.id);
}

// The add-on's TMDB id is part of the key: one add-on sending a wrong one can't relabel
// another add-on's card for the same IMDb id.
const keyOf = (t: Titled, lang: string) => JSON.stringify([lang, t.type, t.id, t.moviedbId ?? ""]);

/**
 * What to lay over a title: its localization, null when nothing changes (or localizing is off),
 * undefined while the answer is on its way (cards keep their art back meanwhile, briefly).
 */
export function localized(t: Titled): Localized | null | undefined {
  if (!localizing() || !supported(t)) return null;
  return known.get(keyOf(t, locale()));
}

/** Asks for these titles (the ones about to show). Repeated asks cost nothing; from an effect,
 * they are repeated when there is a reason to. */
export function request(...titles: Titled[]) {
  void round;
  if (!localizing()) return;
  const lang = locale();
  for (const t of titles) {
    if (!supported(t)) continue;
    const key = keyOf(t, lang);
    used.delete(key);
    used.add(key);
    if (queue.has(key) || pending.has(key)) continue;
    const due = retryAt.get(key);
    if (untrack(() => known.has(key)) && (due === undefined || due > Date.now())) continue;
    retryAt.delete(key);
    queue.set(key, { lang, item: { kind: t.type, id: t.id, tmdbId: t.moviedbId ?? null } });
  }
  if (queue.size && !timer) timer = setTimeout(flush, GATHER_MS);
}

function flush() {
  timer = undefined;
  const calls: Call[] = [];
  // A language change while gathering must not store Spanish names under Portuguese keys.
  for (const lang of new Set([...queue.values()].map((entry) => entry.lang))) {
    const titles = [...queue].filter(([, entry]) => entry.lang === lang);
    for (let i = 0; i < titles.length; i += BATCH) {
      calls.push({ lang, titles: titles.slice(i, i + BATCH).map(([key, entry]) => [key, entry.item]) });
    }
  }
  for (const key of queue.keys()) pending.add(key);
  queue.clear();
  line.unshift(...calls);
  callNext();
}

function callNext() {
  while (out < CALLS && line.length) ask(line.shift()!);
}

async function ask({ lang, titles: batch }: Call) {
  out++;
  try {
    const answers = await api.localize(
      batch.map(([, item]) => item),
      lang,
    );
    batch.forEach(([key], i) => {
      const a = answers[i];
      known.set(key, a && (a.name || a.description || a.poster || a.logo) ? a : null);
      // null: it couldn't be asked now (offline, TMDB resting), which isn't an answer.
      if (a == null) retryAt.set(key, Date.now() + RETRY_MS);
    });
  } catch {
    // Not now (offline, backend busy): the add-on's data meanwhile, and another ask later.
    for (const [key] of batch) {
      known.set(key, null);
      retryAt.set(key, Date.now() + RETRY_MS);
    }
  } finally {
    for (const [key] of batch) pending.delete(key);
    for (const oldest of used) {
      if (known.size <= MAX_TITLES) break;
      if (!known.delete(oldest)) continue;
      retryAt.delete(oldest);
      used.delete(oldest);
    }
    waitForRound();
    out--;
    callNext();
  }
}

/** The next round is a second after the first title due, so those that failed together go
 * together. A title nobody shows any more stays past its time, and nothing waits for it. */
function waitForRound() {
  if (nextRound) return;
  const now = Date.now();
  let due = Infinity;
  for (const at of retryAt.values()) if (at > now && at < due) due = at;
  if (due === Infinity) return;
  nextRound = setTimeout(() => {
    nextRound = undefined;
    round++;
    waitForRound();
  }, due - now + 1000);
}

// ---- when a card comes into view ---------------------------------------------------------------

const waiting = new WeakMap<Element, () => void>();
let observer: IntersectionObserver | null = null;

/** `use:onVisible={cb}`: `cb` is an effect that starts the first time the element is near the
 * screen, and lasts as long as the element. */
export function onVisible(node: Element, cb: () => void | (() => void)) {
  let stop: (() => void) | undefined;
  const start = () => {
    stop = $effect.root(() => {
      $effect(cb);
    });
  };
  if (typeof IntersectionObserver === "undefined") {
    start();
    return { destroy: () => stop?.() };
  }
  observer ??= new IntersectionObserver(
    (entries) => {
      for (const e of entries) {
        if (!e.isIntersecting) continue;
        observer?.unobserve(e.target);
        const fire = waiting.get(e.target);
        waiting.delete(e.target);
        fire?.();
      }
    },
    { rootMargin: "240px" },
  );
  waiting.set(node, start);
  observer.observe(node);
  return {
    destroy() {
      observer?.unobserve(node);
      waiting.delete(node);
      stop?.();
    },
  };
}

/** How long a card holds its art back for an answer before showing the add-on's. */
export const HOLD_MS = 1200;
