// What the Add-ons page says of a source add-on's health (R-ADD-12). The core decides how it is
// doing (`tutio_core::health`); these are the words and the numbers for it.
import { locale, t, tn } from "./i18n/index.svelte";
import type { AddonHealth, HealthDay } from "./types";

/** `1.8 s`: to a tenth, and never less than one. */
export const seconds = (ms: number): string =>
  new Intl.NumberFormat(locale(), { style: "unit", unit: "second", unitDisplay: "short", maximumFractionDigits: ms < 10_000 ? 1 : 0 }).format(
    Math.max(0.1, ms / 1000),
  );

/** `5h 20m`, or `40m` under an hour. */
function spent(secs: number): string {
  const mins = Math.max(1, Math.round(secs / 60));
  const part = (n: number, unit: string) => new Intl.NumberFormat(locale(), { style: "unit", unit, unitDisplay: "narrow" }).format(n);
  return [mins >= 60 ? part(Math.floor(mins / 60), "hour") : "", mins % 60 ? part(mins % 60, "minute") : ""].filter(Boolean).join(" ");
}

/** It gives nothing any more, whatever it is asked. */
const gone = (h: AddonHealth) => h.state === "down" || h.state === "refusing";

/** The one line that is always there. How long it takes says nothing of one that doesn't answer. */
export function healthLine(h: AddonHealth): string {
  const state = t(`addons.health.${h.state}`);
  const timed = h.answerMs !== null && !gone(h) && h.state !== "unknown";
  return timed ? `${state} · ${t("addons.health.answersIn", { time: seconds(h.answerMs!) })}` : state;
}

/** How the dot beside it looks: the text says the same. */
export const healthTone = (h: AddonHealth): "ok" | "bad" | "so-so" | "none" =>
  ({ good: "ok", slow: "so-so", empty: "so-so", unknown: "none", sources_fail: "bad", failing: "bad", refusing: "bad", down: "bad" } as const)[h.state];

/** "today", "yesterday", "12 days ago". */
const daysAgo = (n: number) => new Intl.RelativeTimeFormat(locale(), { numeric: "auto" }).format(-n, "day");

/** The figures of the last days, each with its name; only those there is something to say of. */
export function healthFigures(h: AddonHealth): [name: string, value: string][] {
  const figures: [string, string][] = [];
  const onAverage = (ms: number) => t("addons.health.onAverage", { time: seconds(ms) });
  if (gone(h)) {
    const last = h.days.findLastIndex((d) => d.answered > 0);
    figures.push([t("addons.health.lastAnswer"), last < 0 ? t("addons.health.noAnswer") : daysAgo(h.days.length - 1 - last)]);
  }
  figures.push([t("addons.health.answered"), tn("addons.health.ofRequests", h.asked, { some: h.answered })]);
  if (h.answerMs !== null) figures.push([t("addons.health.answerTime"), onAverage(h.answerMs)]);
  if (h.played + h.failed) figures.push([t("addons.health.sources"), tn("addons.health.ofTries", h.played + h.failed, { some: h.played })]);
  if (h.broke) figures.push([t("addons.health.broke"), String(h.broke)]);
  if (h.pictureMs !== null) figures.push([t("addons.health.picture"), onAverage(h.pictureMs)]);
  if (h.watchedSecs >= 60) figures.push([t("addons.health.stops"), t("addons.health.stopsIn", { n: h.stops, time: spent(h.watchedSecs) })]);
  if (h.troubles.length) {
    const why = h.troubles.map((x) => `${x.count}× ${t(`addons.health.${x.trouble}`)}`);
    figures.push([t("addons.health.troubles"), why.join("\n")]);
  }
  return figures;
}

/** What one of the days says, the `i`th of `days` (today is the last). */
export function healthDay(days: HealthDay[], i: number, now = new Date()): string {
  const date = new Date(now.getFullYear(), now.getMonth(), now.getDate() - (days.length - 1 - i));
  const day = date.toLocaleDateString(locale(), { day: "numeric", month: "short" });
  const { asked, answered, answerMs } = days[i];
  if (!asked) return t("addons.health.dayNone", { day });
  const line = `${day}: ${tn("addons.health.ofRequests", asked, { some: answered })}`;
  return answerMs === null ? line : `${line}, ${seconds(answerMs)}`;
}

/** The strip of days in a sentence, for who doesn't see it. */
export function healthMonth(days: HealthDay[]): string {
  const sum = (of: "asked" | "answered") => days.reduce((n, d) => n + d[of], 0);
  return `${t("addons.health.month")}: ${tn("addons.health.ofRequests", sum("asked"), { some: sum("answered") })}`;
}
