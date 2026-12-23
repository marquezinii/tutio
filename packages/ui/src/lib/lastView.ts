import { untrack } from "svelte";
import { navigating } from "$app/state";
import { cacheRevision } from "./cache";
import { viewer } from "./session.svelte";

/**
 * What a page showed when it was left, for as long as the app is open: going back to it finds it
 * as it was, long enough for the scroll to go back too. Only for whoever was watching then.
 * Kept by the page's module; the page saves with `keep` as it is left (`beforeNavigate`).
 */
export function lastView<T>() {
  let kept: { who: string; revision: number; view: T } | null = null;
  return function open() {
    // Capture the owner on entry. A switch can start navigation before the old page unmounts.
    const who = untrack(viewer);
    const revision = cacheRevision();
    const returning = untrack(() => navigating.type === "popstate");
    return {
      back: returning && kept?.who === who && kept.revision === revision ? kept.view : null,
      keep(view: T) {
        if (who === viewer() && revision === cacheRevision()) kept = { who, revision, view };
      },
    };
  };
}
