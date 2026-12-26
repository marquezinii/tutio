const agent = typeof navigator !== "undefined" ? navigator.userAgent : "";
const inBrowser = import.meta.env.VITE_TUTIO_WEB === "1";

/**
 * The Android app (Tauri Android), whose player and screen a plugin drives. Tutio in Chrome on an
 * Android phone is not it: there the page has only what a browser gives (its own full screen,
 * no brightness). For the phone's arrangement of the screens see lib/layout.svelte.ts.
 */
export const isAndroid = !inBrowser && /Android/i.test(agent);

/** The Windows app: its window has the desktop layout at any size. */
export const isDesktopApp = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window && !isAndroid;

/**
 * Whether Nuvio could be imported here (R-IMP-1): it is read from its folder on a computer, which
 * neither a phone nor a browser tab has. Elsewhere importing is from Stremio alone.
 */
export const nuvioHere = !inBrowser && !isAndroid;
