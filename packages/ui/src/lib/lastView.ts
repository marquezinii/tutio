import { untrack } from "svelte";
import { navigating } from "$app/state";
import { viewer } from "./session.svelte";

/**
 * What a page showed when it was left, for as long as the app is open: going back to it finds it
 * as it was, long enough for the scroll to go back too. Only for whoever was watching then.
 * Kept by the page's module; the page saves with `keep` as it is left (`beforeNavigate`).
 */
export function lastView<T>() {
  let who = "";
  let kept: T | null = null;
  return {
    keep(view: T) {
      who = viewer();
      kept = view;
    },
    /** What to open with: null on a visit that isn't Back (or Forward), which starts afresh. */
    back: (): T | null => untrack(() => (navigating.type === "popstate" && who === viewer() ? kept : null)),
  };
}
