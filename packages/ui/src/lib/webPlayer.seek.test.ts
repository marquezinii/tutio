// @vitest-environment happy-dom
// Jumping in the browser's player: where the page is told the film is, before anything plays
// there. A source can break on the jump (one whose sound changes shape after its opening does,
// in every Chromium), and the next one must start where the person went, not where they were.
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { PlayerEvent, Stream } from "./types";
import { webListen } from "./webEvents";
import { playerWorker, webCommand, webPlay } from "./webPlayer";

const events: PlayerEvent[] = [];
await webListen<PlayerEvent>("player", (e) => void events.push(e.payload));
const values = (name: string) => events.flatMap((e) => (e.type === "property" && e.name === name ? [e.value] : []));

const ranges = (end: number) => ({ length: 1, start: () => 0, end: () => end });

/** Plays a film of `duration` seconds whose server lets it be entered up to `seekable`. */
async function play(o: { resumeAt?: number; duration?: number; seekable?: number } = {}) {
  const { resumeAt = null, duration = 6000 } = o;
  const seekable = o.seekable ?? duration;
  await webPlay({ url: "https://films.example/a.mp4", behaviorHints: {} } as Stream, resumeAt, "movie", "tt1");
  const v = document.querySelector("video")!;
  const own = (name: string, value: unknown) => Object.defineProperty(v, name, { value, writable: true, configurable: true });
  own("duration", duration);
  own("seekable", ranges(seekable));
  own("readyState", 4);
  own("currentTime", resumeAt ?? 0);
  v.dispatchEvent(new Event("loadedmetadata"));
  return v;
}

beforeEach(() => {
  events.length = 0;
  playerWorker(async (cmd) => (cmd === "web_subtitles" ? [] : null));
  vi.stubGlobal("MediaError", { MEDIA_ERR_NETWORK: 2, MEDIA_ERR_DECODE: 3, MEDIA_ERR_SRC_NOT_SUPPORTED: 4 });
  vi.spyOn(HTMLMediaElement.prototype, "play").mockResolvedValue(undefined);
  vi.spyOn(HTMLMediaElement.prototype, "load").mockReturnValue(undefined);
});

describe("jumping in the browser's player", () => {
  it("says where the film went before the source answers, so a broken one leaves the place", async () => {
    const v = await play();
    webCommand(["seek", "3078", "absolute"]);
    v.dispatchEvent(new Event("seeking"));
    Object.defineProperty(v, "error", { value: { code: 3, message: "decode" }, configurable: true });
    v.dispatchEvent(new Event("error"));
    const told = events.findIndex((e) => e.type === "property" && e.name === "time-pos" && e.value === 3078);
    const broke = events.findIndex((e) => e.type === "endFile");
    expect(told).toBeGreaterThanOrEqual(0);
    expect(broke).toBeGreaterThan(told);
  });

  it("drops a jump the server can't serve instead of starting the film over", async () => {
    const v = await play({ seekable: 0 });
    v.currentTime = 40;
    webCommand(["seek", "3078", "absolute"]);
    expect(v.currentTime).toBe(40);
    expect(values("seek-refused")).toEqual([true]);
  });

  it("says so when it can't start where the film was left", async () => {
    await play({ resumeAt: 1200, seekable: 0 });
    expect(values("seek-refused")).toEqual([true]);
    events.length = 0;
    await play({ resumeAt: 1200 });
    await play({ seekable: 0 });
    expect(values("seek-refused")).toEqual([]);
  });
});
