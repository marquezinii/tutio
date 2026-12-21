// Tutio in the browser's player: a `<video>` behind the player screen, driven with the same
// commands and reporting the same "player" events as mpv in the desktop app (mockPlayer.ts
// shows the vocabulary), so routes/player works unchanged. Which sources it gets is the core's
// rule (`tutio_core::autopick::browser_playable`); a source that still fails here (a codec the
// labels didn't name) ends with an error and the player moves on, as with any broken source.
//
// Subtitles come from the worker already as WebVTT (`web_subtitles`) and go on as text tracks.
// HLS plays natively where the browser can (Safari), else through hls.js, loaded only then.
// The `<video>` carries no `crossorigin`: video hosts rarely send CORS headers.
import { emitWeb } from "./webEvents";
import type { PlaybackInfo, PlayerEvent, Stream } from "./types";

type Ask = (cmd: string, args: unknown) => Promise<unknown>;
type Hls = import("hls.js").default;

interface WebSubtitle {
  lang: string;
  title: string;
  select: boolean;
  vtt: string;
}

/** How the page reaches the worker (set by web.svelte.ts). */
let ask: Ask = () => Promise.reject(new Error("worker not ready"));
export function playerWorker(fn: Ask) {
  ask = fn;
}

const emit = (e: PlayerEvent) => emitWeb("player", e);
const prop = (name: string, value: unknown) => emit({ type: "property", name, value });

let video: HTMLVideoElement | null = null;
let hls: Hls | null = null;
/** Bumped by every play and stop: a late answer about an older title is dropped. */
let generation = 0;
let subs: { track: HTMLTrackElement; lang: string; title: string; url: string }[] = [];
/** Each cue's own times, before a subtitle delay moved it. */
const cueTimes = new WeakMap<VTTCue, [number, number]>();
let startingVolumeSet = false;
let atEnd = false;
let shownPicture = false;
/** Where this title was asked to start (0: its beginning). */
let startAt = 0;

/** Whether this browser plays HLS: natively, or with Media Source Extensions (hls.js). */
export function hlsPlayable(): boolean {
  const v = document.createElement("video");
  if (v.canPlayType("application/vnd.apple.mpegurl")) return true;
  return typeof MediaSource !== "undefined" && MediaSource.isTypeSupported('video/mp4; codecs="avc1.42E01E,mp4a.40.2"');
}

/** What this browser's `<video>` decodes (`tutio_core::autopick::BrowserCaps`). */
export function measureCaps() {
  const v = document.createElement("video");
  const can = (type: string) => v.canPlayType(type) !== "";
  return {
    hevc: can('video/mp4; codecs="hvc1.1.6.L93.B0"') || can('video/mp4; codecs="hev1.1.6.L93.B0"'),
    av1: can('video/mp4; codecs="av01.0.05M.08"'),
    ac3: can('audio/mp4; codecs="ac-3"'),
    eac3: can('audio/mp4; codecs="ec-3"'),
    hls: hlsPlayable(),
  };
}

function element(): HTMLVideoElement {
  if (video) return video;
  const v = document.createElement("video");
  v.className = "web-player";
  v.playsInline = true;
  v.preload = "auto";
  Object.assign(v.style, {
    position: "fixed",
    inset: "0",
    width: "100%",
    height: "100%",
    zIndex: "-1",
    background: "#000",
    objectFit: "contain",
  });
  const mine = () => v.dataset.generation === String(generation);
  v.addEventListener("loadedmetadata", () => {
    if (!mine()) return;
    emit({ type: "fileLoaded" });
    prop("duration", Number.isFinite(v.duration) ? v.duration : 0);
    prop("track-list", trackList());
    prop("volume", Math.round(v.volume * 100));
    prop("mute", v.muted);
    prop("pip-available", !!document.pictureInPictureEnabled);
    // Asked to start in the middle of a file whose server only sends it whole: it would start
    // over. The page decides (the next source, in automatic mode).
    if (startAt && !canJump(v)) prop("seek-refused", true);
  });
  v.addEventListener("durationchange", () => mine() && Number.isFinite(v.duration) && prop("duration", v.duration));
  v.addEventListener("timeupdate", () => {
    if (!mine()) return;
    prop("time-pos", v.currentTime);
    prop("demuxer-cache-time", bufferedEnd(v));
  });
  v.addEventListener("progress", () => mine() && prop("demuxer-cache-time", bufferedEnd(v)));
  v.addEventListener("playing", () => {
    if (!mine()) return;
    prop("paused-for-cache", false);
    // The first picture, and every restart after a seek (mpv's playback-restart).
    shownPicture = true;
    emit({ type: "playbackRestart" });
  });
  v.addEventListener("seeked", () => mine() && shownPicture && emit({ type: "playbackRestart" }));
  v.addEventListener("waiting", () => mine() && prop("paused-for-cache", true));
  v.addEventListener("pause", () => mine() && !v.ended && prop("pause", true));
  v.addEventListener("play", () => mine() && prop("pause", false));
  v.addEventListener("volumechange", () => {
    if (!mine()) return;
    prop("volume", Math.round(v.volume * 100));
    prop("mute", v.muted);
  });
  v.addEventListener("ended", () => {
    if (!mine()) return;
    atEnd = true;
    prop("eof-reached", true);
  });
  v.addEventListener("seeking", () => {
    if (!mine()) return;
    // The place asked for, at once (as mpv does): if the source breaks on the jump, the next
    // one starts there and not where the film was before.
    prop("time-pos", v.currentTime);
    if (atEnd && v.currentTime < v.duration - 0.5) {
      atEnd = false;
      prop("eof-reached", false);
    }
  });
  v.addEventListener("error", () => {
    if (!mine() || !v.error) return;
    emit({ type: "endFile", reason: "error", error: mediaError(v.error) });
  });
  v.addEventListener("enterpictureinpicture", () => prop("pip", true));
  v.addEventListener("leavepictureinpicture", () => prop("pip", false));
  document.body.prepend(v);
  video = v;
  return v;
}

/** Whether the source can be entered anywhere. A server that ignores byte ranges leaves nothing
 * seekable but the start, and Chromium answers a jump by going back to 0. */
function canJump(v: HTMLVideoElement): boolean {
  if (hls || !Number.isFinite(v.duration)) return true;
  return v.seekable.length > 0 && v.seekable.end(v.seekable.length - 1) > 0;
}

function bufferedEnd(v: HTMLVideoElement): number {
  for (let i = 0; i < v.buffered.length; i++) {
    if (v.buffered.start(i) <= v.currentTime + 0.5 && v.currentTime <= v.buffered.end(i)) return v.buffered.end(i);
  }
  return v.currentTime;
}

function mediaError(e: MediaError): string {
  switch (e.code) {
    case MediaError.MEDIA_ERR_SRC_NOT_SUPPORTED:
      return "this browser can't play this format";
    case MediaError.MEDIA_ERR_DECODE:
      return "the video could not be decoded here";
    case MediaError.MEDIA_ERR_NETWORK:
      return "the connection to the source dropped";
    default:
      return e.message || "playback failed";
  }
}

function trackList() {
  const list: { id: number; type: string; lang?: string; title?: string; selected: boolean }[] = subs.map((s, i) => ({
    id: i + 1,
    type: "sub",
    lang: s.lang,
    title: s.title,
    selected: s.track.track.mode === "showing",
  }));
  return list;
}

const isPlaylist = (url: string) => {
  try {
    return new URL(url).pathname.toLowerCase().endsWith(".m3u8");
  } catch {
    return false;
  }
};

/** Clears what a title left: its source, its HLS session, its subtitles. */
function unload(v: HTMLVideoElement) {
  hls?.destroy();
  hls = null;
  for (const s of subs) {
    s.track.remove();
    URL.revokeObjectURL(s.url);
  }
  subs = [];
  atEnd = false;
  shownPicture = false;
  v.removeAttribute("src");
  v.load();
}

/** The player preferences Settings saved (the subset a `<video>` can follow). */
async function prefs(): Promise<Record<string, unknown>> {
  const raw = (await ask("setting_get", { key: "player" }).catch(() => null)) as string | null;
  try {
    return raw ? (JSON.parse(raw) as Record<string, unknown>) : {};
  } catch {
    return {};
  }
}

/** Settings' subtitle look, as the cues' style (mpv's sub-scale, sub-color, sub-style, sub-bold). */
function styleCues(p: Record<string, unknown>) {
  const scale = Math.min(2.5, Math.max(0.5, typeof p.subScale === "number" ? p.subScale : 1));
  const color = typeof p.subColor === "string" && /^#[0-9a-f]{6}$/i.test(p.subColor) ? p.subColor : "#FFFFFF";
  const look =
    p.subStyle === "box"
      ? "background: rgba(0,0,0,.7); text-shadow: none;"
      : p.subStyle === "shadow"
        ? "background: transparent; text-shadow: 3px 3px 4px rgba(0,0,0,.75);"
        : "background: transparent; text-shadow: 0 0 3px #000, 0 0 3px #000, 1px 1px 2px #000;";
  let tag = document.getElementById("web-player-cues");
  if (!tag) {
    tag = document.createElement("style");
    tag.id = "web-player-cues";
    document.head.append(tag);
  }
  tag.textContent = `video.web-player::cue { font-size: ${(scale * 1.6).toFixed(2)}rem; color: ${color}; font-weight: ${p.subBold ? 700 : 400}; ${look} }`;
}

/** Starts `stream`, at `resumeAt` seconds; the title's events follow as "player" events. */
export async function webPlay(stream: Stream, resumeAt: number | null, kind: string | null, videoId: string | null): Promise<PlaybackInfo> {
  const url = stream.url ?? "";
  if (!url) throw "no_playable_source";
  const v = element();
  unload(v);
  const mine = ++generation;
  v.dataset.generation = String(mine);
  startAt = resumeAt ?? 0;
  const p = await prefs();
  styleCues(p);
  // The starting volume applies once per session, like the apps; after that the one set in the
  // player carries on.
  if (!startingVolumeSet && typeof p.volume === "number") {
    startingVolumeSet = true;
    v.volume = Math.min(100, Math.max(0, p.volume)) / 100;
  }
  if (isPlaylist(url) && !v.canPlayType("application/vnd.apple.mpegurl")) {
    const Hls = (await import("hls.js")).default;
    if (mine !== generation) throw "cancelled";
    if (!Hls.isSupported()) throw "no_playable_source";
    // No worker: the page's CSP allows workers from this host only, not from blob: addresses.
    const h = new Hls({ enableWorker: false, startPosition: resumeAt ?? -1 });
    h.on(Hls.Events.ERROR, (_e, data) => {
      if (data.fatal && mine === generation) emit({ type: "endFile", reason: "error", error: data.details });
    });
    h.loadSource(url);
    h.attachMedia(v);
    hls = h;
  } else {
    v.src = url;
    if (resumeAt) v.currentTime = resumeAt;
  }
  start(v, mine);
  addSubtitles(stream, kind, videoId, mine);
  return { url, fileName: stream.behaviorHints.filename ?? null };
}

/** Plays; where the browser refuses sound before a click on this page, plays muted instead (the
 * player shows it muted, one tap brings the sound back). */
function start(v: HTMLVideoElement, mine: number) {
  v.play().catch((e: unknown) => {
    if (mine !== generation) return;
    if (e instanceof DOMException && e.name === "NotAllowedError") {
      v.muted = true;
      v.play().catch(() => {});
    }
  });
}

async function addSubtitles(stream: Stream, kind: string | null, videoId: string | null, mine: number) {
  const list = (await ask("web_subtitles", {
    kind,
    videoId,
    fileName: stream.behaviorHints.filename ?? null,
    streamSubtitles: stream.subtitles ?? [],
  }).catch(() => [])) as WebSubtitle[];
  const v = video;
  if (!v || mine !== generation || !list.length) return;
  for (const s of list) {
    const track = document.createElement("track");
    const url = URL.createObjectURL(new Blob([s.vtt], { type: "text/vtt" }));
    track.kind = "subtitles";
    track.label = s.title;
    track.srclang = s.lang.slice(0, 3);
    track.src = url;
    v.append(track);
    subs.push({ track, lang: s.lang, title: s.title, url });
  }
  // All hidden first (a browser may show the default one by itself), then the chosen one on.
  for (const s of subs) s.track.track.mode = "disabled";
  const chosen = list.findIndex((s) => s.select);
  if (chosen >= 0) subs[chosen].track.track.mode = "showing";
  prop("track-list", trackList());
}

/** Moves every cue of every subtitle by `delay` seconds from where it was written. */
function applySubDelay(delay: number) {
  for (const s of subs) {
    const cues = s.track.track.cues;
    if (!cues) continue;
    for (const cue of Array.from(cues) as VTTCue[]) {
      const own = cueTimes.get(cue) ?? [cue.startTime, cue.endTime];
      cueTimes.set(cue, own);
      cue.startTime = Math.max(0, own[0] + delay);
      cue.endTime = Math.max(0, own[1] + delay);
    }
  }
}

/** mpv's commands the player screen sends: pause and mute toggles, seeks. */
export function webCommand(args: string[]) {
  const v = video;
  if (!v) return;
  const [cmd, a, how] = args;
  if (cmd === "cycle" && a === "pause") {
    if (v.paused) start(v, generation);
    else v.pause();
  } else if (cmd === "cycle" && a === "mute") v.muted = !v.muted;
  else if (cmd === "seek" && v.readyState > 0 && !canJump(v)) prop("seek-refused", true);
  else if (cmd === "seek") v.currentTime = seekTarget(v.currentTime, Number.isFinite(v.duration) ? v.duration : 0, Number(a), how);
}

/** Where mpv's `seek <n> <how>` lands, from `now` in a video `length` seconds long (0: not known
 * yet), kept inside the video. */
export function seekTarget(now: number, length: number, n: number, how?: string): number {
  let to = n;
  if (how === "relative") to = now + n;
  else if (how === "absolute-percent") to = (length * n) / 100;
  return Math.max(0, length ? Math.min(length, to) : to);
}

/** mpv's properties the player screen sets. Others (brightness, margins, audio delay) mean
 * nothing for a `<video>` and are ignored. */
export async function webSet(name: string, value: string) {
  const v = video;
  if (!v) return;
  switch (name) {
    case "pause":
      if (value === "true" || value === "yes") v.pause();
      else start(v, generation);
      break;
    case "mute":
      v.muted = value === "true" || value === "yes";
      break;
    case "volume":
      v.volume = Math.min(100, Math.max(0, Number(value))) / 100;
      break;
    case "speed":
      v.playbackRate = Number(value) || 1;
      break;
    case "sid": {
      const id = value === "no" ? 0 : Number(value);
      subs.forEach((s, i) => (s.track.track.mode = i + 1 === id ? "showing" : "disabled"));
      prop("track-list", trackList());
      break;
    }
    case "sub-delay":
      applySubDelay(Number(value) || 0);
      break;
    case "pip":
      if (value === "true" || value === "yes") {
        await v.requestPictureInPicture().catch(() => prop("pip-refused", true));
      } else if (document.pictureInPictureElement) await document.exitPictureInPicture();
      break;
  }
}

/** iOS's own full screen for a video, the only one an iPhone's browsers have. */
type IosVideo = HTMLVideoElement & { webkitEnterFullscreen?: () => void };

export const webVideoGoesFull = () =>
  typeof HTMLVideoElement !== "undefined" && "webkitEnterFullscreen" in HTMLVideoElement.prototype;

/** Hands the film to the system's full-screen player (an iPhone), which has its own controls. */
export function webFullscreenVideo() {
  (video as IosVideo | null)?.webkitEnterFullscreen?.();
}

/** Stops whatever plays (leaving the player, or before the next source). */
export function webStop() {
  generation++;
  if (video) unload(video);
}
