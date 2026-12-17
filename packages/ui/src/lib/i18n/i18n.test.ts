import { expect, test, vi } from "vitest";
import { formatDate, matchLocale, setLocale, t, timeAgo } from "./index.svelte";

test("values_with_dollar_signs_are_filled_in_as_typed", () => {
  expect(t("search.none", { q: "AC$$DC" })).toContain("AC$$DC");
  expect(t("settings.confirmDelete", { name: "R$`B" })).toContain("R$`B");
  expect(t("settings.confirmDelete", { name: "$&$'" })).toContain("$&$'");
});

test("time_ago_picks_minutes_hours_or_days", async () => {
  const now = 1_800_000_000;
  expect(timeAgo(now - 20, now)).toBe("just now");
  expect(timeAgo(now - 5 * 60, now)).toBe("5 minutes ago");
  expect(timeAgo(now - 3 * 3600, now)).toBe("3 hours ago");
  expect(timeAgo(now - 2 * 86400, now)).toBe("2 days ago");
  await setLocale("pt-BR");
  try {
    expect(timeAgo(now - 86400, now)).toBe("ontem");
  } finally {
    await setLocale("en");
  }
});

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
