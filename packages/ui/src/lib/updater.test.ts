import { beforeEach, describe, expect, it, vi } from "vitest";
import type { UpdateStatus } from "./commands";

const updateNotice = vi.fn();
const updateStatus = vi.fn();
const updateApply = vi.fn(async () => {});
const goto = vi.fn(async () => {});
vi.mock("./api", () => ({ api: { updateNotice, updateStatus, updateApply } }));
vi.mock("$app/navigation", () => ({ goto }));
vi.mock("./i18n/index.svelte", () => ({ t: (key: string) => `<${key}>` }));

const { noticeDue, snoozeNotice, syncNotice, updateNeedsTap, updates } = await import("./updater.svelte");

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
    updates.snooze = null;
  });

  it("only_a_tap_the_person_can_give_counts", () => {
    updates.status = status("1.2.2026", "confirm");
    expect(updateNeedsTap()).toBe("install");
    updates.status = status("1.2.2026", "autoblocker");
    expect(updateNeedsTap()).toBe("allow");
    for (const blocked of ["space", "incompatible", "unverified", "retry", null] as const) {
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
    expect(goto).toHaveBeenCalledWith("/settings");
    expect(updateApply).toHaveBeenCalledTimes(1);
  });

  it("a_failing_bridge_changes_nothing", async () => {
    updateNotice.mockRejectedValueOnce(new Error("no plugin"));
    vi.spyOn(console, "warn").mockImplementation(() => {});
    await syncNotice();
    expect(updates.waitingSince).toBeNull();
    expect(updateApply).not.toHaveBeenCalled();
  });
});
