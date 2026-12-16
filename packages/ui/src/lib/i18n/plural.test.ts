import { afterAll, expect, test } from "vitest";
import { setLocale, tn, type Locale } from "./index.svelte";

const one: Record<Locale, string> = {
  en: "That's everything: 1 title.",
  "pt-BR": "Isso é tudo: 1 título.",
  es: "Eso es todo: 1 título.",
  fr: "C'est tout : 1 titre.",
  de: "Das war alles: 1 Titel.",
};

afterAll(() => setLocale("en"));

test("plural_uses_the_language_rules", async () => {
  for (const [locale, text] of Object.entries(one) as [Locale, string][]) {
    await setLocale(locale);
    expect(tn("discover.end", 1)).toBe(text);
  }
  await setLocale("en");
  expect(tn("discover.end", 2)).toBe("That's everything: 2 titles.");
  expect(tn("discover.end", 0)).toBe("That's everything: 0 titles.");
  // French and Portuguese say 0 in the singular.
  await setLocale("fr");
  expect(tn("discover.end", 0)).toBe("C'est tout : 0 titre.");
  expect(tn("discover.end", 12)).toBe("C'est tout : 12 titres.");
  await setLocale("pt-BR");
  expect(tn("discover.end", 3)).toBe("Isso é tudo: 3 títulos.");
});
