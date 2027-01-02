import { beforeEach, describe, expect, it, vi } from "vitest";
import type { UpdateStatus } from "./commands";

const updateNotice = vi.fn();
const updateStatus = vi.fn();
const updateCheck = vi.fn();
const updateApply = vi.fn(async () => {});
const holdUpdates = vi.fn();
const goto = vi.fn(async () => {});
vi.mock("./api", () => ({ api: { updateNotice, updateStatus, updateCheck, updateApply, holdUpdates } }));
vi.mock("$app/navigation", () => ({ goto }));
vi.mock("./i18n/index.svelte", () => ({ t: (key: string) => `<${key}>` }));
let windows = false;
vi.mock("./platform", async (original) => ({
  ...(await original<typeof import("./platform")>()),
  get isDesktopApp() {
    return windows;
  },
}));

const { applyNow, checkNow, holdUpdatesWhileOpen, noticeDue, snoozeNotice, syncNotice, updateNeedsTap, updates } = await import("./updater.svelte");

const DAY = 86_400_000;
const now = 1_800_000_000_000;

function status(ready: string | null, blocked: UpdateStatus["blocked"]): UpdateStatus {
  return { supported: true, busy: null, progress: null, ready, upToDate: !ready, error: null, blocked, checkedAt: null };
}

describe("update notice", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    updates.status = null;
    updates.waitingSince = null;
    updates.waitingVersion = null;
    updates.snooze = null;
    updates.applying = false;
    windows = false;
    vi.stubGlobal("location", { pathname: "/" });
  });

  it("only_a_tap_the_person_can_give_counts", () => {
    updates.status = status("1.2.2026", "confirm");
    expect(updateNeedsTap()).toBe("install");
    updates.status = status("1.2.2026", "autoblocker");
    expect(updateNeedsTap()).toBe("allow");
    // Quiet installs kept failing: the person's own try lets Android say why.
    updates.status = status("1.2.2026", "retry");
    expect(updateNeedsTap()).toBe("install");
    for (const blocked of ["space", "incompatible", "device", "restricted", "unverified", null] as const) {
      updates.status = status("1.2.2026", blocked);
      expect(updateNeedsTap()).toBeNull();
    }
  });

  it("comes_after_three_days_of_waiting", () => {
    updates.status = status("1.2.2026", "confirm");
    expect(noticeDue(now)).toBe(false); // Android didn't say since when
    updates.waitingSince = now - 2 * DAY;
    expect(noticeDue(now)).toBe(false);
    updates.waitingSince = now - 3 * DAY;
    expect(noticeDue(now)).toBe(true);
    updates.status = status("1.2.2026", null); // installs by itself after all
    expect(noticeDue(now)).toBe(false);
  });

  it("on_windows_it_comes_as_soon_as_the_quiet_installs_gave_up", () => {
    windows = true;
    updates.status = status("1.2.2026", null); // installs as Tutio closes: nothing to say
    expect(noticeDue(now)).toBe(false);
    updates.status = status("1.2.2026", "retry");
    expect(noticeDue(now)).toBe(true);
    vi.setSystemTime(now);
    snoozeNotice();
    vi.useRealTimers();
    expect(noticeDue(now + DAY)).toBe(false);
    expect(noticeDue(now + 7 * DAY)).toBe(true);
  });

  it("days_counted_for_another_version_dont_count", () => {
    updates.status = status("1.3.2026", "confirm");
    updates.waitingSince = now - 5 * DAY;
    updates.waitingVersion = "1.2.2026"; // Android's count is for the one staged before
    expect(noticeDue(now)).toBe(false);
    updates.waitingVersion = "1.3.2026";
    expect(noticeDue(now)).toBe(true);
  });

  it("a_later_from_the_future_has_run_out", () => {
    updates.status = status("1.2.2026", "confirm");
    updates.waitingSince = now - 4 * DAY;
    updates.snooze = { version: "1.2.2026", at: now + 30 * DAY }; // the clock was put back
    expect(noticeDue(now)).toBe(true);
  });

  it("later_hides_it_for_a_week_for_that_version", () => {
    updates.status = status("1.2.2026", "permission");
    updates.waitingSince = now - 4 * DAY;
    vi.setSystemTime(now);
    snoozeNotice();
    vi.useRealTimers();
    expect(noticeDue(now + DAY)).toBe(false);
    expect(noticeDue(now + 7 * DAY)).toBe(true);
    updates.status = status("1.3.2026", "permission");
    expect(noticeDue(now + DAY)).toBe(true);
  });

  it("hands_over_the_texts_and_installs_when_opened_from_the_notification", async () => {
    updateNotice.mockResolvedValueOnce({ requested: false, waitingSince: now - DAY });
    await syncNotice();
    expect(updateNotice).toHaveBeenCalledWith(
      expect.objectContaining({ title: "<update.noticeTitle>", allow: "<update.noticeAllow>" }),
    );
    expect(updates.waitingSince).toBe(now - DAY);
    expect(goto).not.toHaveBeenCalled();

    updateNotice.mockResolvedValueOnce({ requested: true, waitingSince: now - DAY });
    // Opened cold: the backend picks up the ready update a moment later.
    updateStatus.mockResolvedValueOnce(status(null, null)).mockResolvedValue(status("1.2.2026", "confirm"));
    await syncNotice();
    expect(goto).toHaveBeenCalledWith("/settings#sobre");
    expect(updateApply).toHaveBeenCalledTimes(1);
  });

  it("a_tap_on_the_notification_never_closes_a_video", async () => {
    vi.stubGlobal("location", { pathname: "/player" });
    updateNotice.mockResolvedValueOnce({ requested: true, waitingSince: now - DAY });
    updateStatus.mockResolvedValue(status("1.2.2026", "confirm"));
    await syncNotice();
    expect(goto).not.toHaveBeenCalled();
    expect(updateApply).not.toHaveBeenCalled();
  });

  it("installs_from_the_notification_even_if_settings_wont_open", async () => {
    vi.spyOn(console, "warn").mockImplementation(() => {});
    goto.mockRejectedValueOnce(new Error("navigation aborted"));
    updateNotice.mockResolvedValueOnce({ requested: true, waitingSince: now - DAY });
    updateStatus.mockResolvedValue(status("1.2.2026", "confirm"));
    await syncNotice();
    expect(updateApply).toHaveBeenCalledTimes(1);
  });

  it("gives_up_when_nothing_turns_up_ready", async () => {
    vi.useFakeTimers();
    updateNotice.mockResolvedValueOnce({ requested: true, waitingSince: null });
    updateStatus.mockResolvedValue(status(null, null));
    const done = syncNotice();
    await vi.advanceTimersByTimeAsync(31_000);
    await done;
    vi.useRealTimers();
    expect(updateStatus.mock.calls.length).toBeGreaterThan(10);
    expect(updateStatus.mock.calls.length).toBeLessThanOrEqual(60);
    expect(updateApply).not.toHaveBeenCalled();
  });

  it("a_failed_install_lets_go_and_shows_where_it_stands", async () => {
    updateApply.mockRejectedValueOnce(new Error("update_busy"));
    updateStatus.mockResolvedValue(status("1.2.2026", "confirm"));
    await expect(applyNow()).rejects.toThrow("update_busy");
    expect(updates.applying).toBe(false);
    expect(updateStatus).toHaveBeenCalledTimes(1);
    expect(updates.status?.ready).toBe("1.2.2026");
  });

  it("a_broken_later_is_ignored", async () => {
    vi.stubGlobal("localStorage", { getItem: () => JSON.stringify({ version: 3 }) });
    vi.resetModules();
    const fresh = await import("./updater.svelte");
    expect(fresh.updates.snooze).toBeNull();
    vi.unstubAllGlobals();
  });

  it("a_failing_bridge_changes_nothing", async () => {
    updateNotice.mockRejectedValueOnce(new Error("no plugin"));
    vi.spyOn(console, "warn").mockImplementation(() => {});
    await syncNotice();
    expect(updates.waitingSince).toBeNull();
    expect(updateApply).not.toHaveBeenCalled();
  });

  it("a_failed_check_resets_busy_flag", async () => {
    updates.status = status(null, null);
    updateCheck.mockRejectedValueOnce(new Error("ipc_failed"));
    await expect(checkNow()).rejects.toThrow("ipc_failed");
    expect(updates.status?.busy).toBeNull();
  });
});

// The screens that ask for an emailed code (new account, new password): the person leaves for
// their email, and Android must not restart Tutio into an update meanwhile.
describe("a screen that waits for an emailed code", () => {
  const MIN = 60_000;

  it("holds_updates_while_open_and_lets_the_hold_run_out_once_left", () => {
    vi.useFakeTimers();
    holdUpdates.mockClear();
    try {
      const leave = holdUpdatesWhileOpen();
      expect(holdUpdates.mock.calls).toEqual([[15 * MIN]]);
      // Renewed before it runs out, for as long as the screen stays open.
      vi.advanceTimersByTime(20 * MIN);
      expect(holdUpdates.mock.calls).toEqual([[15 * MIN], [15 * MIN], [15 * MIN]]);
      leave();
      vi.advanceTimersByTime(60 * MIN);
      // Not renewed any more, and never lifted (0): that would also lift a hold a link just set.
      expect(holdUpdates.mock.calls).toEqual([[15 * MIN], [15 * MIN], [15 * MIN]]);
    } finally {
      vi.useRealTimers();
    }
  });
});
