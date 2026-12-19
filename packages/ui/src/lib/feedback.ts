// "Report a problem" by email, for people without a GitHub account. The message carries only
// what helps reproduce a problem and nothing about the person: Tutio's version, the platform
// and the system's name and version. Never add-on addresses (they hold personal keys) or the
// account's email.
import { t } from "./i18n/index.svelte";

/** The project's public contact address (also on tutio.online). */
export const CONTACT = "contato@tutio.online";

export type FeedbackInfo = { version: string; platform: "windows" | "android" | "web"; os: string };

/** A `mailto:` link to [CONTACT] with the subject and a body ready to fill in. */
export function feedbackMailto(info: FeedbackInfo): string {
  const subject = t("feedback.subject");
  const body = t("feedback.body", { version: info.version || "?", platform: info.platform, os: info.os });
  return `mailto:${CONTACT}?subject=${encodeURIComponent(subject)}&body=${encodeURIComponent(body)}`;
}

/** "Windows NT 10.0" or "Android 14" out of a user agent; nothing else of it. */
export function osLabel(userAgent: string): string {
  return userAgent.match(/Android [\d.]+|Windows NT [\d.]+/)?.[0] ?? "unknown";
}
