// Small in-memory cache so moving between pages feels instant. Bounded: a long session browsing
// many catalogs keeps the newest entries only.
const MAX = 200;
let revision = 0;

/** Snapshots held by pages expire along with the data they were built from. */
export const cacheRevision = () => revision;
const entries = new Map<string, { until: number; value: Promise<unknown> }>();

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

export function cacheClear() {
  ++revision;
  entries.clear();
}

export function cacheSize() {
  return entries.size;
}

/** Each caller holds on to its own copy, so a late reply can only update the discarded one. */
export function perCache<T>(create: () => T): () => T {
  let current = create();
  let created = revision;
  return () => {
    if (created !== revision) {
      current = create();
      created = revision;
    }
    return current;
  };
}
