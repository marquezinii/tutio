import { expect, test, vi } from "vitest";
import { errorText, formatDate, matchLocale, setLocale, t, timeAgo } from "./index.svelte";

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

test("backend_error_codes_become_sentences_and_the_rest_stays_as_sent", async () => {
  expect(errorText("Error: sync_unsent")).toBe("Some changes haven't reached your account yet.");
  expect(errorText(new Error("profile_limit"))).toBe("You've reached the limit of 8 profiles.");
  expect(errorText("command failed: no_peers")).toBe("No peers answered. The torrent may be dead.");
  // No code, or a code the app has no sentence for: shown as the backend said it.
  expect(errorText("boom")).toBe("boom");
  expect(errorText("database is locked")).toBe("database is locked");
  expect(errorText("weird_unknown_code")).toBe("weird_unknown_code");
  await setLocale("pt-BR");
  try {
    expect(errorText("profile_limit")).toBe("Você chegou ao limite de 8 perfis.");
  } finally {
    await setLocale("en");
  }
});

test("an_unknown_key_shows_itself_and_placeholders_without_values_stay", () => {
  expect(t("no.such.key" as never)).toBe("no.such.key");
  expect(t("search.none", {})).toContain("{q}");
  expect(t("search.none", { q: "x", unused: 1 })).not.toContain("{q}");
});

test("a_time_in_the_future_or_under_a_minute_is_just_now", () => {
  const now = 1_800_000_000;
  expect(timeAgo(now + 3600, now)).toBe("just now");
  expect(timeAgo(now - 59, now)).toBe("just now");
  expect(timeAgo(now - 60, now)).toBe("1 minute ago");
  expect(timeAgo(now - 3599, now)).toBe("59 minutes ago");
  expect(timeAgo(now - 3600, now)).toBe("1 hour ago");
  expect(timeAgo(now - 86_399, now)).toBe("23 hours ago");
  expect(timeAgo(now - 86_400, now)).toBe("yesterday");
});

test("dates_with_a_real_time_follow_the_local_zone", () => {
  vi.stubEnv("TZ", "America/Sao_Paulo");
  try {
    // 02:00 UTC is still the evening before in São Paulo: shown as that day.
    expect(formatDate("2011-04-17T02:00:00Z", { day: "numeric" })).toBe("16");
    // A bare day is the day it names.
    expect(formatDate("2011-04-17", { day: "numeric" })).toBe("17");
    expect(formatDate("2011-04-17T00:00:00+00:00", { day: "numeric" })).toBe("17");
  } finally {
    vi.unstubAllEnvs();
  }
});
