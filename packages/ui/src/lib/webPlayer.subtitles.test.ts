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

const film = (subtitles: { url: string; lang: string }[] = []) => ({ url: "https://films.example/a.mp4", sources: [], subtitles, behaviorHints: { notWebReady: false } });
const portuguese = { lang: "por", title: "Portuguese", select: true, vtt: "WEBVTT" };

/** The player with a worker whose `web_subtitles` gives what `answer` says, each by itself, as the
 * core does. Nothing at all while it is still waiting. */
async function player(answer: (args: { videoId: string | null }) => unknown[] | Promise<unknown[]>) {
  const { playerWorker, webPlay, webSet } = await import("./webPlayer");
  const { emitWeb, webListen } = await import("./webEvents");
  const lists: { lang: string; selected: boolean }[][] = [];
  await webListen<{ name?: string; value?: unknown }>("player", ({ payload }) => {
    if (payload.name === "track-list") lists.push(payload.value as (typeof lists)[number]);
  });
  playerWorker(async (cmd, args) => {
    if (cmd !== "web_subtitles") return null;
    const { channel, videoId } = args as { channel: string; videoId: string | null };
    const list = await answer({ videoId });
    for (const subtitle of list) emitWeb("subtitles", { channel, subtitle });
    return list.length;
  });
  return { webPlay, webSet, lists };
}

/** happy-dom keeps no mode on a track: each element gets one that does. */
function tracksWithModes() {
  const modes = new WeakMap<object, { mode: string; cues: null }>();
  Object.defineProperty(HTMLTrackElement.prototype, "track", {
    configurable: true,
    get() {
      if (!modes.has(this)) modes.set(this, { mode: "disabled", cues: null });
      return modes.get(this);
    },
  });
}

describe("subtitle cue timing", () => {
  it("keeps original+delay through repeated adjustments and late track loads", async () => {
    const { webPlay, webSet } = await player(() => [portuguese, { lang: "eng", title: "English", select: false, vtt: "WEBVTT" }]);
    await webPlay(film(), null, "movie", "tt1");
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

describe("subtitles still downloading", () => {
  // R-PLAY-10: what the person picks wins over what Tutio would have put on.
  it("stay off when they arrive after Off was picked", async () => {
    tracksWithModes();
    let arrive!: (subtitles: unknown[]) => void;
    const late = new Promise<unknown[]>((resolve) => (arrive = resolve));
    const { webPlay, webSet, lists } = await player(() => late);
    await webPlay(film(), null, "movie", "tt1");
    await webSet("sid", "no");
    arrive([portuguese]);
    await vi.waitFor(() => expect(lists.at(-1)).toHaveLength(1));
    expect(lists.at(-1)![0].selected).toBe(false);
  });

  it("don't keep the source's own waiting, nor switch it off as they come", async () => {
    tracksWithModes();
    let answer!: (subtitles: unknown[]) => void;
    const addons = new Promise<unknown[]>((resolve) => (answer = resolve));
    const { webPlay, lists } = await player(({ videoId }) => (videoId ? addons : [{ ...portuguese, lang: "pob" }]));
    await webPlay(film([{ url: "https://films.example/a.srt", lang: "pob" }]), null, "movie", "tt1");
    await vi.waitFor(() => expect(lists.at(-1)?.map((t) => [t.lang, t.selected])).toEqual([["pob", true]]));
    answer([portuguese]);
    await vi.waitFor(() => expect(lists.at(-1)).toHaveLength(2));
    expect(lists.at(-1)!.map((t) => [t.lang, t.selected])).toEqual([["pob", true], ["por", false]]);
  });
});
