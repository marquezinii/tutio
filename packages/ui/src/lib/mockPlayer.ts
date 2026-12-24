// Dev-only stand-in for the video player (mpv on desktop, the plugin on Android), so the player
// screen and its controls can be reviewed and tested in a plain browser. It "plays" a silent
// 42-minute title: the clock runs, pause/seek/volume/tracks answer like the real engine, by the
// same "player" events. Never bundled in production builds (only `mock.ts` imports it).
import type { Chapter, PlaybackInfo, PlayerEvent, SkipSegment } from "./types";



type Listener = (e: PlayerEvent) => void;
const listeners = new Set<Listener>();

const LENGTH = 42 * 60;
const state = { time: 0, paused: false, volume: 100, muted: false, aid: 1, sid: 2 as number | "no" };
let clock: ReturnType<typeof setInterval> | undefined;
let loadTimer: ReturnType<typeof setTimeout> | undefined;
let pictureTimer: ReturnType<typeof setTimeout> | undefined;
let stalled = false;
const test = { prepare: 0, resumes: [] as (number | null)[] };

const emit = (e: PlayerEvent) => listeners.forEach((l) => l(e));
const prop = (name: string, value: unknown) => {
  if (name === "time-pos" && typeof value === "number") state.time = value;
  emit({ type: "property", name, value });
};

// A recap, the opening and the credits, as chapters (mpv's `chapter-list`).
const CHAPTERS: Chapter[] = [
  { title: "Recap", time: 0 },
  { title: "Opening", time: 20 },
  { title: "Part A", time: 110 },
  { title: "Credits", time: LENGTH - 120 },
];

/**
 * Stand-in for `skip_segments` (crates/tutio-core/src/skip.rs, whose rules are tested there):
 * each chapter named after a part, up to the next one.
 */
export function mockSkipSegments(chapters: Chapter[], duration: number): SkipSegment[] {
  const kinds: Record<string, SkipSegment["kind"]> = { Recap: "recap", Opening: "intro", Credits: "credits" };
  return chapters.flatMap((c, i) => {
    const kind = kinds[c.title ?? ""];
    return kind ? [{ kind, start: c.time, end: chapters[i + 1]?.time ?? duration }] : [];
  });
}

function tracks() {
  return [
    { id: 1, type: "audio", lang: "eng", title: "English 5.1", selected: state.aid === 1 },
    { id: 2, type: "audio", lang: "por", title: "Português", selected: state.aid === 2 },
    { id: 3, type: "audio", lang: "pt-BR", title: "Português (Brasil)", selected: state.aid === 3 },
    { id: 1, type: "sub", lang: "eng", selected: state.sid === 1 },
    { id: 2, type: "sub", lang: "por", selected: state.sid === 2 },
    { id: 3, type: "sub", lang: "spa", selected: state.sid === 3 },
  ];
}

export function mockListen(cb: (e: { event: string; id: number; payload: unknown }) => void): () => void {
  const l: Listener = (payload) => cb({ event: "player", id: 0, payload });
  listeners.add(l);
  return () => listeners.delete(l);
}

// keep-open: at the end the engine stays on the last frame and says so (and unsays it when
// sent back).
let atEnd = false;
function reportEnd() {
  const end = state.time >= LENGTH;
  if (end !== atEnd) prop("eof-reached", (atEnd = end));
}

function tick() {
  if (state.paused || atEnd || stalled) return;
  state.time = Math.min(LENGTH, state.time + 1);
  prop("time-pos", state.time);
  prop("demuxer-cache-time", Math.min(LENGTH, state.time + 240));
  reportEnd();
}

export async function mockPlay(resumeAt: number | null): Promise<PlaybackInfo> {
  mockStop();
  stalled = false;
  test.prepare++;
  test.resumes.push(resumeAt);
  await new Promise((r) => setTimeout(r, 900));
  state.time = resumeAt ?? 0;
  state.paused = false;
  atEnd = false;
  // Like the real engine, the file's events come after `play` has answered.
  loadTimer = setTimeout(started, 50);
  return { url: "https://example.invalid/preview.mkv" };
}

function started() {
  emit({ type: "fileLoaded" });
  prop("duration", LENGTH);
  prop("track-list", tracks());
  prop("chapter-list", CHAPTERS);
  prop("volume", state.volume);
  prop("mute", state.muted);
  prop("pause", false);
  // Two moving positions count as a picture, like a real stream's first frames.
  prop("time-pos", state.time);
  pictureTimer = setTimeout(() => {
    emit({ type: "playbackRestart" });
    tick();
  }, 300);
  clock = setInterval(tick, 1000);
}

/** The link playing drops, as a dead stream would: `tutioMock.fail()` in the browser console. */
function mockFail() {
  mockStop();
  emit({ type: "endFile", reason: "error", error: "connection lost (mock)" });
}

/** Buffering, a late track list and a resume, as the real engines report them. No real source URL
 * appears in this test-only state: the title and its seconds are all the tests need. */
function mockStall() {
  stalled = true;
  prop("paused-for-cache", true);
}
function mockResume() {
  stalled = false;
  prop("paused-for-cache", false);
  tick();
}
function mockLateTracks() {
  prop("track-list", tracks());
}
const mockApi = {
  fail: mockFail,
  stall: mockStall,
  resume: mockResume,
  tracks: mockLateTracks,
  snapshot: () => ({ ...test, time: state.time }),
};
const globalMock = globalThis as { tutioMock?: object };
Object.assign((globalMock.tutioMock ??= {}), mockApi);
if (typeof location !== "undefined" && new URLSearchParams(location.search).has("stall")) {
  setTimeout(mockStall, 2000);
}

export function mockStop() {
  clearInterval(clock);
  clearTimeout(loadTimer);
  clearTimeout(pictureTimer);
  clock = undefined;
}

export function mockCommand(args: string[]) {
  const [cmd, a, b] = args;
  if (cmd === "cycle" && a === "pause") mockSet("pause", String(!state.paused));
  else if (cmd === "cycle" && a === "mute") mockSet("mute", String(!state.muted));
  else if (cmd === "seek") {
    const n = Number(a);
    let to = n;
    if (b === "relative") to = state.time + n;
    else if (b === "absolute-percent") to = (LENGTH * n) / 100;
    state.time = Math.min(LENGTH, Math.max(0, to));
    prop("time-pos", state.time);
    reportEnd();
  }
}

export function mockSet(name: string, value: string) {
  switch (name) {
    case "pause":
      state.paused = value === "true";
      prop("pause", state.paused);
      break;
    case "mute":
      state.muted = value === "true";
      prop("mute", state.muted);
      break;
    case "volume":
      state.volume = Number(value);
      prop("volume", state.volume);
      break;
    case "aid":
      state.aid = Number(value);
      prop("track-list", tracks());
      break;
    case "sid":
      state.sid = value === "no" ? "no" : Number(value);
      prop("track-list", tracks());
      break;
    // Nothing to report: the sound has no state of its own to show (the page keeps the mode).
    case "sound-mode":
      if (!["original", "voices", "night"].includes(value)) throw "player_command_refused";
      break;
  }
}
