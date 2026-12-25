// Which navigation entry the page on screen belongs to (the top bar and the phone's bottom bar).

/** "Discover" is two pages, "For you" and "Explore", and "Tonight", which opens from the first. */
const DISCOVER = ["/for-you", "/discover", "/tonight"];

const under = (path: string, section: string) => path === section || path.startsWith(`${section}/`);

/** Whether `path` is in the section the entry `href` opens. */
export function inSection(path: string, href: string): boolean {
  if (href === "/") return path === "/";
  return (DISCOVER.includes(href) ? DISCOVER : [href]).some((s) => under(path, s));
}
