import { beforeEach, expect, it, vi } from "vitest";

let status: { email: string | null; needsSignIn: boolean; lastSync: number | null };
let kids = false;
const kept = new Map<string, string>();
vi.mock("./api", () => ({ api: { syncStatus: async () => status } }));
vi.mock("./session.svelte", () => ({ isKids: () => kids }));
vi.mock("./pageStorage", () => ({
  onDevice: { get: (k: string) => kept.get(k) ?? null, set: (k: string, v: string) => kept.set(k, v), remove: (k: string) => kept.delete(k) },
}));
const { readSignIn, signInEnded, signInNoticeDue, snoozeSignIn } = await import("./signIn.svelte");

const DAY = 86_400_000;
const ended = { email: "ana@example.com", needsSignIn: true, lastSync: null };

beforeEach(async () => {
  kids = false;
  status = { ...ended, needsSignIn: false, lastSync: 5 };
  await readSignIn();
});

it("later_hides_the_notice_for_a_week_and_never_the_menu", async () => {
  expect(signInNoticeDue()).toBe(false);
  status = ended;
  await readSignIn();
  expect(signInNoticeDue()).toBe(true);
  snoozeSignIn();
  expect([signInNoticeDue(), signInEnded()]).toEqual([false, true]);
  expect(signInNoticeDue(Date.now() + 6 * DAY)).toBe(false);
  expect(signInNoticeDue(Date.now() + 8 * DAY)).toBe(true);
  // The clock was put back: a "later" from the future has run out.
  expect(signInNoticeDue(Date.now() - DAY)).toBe(true);
});

it("a_later_outlives_a_start_that_knows_nothing_yet_and_ends_with_a_sync", async () => {
  status = ended;
  await readSignIn();
  snoozeSignIn();
  // Each start begins with nothing said by the server.
  status = { ...ended, needsSignIn: false };
  await readSignIn();
  status = ended;
  await readSignIn();
  expect(signInNoticeDue()).toBe(false);
  status = { ...ended, needsSignIn: false, lastSync: 9 };
  await readSignIn();
  status = ended;
  await readSignIn();
  expect(signInNoticeDue()).toBe(true);
});

it("a_child_and_a_device_without_an_account_are_told_nothing", async () => {
  status = ended;
  await readSignIn();
  kids = true;
  expect([signInEnded(), signInNoticeDue()]).toEqual([false, false]);
  kids = false;
  status = { ...ended, email: null };
  await readSignIn();
  expect(signInEnded()).toBe(false);
});
