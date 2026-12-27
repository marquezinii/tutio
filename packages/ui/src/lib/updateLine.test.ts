import { describe, expect, test, vi } from "vitest";
import type { UpdateStatus } from "./commands";

// The key itself, then what it was filled with: the texts are the translators' business.
vi.mock("./i18n/index.svelte", () => ({
  t: (key: string, vars?: Record<string, string | number>) => (vars ? `${key} ${JSON.stringify(vars)}` : key),
}));

const { describeUpdate, tapInstalls } = await import("./updateLine");

const status = (over: Partial<UpdateStatus> = {}): UpdateStatus => ({
  supported: true,
  busy: null,
  progress: null,
  ready: null,
  upToDate: false,
  error: null,
  blocked: null,
  checkedAt: null,
  ...over,
});
const line = (over: Partial<UpdateStatus>, android = false) => describeUpdate(status(over), android);
const v = '{"version":"1.7.2026"}';

describe("the update line in Settings", () => {
  test("nothing_to_say_before_the_first_answer_or_the_first_look", () => {
    expect(describeUpdate(null, false)).toBeNull();
    expect(line({})).toBeNull();
  });

  test("looking_and_downloading_come_before_anything_else", () => {
    expect(line({ busy: "checking", ready: "1.7.2026", error: "update_metered" })).toBe("settings.checking");
    expect(line({ busy: "downloading" })).toBe("settings.updateDownloading");
    expect(line({ busy: "downloading", progress: 0 })).toBe("settings.updateDownloading 0%");
    expect(line({ busy: "downloading", progress: 42, upToDate: true })).toBe("settings.updateDownloading 42%");
  });

  test("a_downloaded_version_waits_for_its_moment_on_each_platform", () => {
    expect(line({ ready: "1.7.2026" })).toBe(`settings.updateReadyDesktop ${v}`);
    expect(describeUpdate(status({ ready: "new" }), false, true)).toBe("settings.updateReadyWeb");
    expect(line({ ready: "1.7.2026" }, true)).toBe(`settings.updateReadyAndroid ${v}`);
  });

  test("what_keeps_a_downloaded_version_from_installing", () => {
    const ready = (blocked: UpdateStatus["blocked"], android = true) => line({ ready: "1.7.2026", blocked }, android);
    expect(ready("permission")).toBe(`settings.updateNeedsPermission ${v}`);
    expect(ready("restricted")).toBe(`settings.updateRestricted ${v}`);
    // Samsung's Auto Blocker: the permission line, and where to switch it off.
    expect(ready("autoblocker")).toBe(`settings.updateNeedsPermission ${v} settings.updateAutoBlocker`);
    expect(ready("confirm")).toBe(`settings.updateNeedsConfirm ${v}`);
    expect(ready("retry")).toBe(`settings.updateNeedsRetry ${v}`);
    expect(ready("retry", false)).toBe(`settings.updateNeedsRetryDesktop ${v}`);
    expect(ready("space")).toBe(`settings.updateNoSpace ${v}`);
    expect(ready("incompatible")).toBe(`settings.updateIncompatible ${v}`);
    expect(ready("device")).toBe(`settings.updateNeedsDevice ${v}`);
    expect(ready("unverified")).toBe(`settings.updateUnverified ${v}`);
  });

  test("a_failed_install_is_told_only_when_nothing_blocks_it", () => {
    expect(line({ ready: "1.7.2026", error: "update_install_failed" })).toBe(`settings.updateInstallFailed ${v}`);
    expect(line({ ready: "1.7.2026", error: "update_install_failed", blocked: "retry" }, true)).toBe(`settings.updateNeedsRetry ${v}`);
    // Any other error next to a downloaded version: the version is still what matters.
    expect(line({ ready: "1.7.2026", error: "update_metered" })).toBe(`settings.updateReadyDesktop ${v}`);
  });

  test("why_the_last_look_did_not_bring_a_version", () => {
    const failed = (error: string, android = false) => line({ error }, android);
    expect(failed("update_metered")).toBe("settings.updateWaitingUnmetered");
    expect(failed("update_metered", true)).toBe("settings.updateWaitingWifi");
    expect(failed("update_watching")).toBe("settings.updateWaitingPlayback");
    expect(failed("update_signature")).toBe("settings.updateSignature");
    expect(failed("update_mismatch")).toBe("settings.updateMismatch");
    expect(failed("update_device")).toBe("settings.updateDevice");
    expect(failed("update_space")).toBe("settings.updateNoRoomDesktop");
    expect(failed("update_space", true)).toBe("settings.updateNoRoom");
    expect(failed("update_download")).toBe("settings.updateDownloadFailed");
    expect(failed("update_corrupt")).toBe("settings.updateDownloadFailed");
    expect(failed("command update_check failed: update_signature")).toBe("settings.updateSignature");
    expect(failed("network unreachable")).toBe("settings.updateFailed");
  });

  test("a_tap_is_offered_only_where_it_can_install", () => {
    const taps = (over: Partial<UpdateStatus>) => tapInstalls(status(over));
    expect(taps({})).toBe(false);
    expect(taps({ ready: "1.7.2026" })).toBe(true);
    expect(taps({ ready: "1.7.2026", busy: "checking" })).toBe(false);
    for (const blocked of ["permission", "confirm", "retry", "space"] as const)
      expect(taps({ ready: "1.7.2026", blocked }), blocked).toBe(true);
    for (const blocked of ["incompatible", "device", "restricted"] as const)
      expect(taps({ ready: "1.7.2026", blocked }), blocked).toBe(false);
  });

  test("an_error_is_told_before_up_to_date", () => {
    expect(line({ upToDate: true })).toBe("settings.upToDate");
    expect(line({ upToDate: true, error: "update_metered" })).toBe("settings.updateWaitingUnmetered");
  });
});
