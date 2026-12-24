// @vitest-environment happy-dom
// Subtitle shifts always start at the cue's own written times. A track finishing its load after
// an adjustment, or another adjustment on top, must never shift the same cue twice.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

beforeEach(() => {
  vi.spyOn(HTMLMediaElement.prototype, "play").mockResolvedValue(undefined);
  vi.spyOn(HTMLMediaElement.prototype, "load").mockReturnValue(undefined);
  vi.spyOn(URL, "createObjectURL").mockReturnValue("blob:mock-subtitle");
  vi.spyOn(URL, "revokeObjectURL").mockReturnValue(undefined);
});

afterEach(() => {
  vi.restoreAllMocks();
  vi.resetModules();
});

describe("subtitle cue timing", () => {
  it("keeps original+delay through repeated adjustments and late track loads", async () => {
    const { playerWorker, webPlay, webSet } = await import("./webPlayer");
    playerWorker(async (cmd) => cmd === "web_subtitles" ? [
      { lang: "por", title: "Portuguese", select: true, vtt: "WEBVTT" },
      { lang: "eng", title: "English", select: false, vtt: "WEBVTT" },
    ] : null);
    await webPlay({ url: "https://films.example/a.mp4", sources: [], subtitles: [], behaviorHints: { notWebReady: false } }, null, "movie", "tt1");
    await vi.waitFor(() => expect(document.querySelectorAll("track")).toHaveLength(2));
    const v = document.querySelector("video")!;
    const cues = [{ start: 10, end: 12 }, { start: 20, end: 22 }];
    const tracks = [...v.querySelectorAll("track")].map((el, index) => ({
      el,
      cues: [cues[index]].map(({ start, end }) => ({ startTime: start, endTime: end })),
      mode: "disabled",
    }));
    Object.defineProperty(v, "textTracks", { value: Object.assign(tracks, { addEventListener() {}, removeEventListener() {} }), configurable: true });
    for (const track of tracks) Object.defineProperty(track.el, "track", { value: track, configurable: true });
    await webSet("sub-delay", "0.1");
    await webSet("sub-delay", "0.3");
    for (const track of v.querySelectorAll("track")) track.dispatchEvent(new Event("load"));
    await webSet("sub-delay", "0.3");
    expect(tracks.map((track) => track.cues.map((cue) => ({ startTime: cue.startTime, endTime: cue.endTime })))).toEqual([
      [{ startTime: 10.3, endTime: 12.3 }],
      [{ startTime: 20.3, endTime: 22.3 }],
    ]);
  });
});
