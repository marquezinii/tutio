import { expect, test, vi } from "vitest";
import { formatDate, matchLocale } from "./index.svelte";

test("system languages map to the five the app has", () => {
  expect(matchLocale(["pt-BR"])).toBe("pt-BR");
  expect(matchLocale(["pt-PT"])).toBe("pt-BR");
  expect(matchLocale(["de-AT"])).toBe("de");
  expect(matchLocale(["ja", "fr-CA"])).toBe("fr");
  expect(matchLocale(["ja"])).toBe("en");
});

test("dates_from_addons_keep_their_day", () => {
  // Add-ons send release days as midnight UTC; west of Greenwich that is still the day before.
  vi.stubEnv("TZ", "America/Sao_Paulo");
  try {
    expect(formatDate("2011-04-17T00:00:00.000Z", { day: "numeric" })).toBe("17");
  } finally {
    vi.unstubAllEnvs();
  }
});
