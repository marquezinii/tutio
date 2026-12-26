// Small in-memory cache so moving between pages feels instant. Bounded: a long session browsing
// many catalogs keeps the newest entries only.
const MAX = 200;
let revision = 0;
let views = 0;

/** Moves on when what the backend answered before is old. */
export const cacheRevision = () => revision;
/** Moves on when what the pages kept of their last visit is old too. */
export const viewRevision = () => views;
const entries = new Map<string, { until: number; value: Promise<unknown> }>();

/** A kids profile's lists lack the titles whose rating didn't come in time (R-PROF-10): kept just
 * long enough for the hero and the rows of one catalog to share the answer. Asking again is
 * cheap, the backend keeps the add-on's list and the ratings it has. */
const KIDS_LIST_MS = 45_000;
let kidsLists = false;

/** Whose lists they are: said at every change of viewer. */
export function listsForKids(kids: boolean) {
  kidsLists = kids;
}

/** How long a list of titles is kept: `ms`, or a moment for a kids profile. */
export const listMs = (ms: number) => (kidsLists ? Math.min(ms, KIDS_LIST_MS) : ms);

export function cached<T>(key: string, ttlMs: number, load: () => Promise<T>): Promise<T> {
  const now = Date.now();
  const hit = entries.get(key);
  if (hit && now < hit.until) return hit.value as Promise<T>;
  for (const [k, e] of entries) if (now >= e.until) entries.delete(k);
  const value = load().catch((e) => {
    if (entries.get(key)?.value === value) entries.delete(key);
    throw e;
  });
  entries.delete(key);
  entries.set(key, { until: now + ttlMs, value });
  // Maps keep insertion order: the first keys are the oldest.
  for (const k of entries.keys()) {
    if (entries.size <= MAX) break;
    entries.delete(k);
  }
  return value;
}

/** Another viewer, or other add-ons: neither the answers nor what the pages kept are good. */
export function cacheClear() {
  cacheExpire();
  ++views;
}

/** A sync brought something: everything is asked again, but a page gone back to is as it was left. */
export function cacheExpire() {
  ++revision;
  entries.clear();
}

export function cacheSize() {
  return entries.size;
}

/** Each caller holds on to its own copy, so a late reply can only update the discarded one. */
export function perCache<T>(create: () => T): () => T {
  let current = create();
  let created = views;
  return () => {
    if (created !== views) {
      current = create();
      created = views;
    }
    return current;
  };
}
