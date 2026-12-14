/** Android phone app (Tauri Android). `?mobile` forces the phone layout in a desktop browser preview. */
export const isAndroid = typeof navigator !== "undefined" && /Android/i.test(navigator.userAgent);
export const isMobile =
  isAndroid || (import.meta.env.DEV && typeof location !== "undefined" && location.search.includes("mobile"));
