import type { Addon } from "./types";

/**
 * Whether an add-on can give videos to play: it is on and its manifest lists the `stream`
 * resource, either by name (`"stream"`) or as an object (`{ name: "stream", … }`).
 * Catalog, metadata and subtitle add-ons fill the screens but never play anything.
 */
export function offersSources(addon: Addon): boolean {
  if (!addon.enabled) return false;
  return (addon.manifest.resources ?? []).some(
    (r) => r === "stream" || (typeof r === "object" && r !== null && (r as { name?: unknown }).name === "stream"),
  );
}

/** True when none of the add-ons can play anything: the screens fill, but Watch finds nothing. */
export function nothingPlays(addons: Addon[]): boolean {
  return !addons.some(offersSources);
}
