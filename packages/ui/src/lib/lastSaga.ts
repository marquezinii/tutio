import { perCache } from "./cache";
import type { Saga } from "./types";

/** As many films as anybody goes back through. */
const MAX = 30;
const sagas = perCache(() => new Map<string, Saga>());

/**
 * What a film's page last showed of its saga, for whoever is watching (another viewer starts with
 * none). Only until the backend answers again: it knows what was seen meanwhile.
 */
export function lastSaga(film: string, locale: string) {
  // Its own copy: an answer that lands after the viewer changed goes to the one discarded.
  const kept = sagas();
  const key = `${locale}|${film}`;
  return {
    saga: kept.get(key) ?? null,
    keep(saga: Saga) {
      kept.delete(key);
      kept.set(key, saga);
      // Maps keep insertion order: the first key is the oldest.
      if (kept.size > MAX) kept.delete(kept.keys().next().value!);
    },
  };
}
