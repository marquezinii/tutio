import { describe, expect, it } from "vitest";
import { accountPage } from "./accountPage";

// The page has two languages; the site's plain address would choose by the browser's, which may
// not be the app's.
describe("the account's web page", () => {
  it("opens in the app's language, English for the ones it doesn't have", () => {
    expect(accountPage("pt-BR")).toBe("https://tutio.online/conta");
    for (const locale of ["en", "es", "fr", "de"]) expect(accountPage(locale)).toBe("https://tutio.online/en/account");
  });
});
