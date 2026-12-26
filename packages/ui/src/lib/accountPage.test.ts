import { describe, expect, it, vi } from "vitest";
import { accountPage, accountPageVisited, linkOpened } from "./accountPage";

// The page has two languages; the site's plain address would choose by the browser's, which may
// not be the app's.
describe("the account's web page", () => {
  it("opens in the app's language, English for the ones it doesn't have", () => {
    expect(accountPage("pt-BR")).toBe("https://tutio.online/conta");
    for (const locale of ["en", "es", "fr", "de"]) expect(accountPage(locale)).toBe("https://tutio.online/en/account");
  });

  // Coming back to the app looks for what was changed there, more than once (R-SYNC-1).
  it("is remembered for a while after it was opened, and no other link is", () => {
    vi.useFakeTimers();
    try {
      linkOpened("https://tutio.online/en/terms");
      expect(accountPageVisited()).toBe(false);
      for (const locale of ["pt-BR", "de"]) {
        linkOpened(accountPage(locale));
        vi.advanceTimersByTime(29 * 60_000);
        expect(accountPageVisited()).toBe(true);
        vi.advanceTimersByTime(2 * 60_000);
        expect(accountPageVisited()).toBe(false);
      }
    } finally {
      vi.useRealTimers();
    }
  });
});
