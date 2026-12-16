import { expect, test } from "vitest";
import { matchLocale } from "./index.svelte";

test("system languages map to the five the app has", () => {
  expect(matchLocale(["pt-BR"])).toBe("pt-BR");
  expect(matchLocale(["pt-PT"])).toBe("pt-BR");
  expect(matchLocale(["de-AT"])).toBe("de");
  expect(matchLocale(["ja", "fr-CA"])).toBe("fr");
  expect(matchLocale(["ja"])).toBe("en");
});
