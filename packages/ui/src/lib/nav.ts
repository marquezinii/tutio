// Which navigation entry the page on screen belongs to (the top bar and the phone's bottom bar).

/** "Discover" is two pages, "For you" and "Explore", and "Tonight", which opens from the first. */
const DISCOVER = ["/for-you", "/discover", "/tonight"];

/** Pages with no entry of their own light the one that leads to them. */
const IMPORT = "/import";
/** A phone's bar has no "Add-ons": the way there is Settings. */
const PHONE_SETTINGS = ["/settings", "/addons", IMPORT];

const under = (path: string, section: string) => path === section || path.startsWith(`${section}/`);

/** Whether `path` is in the section the entry `href` opens. */
export function inSection(path: string, href: string, phone = false): boolean {
  if (href === "/") return path === "/";
  const pages = DISCOVER.includes(href)
    ? DISCOVER
    : phone && href === "/settings"
      ? PHONE_SETTINGS
      : href === "/addons"
        ? [href, IMPORT]
        : [href];
  return pages.some((s) => under(path, s));
}
