// Dev-only stand-in for the video player (mpv on desktop, the plugin on Android), so the player
// screen and its controls can be reviewed and tested in a plain browser. It "plays" a silent
// 42-minute title: the clock runs, pause/seek/volume/tracks answer like the real engine, by the
// same "player" events. Never bundled in production builds (only `mock.ts` imports it).
import type { PlayerStat } from "./commands";
import type { FilmHdr } from "./hdr";
import type { BufferAsk } from "./player/buffer";
import type { Chapter, PlaybackInfo, PlayerEvent, SkipSegment, Stream } from "./types";

type Listener = (e: PlayerEvent) => void;
const listeners = new Set<Listener>();

const LENGTH = 42 * 60;
const state = { time: 0, paused: false, volume: 100, muted: false, aid: 1, sid: 2 as number | "no" };
let clock: ReturnType<typeof setInterval> | undefined;
let opening: ReturnType<typeof setTimeout>[] = [];
// The files asked for so far, each by where it was to start; the last one is playing.
const starts: (number | null)[] = [];
// The source stopped sending: the film stands still until it does again.
let dry = false;
// It does send, this many seconds of film a second, and how far that got.
let sends = 0;
let arrived: number | null = null;
// The files asked for from now on never show a picture, like a dead source.
let dead = false;
// Where what is loaded of the film ends, once nothing more comes.
let loadedTo: number | null = null;
// The next files start over wherever they are asked to, like a server that only sends them whole.
let whole = 0;
// Each time the sources were asked for: to open one now, or for who could take over later.
const asked: ("now" | "ahead")[] = [];
// What the page said of the sources it left.
const reports: string[] = [];
// Nothing answers out there, though the device says that it is online.
let silent = false;
// The sources there are, each by the height of its picture.
let heights = [1080, 720];
// The sources opened behind the film playing, in order.
const ahead: string[] = [];
// How often the player was let go of.
let stops = 0;
// How much of the film the page asked to keep loaded, in order.
const buffers: BufferAsk[] = [];
// The film's HDR, as the app last said it.
let hdr: FilmHdr | null = null;
// What the torrent engine was told about the torrent playing, in order.
const torrent: ("rest" | "resume")[] = [];

const emit = (e: PlayerEvent) => listeners.forEach((l) => l(e));
const prop = (name: string, value: unknown) => emit({ type: "property", name, value });

// A recap, the opening and the credits, as chapters (mpv's `chapter-list`).
const CHAPTERS: Chapter[] = [
  { title: "Recap", time: 0 },
  { title: "Opening", time: 20 },
  { title: "Part A", time: 110 },
  { title: "Credits", time: LENGTH - 120 },
];

/**
 * Stand-in for `skip_segments` (crates/tutio-core/src/skip.rs, whose rules are tested there):
 * each chapter named after a part, up to the next one. A film has a scene in its credits.
 */
export function mockSkipSegments(kind: string, chapters: Chapter[], duration: number): SkipSegment[] {
  const kinds: Record<string, SkipSegment["kind"]> = { Recap: "recap", Opening: "intro", Credits: "credits" };
  return chapters.flatMap((c, i): SkipSegment[] => {
    const part = kinds[c.title ?? ""];
    if (!part) return [];
    const own = { kind: part, start: c.time, end: chapters[i + 1]?.time ?? duration, sure: true };
    if (part !== "credits" || kind !== "movie") return [own];
    const scene: SkipSegment = { kind: "scene", start: duration - 50, end: duration - 15, sure: false };
    return [{ ...own, end: scene.start }, scene, { ...own, start: scene.end }];
  });
}

// Two releases of the title, taking turns: the same dubs under other numbers, codes and names.
const AUDIO = [
  [["eng", "English 5.1"], ["por", "Português"], ["pt-BR", "Português (Brasil)"]],
  [["por", "Dublado"], ["en", "Original"]],
];

function tracks() {
  const audio = AUDIO[(starts.length + 1) % 2];
  return [
    ...audio.map(([lang, title], i) => ({ id: i + 1, type: "audio", lang, title, selected: state.aid === i + 1 })),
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

// keep-open: at the end the engine stays on the last frame, paused, and says so (sent back,
// it unsays the end and stays paused).
let atEnd = false;
function reportEnd() {
  const end = state.time >= LENGTH;
  if (end === atEnd) return;
  if (end) prop("pause", (state.paused = true));
  prop("eof-reached", (atEnd = end));
}

function tick() {
  if (dry && arrived !== null) prop("demuxer-cache-time", (arrived += sends));
  if (state.paused || atEnd || dry) return;
  state.time = Math.min(LENGTH, state.time + 1);
  prop("time-pos", state.time);
  prop("demuxer-cache-time", loadedTo ?? Math.min(LENGTH, state.time + 240));
  reportEnd();
}

export async function mockPlay(resumeAt: number | null): Promise<PlaybackInfo> {
  mockStop();
  starts.push(resumeAt);
  await new Promise((r) => setTimeout(r, 900));
  state.time = whole > 0 ? 0 : (resumeAt ?? 0);
  whole--;
  state.aid = 1;
  state.paused = false;
  atEnd = false;
  // Like the real engine, the file's events come after `play` has answered.
  opening = dead ? [] : [setTimeout(started, 50)];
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
  opening.push(setTimeout(() => {
    emit({ type: "playbackRestart" });
    tick();
  }, 300));
  clock = setInterval(tick, 1000);
}

/** The source stops sending, or sends again: like the engines, it is said once, as it changes. The
 * last bit of film shown is told after that: Android's position is read twice a second. `rate`: how
 * many seconds of film it still sends a second. Answers where the film stands. */
function mockWait(on: boolean, rate = 0) {
  dry = on;
  sends = rate;
  // It played all there was.
  if (on) prop("demuxer-cache-time", state.time + 0.4);
  prop("paused-for-cache", on);
  if (on) prop("time-pos", (state.time += 0.4));
  arrived = on && rate ? state.time : null;
  return state.time;
}

/** The link playing drops, as a dead stream would. Answers where the film was. */
function mockFail() {
  mockStop();
  emit({ type: "endFile", reason: "error", error: "connection lost (mock)" });
  return state.time;
}
/** What a test, or the browser's console, can make of the film playing: `tutioMock.fail()`. */
const controls = {
  fail: mockFail,
  wait: mockWait,
  /** The sources opened from now on never show a picture. */
  dead: () => void (dead = true),
  /** The connection ends the film here, which mpv takes for the end of the file: it pauses itself on
   * the last frame, and says so before it says that it is the end. */
  cutShort: () => {
    clearInterval(clock);
    prop("pause", (state.paused = true));
    prop("eof-reached", true);
    return state.time;
  },
  /** Nothing more comes than the next `secs` of the film, which plays on. */
  runsOut: (secs: number) => void (loadedTo = state.time + secs),
  /** This device can't keep up with the picture, of so many lines. */
  tooHeavy: (lines: number) => prop("decoder-overwhelmed", { lines, codec: "hevc", sure: true }),
  /** The film is in HDR (or not, `null`), and what the screen makes of it. */
  hdr: (told: FilmHdr | null) => prop("hdr", (hdr = told)),
  /** The screen went to this rate for the film. */
  screenRate: (hertz: number) => prop("screen-rate", hertz),
  /** The sources there are from now on, best first. */
  sources: (...of: number[]) => void (heights = of),
  /** Nothing answers any more, or everything again. */
  silent: (on: boolean) => void (silent = on),
  /** The next `n` sources play from their start only. */
  startsOver: (n: number) => void (whole = n),
  /** The list of tracks comes again, as it does when subtitles arrive. */
  tracks: () => prop("track-list", tracks()),
  now: () => ({ starts: [...starts], time: state.time, torrent: [...torrent], asked: [...asked], reports: [...reports], stops, buffers: [...buffers], ahead: [...ahead] }),
};
export type MockControls = typeof controls;
(globalThis as { tutioMock?: unknown }).tutioMock = controls;

/** The technical panel's numbers: a few of what mpv says, one of them on the move. */
export const mockStats = (): PlayerStat[] =>
  Object.entries({
    "mpv-version": "mpv v0.42.0",
    "file-format": "mkv",
    "current-tracks/video/codec": "hevc",
    "current-tracks/video/codec-profile": "Main 10",
    "video-params/w": "3840",
    "video-params/h": "2160",
    "video-params/primaries": "bt.2020",
    "video-params/gamma": "pq",
    "video-params/hw-pixelformat": "p010",
    "video-target-params/primaries": "bt.709",
    "video-target-params/gamma": "srgb",
    "container-fps": "23.976025",
    "video-bitrate": "24312000",
    "hwdec-current": "d3d11va",
    "display-fps": "60",
    "frame-drop-count": "0",
    "current-tracks/audio/codec": "eac3",
    "audio-params/hr-channels": "5.1(side)",
    "audio-params/samplerate": "48000",
    "audio-bitrate": "640000",
    "audio-out-params/hr-channels": "stereo",
    "audio-out-params/samplerate": "48000",
    avsync: "0.0004",
    "cache-speed": String(4e6 + 2e6 * Math.sin(state.time)),
    "demuxer-cache-duration": String((loadedTo ?? state.time + 240) - state.time),
  }).map(([name, value]) => ({ name, value }));

export const mockTorrent = (told: (typeof torrent)[number]) => void torrent.push(told);

export function mockStop() {
  clearInterval(clock);
  clock = undefined;
  opening.forEach(clearTimeout);
  dry = false;
  loadedTo = arrived = null;
}

export function mockPreload(stream: Stream | null, videoId: string): boolean {
  if (stream) ahead.push(`${videoId} ${stream.url ?? stream.infoHash}`);
  return !!stream;
}
export const mockAsked = (ahead: boolean) => void asked.push(ahead ? "ahead" : "now");
export const mockReported = (outcome: string) => void reports.push(outcome);
export const mockAnswers = () => !silent;
export const mockHeights = () => heights;
export function mockLetGo() {
  stops++;
  mockStop();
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
      state.paused = value === "true" || value === "yes";
      prop("pause", state.paused);
      break;
    case "mute":
      state.muted = value === "true" || value === "yes";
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
    case "buffer":
      buffers.push(JSON.parse(value) as BufferAsk);
      break;
    case "smart-hdr":
      if (hdr) prop("hdr", (hdr = { ...hdr, offer: false, shown: value === "yes" }));
      break;
    // Nothing to report: the sound has no state of its own to show (the page keeps the mode).
    case "sound-mode":
      if (!["original", "voices", "even", "night"].includes(value)) throw "player_command_refused";
      break;
  }
}
