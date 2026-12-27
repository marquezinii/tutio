// @vitest-environment happy-dom
import { afterEach, beforeEach, expect, it, vi } from "vitest";

// What a person does in the browser goes up a few seconds later (R-SYNC-1): a tab that closes
// waits for nothing, so the next two-minute sync may never come.

let asked: string[] = [];
let refuse = false;

/** The worker with the database: opens at once, answers everything. */
class Backend {
  onmessage: (e: { data: unknown }) => void = () => {};
  postMessage(m: { type: string; id: number; cmd: string }) {
    if (m.type === "start") return void queueMicrotask(() => this.onmessage({ data: { type: "ready" } }));
    asked.push(m.cmd);
    queueMicrotask(() => this.onmessage({ data: { type: "result", id: m.id, ok: !refuse, value: "null", error: "main_only" } }));
  }
  terminate() {}
}

const place = { videoId: "tt1", metaId: "tt1", metaType: "movie", name: "One", positionSecs: 60, durationSecs: 600, updatedAt: 0 };
const film = { metaId: "tt1", metaType: "movie", name: "One", poster: null };
const syncs = () => asked.filter((c) => c === "sync_background").length;
let web: typeof import("./web.svelte");

beforeEach(async () => {
  vi.useFakeTimers();
  vi.resetModules();
  vi.stubGlobal("Worker", Backend);
  refuse = false;
  web = await import("./web.svelte");
  // Past the sync of the opening, before the next one two minutes later.
  await web.webInvoke("library_list");
  await vi.advanceTimersByTimeAsync(3500);
  asked = [];
});

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

it("a_change_goes_up_a_few_seconds_later", async () => {
  await web.webInvoke("library_add", film);
  expect(syncs()).toBe(0);
  await vi.advanceTimersByTimeAsync(5000);
  expect(asked).toEqual(["library_add", "sync_background"]);
});

it("so_do_a_title_taken_out_of_the_history_and_a_list_brought_in", async () => {
  await web.webInvoke("forget_title", { uid: "a", metaId: "tt1" });
  await vi.advanceTimersByTimeAsync(5000);
  await web.webInvoke("import_watchlist", { uid: "a", items: [] });
  await vi.advanceTimersByTimeAsync(5000);
  expect(asked).toEqual(["forget_title", "sync_background", "import_watchlist", "sync_background"]);
});

it("a_burst_of_changes_goes_up_once_and_does_not_put_it_off", async () => {
  for (let i = 0; i < 6; i++) {
    await web.webInvoke("watched_set", { items: [], seen: true });
    await vi.advanceTimersByTimeAsync(1000);
  }
  expect(syncs()).toBe(1);
  // What came after it goes in another one.
  await vi.advanceTimersByTimeAsync(5000);
  expect(syncs()).toBe(2);
});

it("a_film_paused_goes_up_and_one_playing_waits_its_turn", async () => {
  await web.webInvoke("progress_save", { progress: place, playback: "playing" });
  await vi.advanceTimersByTimeAsync(10_000);
  expect(syncs()).toBe(0);
  await web.webInvoke("progress_save", { progress: place, playback: "paused" });
  await vi.advanceTimersByTimeAsync(5000);
  expect(syncs()).toBe(1);
});

it("erasing_the_time_watched_goes_up_and_more_of_it_waits_its_turn", async () => {
  await web.webInvoke("viewing_add", { title: { metaId: "news", metaType: "tv", name: "News" }, played: { secs: 10, utcOffset: 0 } });
  await vi.advanceTimersByTimeAsync(10_000);
  expect(syncs()).toBe(0);
  await web.webInvoke("viewing_erase");
  await vi.advanceTimersByTimeAsync(5000);
  expect(syncs()).toBe(1);
});

it("a_sync_sent_meanwhile_took_it_along", async () => {
  await web.webInvoke("library_add", film);
  await web.webInvoke("sync_now");
  // Leaving the player: the place it stopped at, and a sync right behind it.
  const saved = web.webInvoke("progress_save", { progress: place, playback: "stopped" });
  const sent = web.askWorker("sync_background", {});
  await Promise.all([saved, sent]);
  await vi.advanceTimersByTimeAsync(10_000);
  expect(asked).toEqual(["library_add", "sync_now", "progress_save", "sync_background"]);
});

it("an_addon_that_finished_installing_after_a_sync_was_sent_still_goes_up", async () => {
  const installing = web.webInvoke("addon_install", { url: "https://a.example/manifest.json" });
  const sent = web.askWorker("sync_background", {});
  await Promise.all([installing, sent]);
  await vi.advanceTimersByTimeAsync(5000);
  expect(asked).toEqual(["addon_install", "sync_background", "sync_background"]);
});

it("what_changes_nothing_on_the_account_starts_none", async () => {
  await web.webInvoke("library_list");
  await web.webInvoke("setting_set", { key: "calm", value: "1" });
  await web.webInvoke("taste_unmark", { metaId: "tt1" });
  refuse = true;
  await expect(web.webInvoke("profile_delete", { id: 2 })).rejects.toBe("main_only");
  await vi.advanceTimersByTimeAsync(10_000);
  expect(syncs()).toBe(0);
});
