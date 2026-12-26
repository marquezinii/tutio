// What Settings › Updates says about the updater, in one line: looking, downloading, why a
// downloaded version hasn't installed yet, why the last look failed, or that there is nothing
// newer. Kept apart from the page so every state has a test.
import type { UpdateStatus } from "./commands";
import { t } from "./i18n/index.svelte";

/** Whether a tap can install what is ready. It can't with another key's copy, a phone that
 * can't take it, a device policy: it would only fail again. */
export function tapInstalls(s: UpdateStatus): boolean {
  return !!s.ready && !s.busy && !["incompatible", "device", "restricted"].includes(s.blocked ?? "");
}

/** The line for this status (null: nothing to say). */
export function describeUpdate(s: UpdateStatus | null, android: boolean, web = false): string | null {
  if (!s) return null;
  if (s.busy === "checking") return t("settings.checking");
  if (s.busy === "downloading") {
    return s.progress === null ? t("settings.updateDownloading") : `${t("settings.updateDownloading")} ${s.progress}%`;
  }
  if (s.ready) {
    // The browser's has no number, and nothing holds it back.
    if (web) return t("settings.updateReadyWeb");
    const version = s.ready;
    if (s.blocked === "permission") return t("settings.updateNeedsPermission", { version });
    if (s.blocked === "restricted") return t("settings.updateRestricted", { version });
    if (s.blocked === "autoblocker") {
      return `${t("settings.updateNeedsPermission", { version })} ${t("settings.updateAutoBlocker")}`;
    }
    if (s.blocked === "confirm") return t("settings.updateNeedsConfirm", { version });
    if (s.blocked === "retry") {
      return t(android ? "settings.updateNeedsRetry" : "settings.updateNeedsRetryDesktop", { version });
    }
    if (s.blocked === "space") return t("settings.updateNoSpace", { version });
    if (s.blocked === "incompatible") return t("settings.updateIncompatible", { version });
    if (s.blocked === "device") return t("settings.updateNeedsDevice", { version });
    if (s.blocked === "unverified") return t("settings.updateUnverified", { version });
    if (s.error?.includes("update_install_failed")) return t("settings.updateInstallFailed", { version });
    return t(android ? "settings.updateReadyAndroid" : "settings.updateReadyDesktop", { version });
  }
  if (s.error?.includes("update_metered")) {
    return t(android ? "settings.updateWaitingWifi" : "settings.updateWaitingUnmetered");
  }
  if (s.error?.includes("update_watching")) return t("settings.updateWaitingPlayback");
  if (s.error?.includes("update_signature")) return t("settings.updateSignature");
  if (s.error?.includes("update_mismatch")) return t("settings.updateMismatch");
  if (s.error?.includes("update_device")) return t("settings.updateDevice");
  if (s.error?.includes("update_space")) return t(android ? "settings.updateNoRoom" : "settings.updateNoRoomDesktop");
  if (s.error?.includes("update_download") || s.error?.includes("update_corrupt")) {
    return t("settings.updateDownloadFailed");
  }
  if (s.error) return t("settings.updateFailed");
  if (s.upToDate) return t("settings.upToDate");
  return null;
}
