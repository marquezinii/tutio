/**
 * The account's web page (ADR 0007), in the app's language when it is one of the page's two and
 * in English otherwise. The site redirects these to where the page lives (site/worker.js).
 */
export function accountPage(locale: string): string {
  return locale === "pt-BR" ? "https://tutio.online/conta" : "https://tutio.online/en/account";
}

/** Long enough to set a PIN there, come back to try it, and go again to mark a child. */
const VISIT_MS = 30 * 60_000;
let opened = -Infinity;

/** A link left the app (`api.openLink`, which every way to that page ends in). */
export function linkOpened(url: string) {
  if (["pt-BR", "en"].some((locale) => accountPage(locale) === url)) opened = Date.now();
}

/** The page was opened a while ago at most: what was changed there may still have to arrive. */
export const accountPageVisited = () => Date.now() - opened < VISIT_MS;
