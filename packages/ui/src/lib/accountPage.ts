/**
 * The account's web page (ADR 0007), in the app's language when it is one of the page's two and
 * in English otherwise. The site redirects these to where the page lives (site/worker.js).
 */
export function accountPage(locale: string): string {
  return locale === "pt-BR" ? "https://tutio.online/conta" : "https://tutio.online/en/account";
}
