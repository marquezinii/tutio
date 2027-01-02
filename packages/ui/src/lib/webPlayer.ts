// Tutio in the browser's player: a `<video>` behind the player screen, driven with the same
// commands and reporting the same "player" events as mpv in the desktop app (mockPlayer.ts
// shows the vocabulary), so routes/player works unchanged. Which sources it gets is the core's
// rule (`tutio_core::autopick::browser_playable`); a source that still fails here (a codec the
// labels didn't name) ends with an error and the player moves on, as with any broken source.
//
// Subtitles come from the worker already as WebVTT (`web_subtitles`) and go on as text tracks.
// HLS plays natively where the browser can (Safari, newer Chromium), else, or when it then doesn't,
// through hls.js, loaded only then. The `<video>` carries no `crossorigin`: video hosts rarely
// send CORS headers. Only a sound mode changes that, and only for a host that turned out to send
// them (`Way`, webSound.ts).
import type { PlayerStat } from "./commands";
import type { BufferAsk } from "./player/buffer";
import { FrameWatch, type Going, LOOK_MS, linesOf, PLENTY_SECS } from "./player/frames";
import { soundMode } from "./player/sound";
import type { SoundShape } from "./player/soundDsp";
import { readPlayerPrefs } from "./saved";
import type { PlaybackInfo, PlayerEvent, PlayerPrefs, SoundMode, Stream } from "./types";
import { emitWeb, webListen } from "./webEvents";
import { allowsCors, isTaken, releaseSound, setTakenVolume, shapeSound, soundCapable, wakeSound } from "./webSound";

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
/** A playlist's own subtitles, which hls.js keeps, are numbered from here: whatever else arrives
 * later, none changes its number. */
const PLAYLIST_SUBS = 1000;
/** The subtitle that is on: one of `subs`, counted from 1, or of the playlist's own (0: none). */
let subOn = 0;
/** Picks made in the subtitle menu: what was picked while others downloaded stays (R-PLAY-10). */
let subPicks = 0;
/** Until when a track switched on or off is the browser's own doing (`newTracks`). */
let oursUntil = 0;
let subtitlesAsked = 0;
/** The subtitles' delay for the title playing, in seconds. */
let subDelay = 0;
/** Each cue's own times, before a subtitle delay moved it. */
const cueTimes = new WeakMap<VTTCue, [number, number]>();
/** How tall a subtitle's letters are at 100%, as a part of the window's smaller side: about what mpv
 * and Android make them, so the size a person chose looks the same everywhere (R-SET-6). */
const SUB_SIZE = 0.053;
let subScale = 1;
/** How much of the window's foot the controls take, in pixels: the same on every screen. */
const CONTROLS = 110;
/** The controls are on screen: subtitles stay above them. */
let controlsUp = false;
/** The cues that go at the bottom, wherever they are now. Others were written for another place. */
const atBottom = new WeakSet<VTTCue>();
let startingVolumeSet = false;
let atEnd = false;
let shownPicture = false;
/** Where this title was asked to start (0: its beginning). Null: wherever the browser would, which
 * for a live stream is what is on now. */
let startAt: number | null = null;
/** A film or an episode: sound alone is a picture this browser can't decode, not what plays. */
let needsPicture = false;
/** It plays with no picture so far: until one comes, or `BLIND_MS` is over, the page isn't told. */
let blind: ReturnType<typeof setTimeout> | undefined;
/** Safari may know the picture's size only a moment after its own HLS plays. */
const BLIND_MS = 1500;

// ---- Smart Buffer (player/buffer.ts) ------------------------------------------------------
/** What the page asks for: it stays from one film to the next. */
let buffer: BufferAsk = { ahead: "normal", wait: 1 };
/** How many seconds ahead hls.js loads, where its own rule by size gives less. The browser has the
 * last word on the memory: when it is full, hls.js takes less. Any other film is loaded as far as
 * the browser likes, and only the wait is ours. */
const HLS_AHEAD: Record<BufferAsk["ahead"], number> = { normal: 30, more: 90, most: 180 };
/** The speed asked for: the element's own is 0 while the film waits for more (`fill`). */
let speed = 1;
/** The film stopped for data and hasn't gone on. */
let dry = false;
/** How far it was loaded then, in seconds. Chromium only guesses that, from the bytes it has and as
 * if each second of the film took as many: in a film with a heavy start it says too much. */
let driedAt = 0;
/** Firefox says nothing at all of a plain file that stopped for data, and would be ready to go on: no
 * event, nor one when it does. So a film found standing still for this long waits for data. */
const STILL_MS = 1000;
let still: ReturnType<typeof setTimeout> | undefined;
/** Where it was found so: it goes on once it moves, whatever the browser says. */
let foundAt: number | null = null;
/** Looks whether enough came, while the film waits for more than it needs to go on. */
let filling: ReturnType<typeof setInterval> | undefined;

/** A film that stopped for data stands still until there is as much as the page asked for. Not
 * paused, which would be said to the page and to the system's controls; at speed 0 the browser goes
 * on loading, and a pause of the person's own still works. */
function fill(v: HTMLVideoElement) {
  if (!dry || filling || buffer.wait <= 1 || !shownPicture || v.seeking) return;
  v.playbackRate = 0;
  filling = setInterval(() => filled(v) && goOn(v), 250);
}

/** Whether enough is loaded, or waiting brings nothing: the rest of the film is there, the browser
 * loads no further by itself, or what is missing is a hole between two pieces, which hls.js jumps
 * over (by up to 2 s), but never at speed 0. */
function filled(v: HTMLVideoElement): boolean {
  const end = bufferedEnd(v);
  if (end - Math.max(v.currentTime, driedAt) >= buffer.wait || end >= v.duration - 0.5) return true;
  if (!hls) return v.networkState === v.NETWORK_IDLE;
  return Array.from({ length: v.buffered.length }, (_, i) => v.buffered.start(i)).some((start) => start > end && start - end < 2);
}

function goOn(v: HTMLVideoElement) {
  const found = foundAt;
  stopFilling();
  // Else the browser says so itself, once it has something to play, or the film moves.
  foundAt = found;
  dry = found !== null || v.readyState < v.HAVE_FUTURE_DATA;
  if (!dry) goesOn(v);
}

/** The film stopped for data. */
function stops(v: HTMLVideoElement) {
  if (!dry) driedAt = bufferedEnd(v);
  dry = true;
  prop("paused-for-cache", true);
  fill(v);
}

function goesOn(v: HTMLVideoElement) {
  dry = false;
  foundAt = null;
  prop("paused-for-cache", false);
  look(v);
}

/** The film plays: it is looked at again once nothing was heard of it for a while. */
function look(v: HTMLVideoElement) {
  const [at, mine] = [v.currentTime, generation];
  clearTimeout(still);
  still = setTimeout(() => {
    if (mine !== generation || v !== video || swapping || dry || !shownPicture || v.paused || v.ended || v.seeking) return;
    if (v.currentTime !== at) return look(v);
    foundAt = at;
    stops(v);
  }, STILL_MS);
}

/** It waits for nothing any more: enough came, or it is another film, or another place in this one. */
function stopFilling() {
  if (filling && video) video.playbackRate = speed;
  clearInterval(filling);
  filling = undefined;
  dry = false;
  foundAt = null;
}

function setBuffer(to: BufferAsk) {
  buffer = to;
  if (hls) hls.config.maxBufferLength = HLS_AHEAD[to.ahead];
  if (!video) return;
  // The page asks for more at the very stop that tells it so. Once it took too long, it is the
  // browser's turn, whatever there is.
  if (!filling) fill(video);
  else if (to.wait <= 1 || filled(video)) goOn(video);
}

// ---- sound modes ------------------------------------------------------------------------
let mode: SoundMode = "original";
/** How a film gets to the `<video>`: as any address does, with `crossorigin`, or fed by hls.js.
 * Only in the last two does the browser let its sound be shaped. */
type Way = "plain" | "cors" | "hls";
let url = "";
/** The film is an HLS playlist: its address says so, or it turned out to be one (`asPlaylist`). */
let playlist = false;
let way: Way = "plain";
/** The ways this film didn't play by: none is tried again. */
const failed = new Set<Way>();
/** The way this film's sound could be shaped, once known to work. Null: the page offers no mode. */
let shaped: Way | null = null;
/** The same film is being loaded another way: until it is there, the page hears nothing of it. */
let swapping = false;
/** Ends that load as failed: the film stopped, there is nothing left to wait for. */
let swapFailed: (() => void) | null = null;
/** The volume, 0 to 1: a taken element plays at 1 and the volume comes after the modes. */
let level = 1;

function offerSound(by: Way | null) {
  shaped = by;
  prop("sound-available", by !== null);
}

const playsHls = (v: HTMLVideoElement) => v.canPlayType("application/vnd.apple.mpegurl") !== "";
const feedsHls = () => typeof MediaSource !== "undefined" && MediaSource.isTypeSupported('video/mp4; codecs="avc1.42E01E,mp4a.40.2"');

/** Asks the film's server whether its sound may be shaped, and answers the way for it. HLS only
 * through hls.js: what a browser's own HLS hands over differs (in Safari, silence). */
async function wayToShape(): Promise<Way | null> {
  if (!soundCapable() || (playlist && !feedsHls())) return null;
  return (await allowsCors(url)) ? (playlist ? "hls" : "cors") : null;
}

/** A sound mode has the film's sound, and with it a volume of its own. */
export const soundTaken = () => !!video && isTaken(video);

function setLevel(to: number) {
  level = to;
  if (!video) return;
  if (!isTaken(video)) video.volume = to;
  else {
    setTakenVolume(video.muted ? 0 : to);
    prop("volume", Math.round(to * 100));
  }
}

/** Puts the mode in force on what plays. False: this browser doesn't let it now (no click on the
 * page yet), and the film goes on with its own sound. */
async function applySound(mine: number): Promise<boolean> {
  const v = video;
  if (!v || way === "plain" || way !== shaped || (mode === "original" && !isTaken(v))) return true;
  const shape = (await ask("web_sound", { mode })) as SoundShape;
  if (mine !== generation) return true;
  // Not if the film fell back to its plain way meanwhile: that would silence it.
  const done = await shapeSound(v, shape, () => mine === generation && video === v && way === shaped);
  if (done && mine === generation) setTakenVolume(v.muted ? 0 : level);
  return done;
}

/** Another mode while a film plays. */
async function setMode(to: SoundMode) {
  // The core knows the modes: a wrong one is refused here, before anything changes.
  await ask("web_sound", { mode: to });
  const was = mode;
  mode = to;
  const v = video;
  if (!v) return;
  const mine = generation;
  try {
    if (shaped && way !== shaped && to !== "original") await swap(v, shaped, mine);
  } catch (e) {
    if (mine === generation) mode = was;
    throw e;
  }
  if (!(await applySound(generation))) {
    mode = was;
    throw "sound_unavailable";
  }
}

/** Loads the film by `how`, from `at` seconds (null: see `startAt`). */
async function load(v: HTMLVideoElement, how: Way, at: number | null, mine: number) {
  way = how;
  stopLooking();
  stopFilling();
  hls?.destroy();
  hls = null;
  // The playlist's own subtitles went with it.
  if (subOn >= PLAYLIST_SUBS) subOn = 0;
  if (how === "cors") v.crossOrigin = "anonymous";
  else v.removeAttribute("crossorigin");
  if (how !== "hls") {
    v.src = url;
    if (at) v.currentTime = at;
    return;
  }
  const Hls = (await import("hls.js")).default;
  if (mine !== generation) throw "cancelled";
  if (!Hls.isSupported()) throw "no_playable_source";
  // No worker: the page's CSP allows workers from this host only, not from blob: addresses.
  // A start it isn't told it chooses, and in a list still being written that is near the end.
  const h = new Hls({ enableWorker: false, startPosition: at ?? -1, maxBufferLength: HLS_AHEAD[buffer.ahead] });
  h.on(Hls.Events.ERROR, (_e, data) => {
    if (mine !== generation || hls !== h) return;
    // A piece that can't be had is asked for again for half a minute, longer than the page waits
    // for a source. Not when the browser may play the film by itself: at the first no, it does.
    if (data.fatal || (v.readyState === 0 && playsHls(v) && !failed.has("plain"))) broke(v, data.details);
  });
  // The playlist's own subtitles: none is on unless picked (hls.js starts with its default one).
  h.on(Hls.Events.MANIFEST_PARSED, () => (h.subtitleTrack = -1));
  h.on(Hls.Events.SUBTITLE_TRACKS_UPDATED, () => {
    if (mine !== generation || hls !== h) return;
    newTracks();
    prop("track-list", trackList());
  });
  h.on(Hls.Events.MEDIA_ATTACHED, newTracks);
  h.on(Hls.Events.SUBTITLE_FRAG_PROCESSED, () => hls === h && arrangeCues());
  h.loadSource(url);
  h.attachMedia(v);
  hls = h;
}

/** Where what plays goes on from when it is loaded again: a live stream, from what is on now. A film
 * whose list is still being written has no end either, and does have a place. */
const placeIn = (v: HTMLVideoElement) => (startAt === null && !Number.isFinite(v.duration) ? null : v.currentTime);

/** The same film another way, at the same moment. For the page nothing was loaded anew. */
async function swap(v: HTMLVideoElement, to: Way, mine: number) {
  const at = placeIn(v);
  const { paused } = v;
  swapping = true;
  // An error alone doesn't end the wait: `broke` may be loading the film the plain way, and
  // starting it is still this function's job.
  let onMeta = () => {};
  const loaded = new Promise<boolean>((resolve) => {
    onMeta = () => resolve(true);
    v.addEventListener("loadedmetadata", onMeta);
    swapFailed = () => resolve(false);
  });
  try {
    await load(v, to, at, mine);
    const ok = await loaded;
    if (!ok || mine !== generation) return;
    v.playbackRate = speed;
    if (!paused) start(v, mine);
  } catch (e) {
    // hls.js itself didn't come: the film goes on as it was, by its plain way.
    if (mine === generation) {
      way = "plain";
      offerSound(null);
    }
    throw e;
  } finally {
    v.removeEventListener("loadedmetadata", onMeta);
    if (mine === generation) {
      swapping = false;
      swapFailed = null;
    }
  }
}

/** The film stopped with an error. When only the way for its sound did (a server that allowed
 * the question and then not the film), it goes on as any other: the film matters more. */
function broke(old: HTMLVideoElement, error: string) {
  failed.add(way);
  if (failed.has("plain") || (playlist && !playsHls(old))) {
    swapping = false;
    swapFailed?.();
    emit({ type: "endFile", reason: "error", error });
    return;
  }
  const at = shownPicture ? placeIn(old) : startAt;
  const paused = shownPicture && old.paused;
  const mine = generation;
  offerSound(null);
  const v = isTaken(old) ? replaceElement(old) : old;
  load(v, "plain", at, mine).catch(() => {
    if (mine === generation) emit({ type: "endFile", reason: "error", error });
  });
  v.playbackRate = speed;
  // During a swap the page still waits for its end, which starts the film.
  if (!swapping && !paused) start(v, mine);
}

/**
 * What this browser couldn't play by itself may play through hls.js: a playlist its own HLS makes
 * nothing of (Chromium says it plays them all), or one whose address doesn't end in `.m3u8` (a
 * link through an add-on's own server) where it has none, which its first bytes tell. Anything
 * else is the broken source it looked like.
 */
async function asPlaylist(v: HTMLVideoElement, error: string) {
  const mine = generation;
  const found = !shownPicture && feedsHls() && !failed.has("hls") && (playlist || (await opensAsPlaylist(url)));
  if (mine !== generation) return;
  if (!found) return broke(v, error);
  failed.add("plain");
  playlist = true;
  offerSound(soundCapable() ? "hls" : null);
  try {
    await load(v, "hls", startAt, mine);
  } catch {
    if (mine === generation) broke(v, error);
    return;
  }
  await applySound(mine).catch(() => {});
  if (mine === generation) start(v, mine);
}

/** Whether what `url` gives starts as an HLS playlist does, as far as its server lets the page read. */
async function opensAsPlaylist(url: string): Promise<boolean> {
  const stop = new AbortController();
  const timer = setTimeout(() => stop.abort(), 5000);
  try {
    const r = await fetch(url, { credentials: "omit", signal: stop.signal });
    const first = r.ok ? await r.body?.getReader().read() : undefined;
    return new TextDecoder().decode(first?.value?.subarray(0, 16)).startsWith("#EXTM3U");
  } catch {
    return false;
  } finally {
    clearTimeout(timer);
    // Any other file would go on coming whole.
    stop.abort();
  }
}

/** Whether this browser plays HLS: natively, or with Media Source Extensions (hls.js). */
function hlsPlayable(): boolean {
  return playsHls(document.createElement("video")) || feedsHls();
}

/** Whether films show in HDR here: Firefox and Safari have a question of their own for video. */
export const hdrScreen = () => matchMedia("(dynamic-range: high), (video-dynamic-range: high)");

/** What this browser's `<video>` decodes (`tutio_core::autopick::BrowserCaps`). */
export function measureCaps() {
  const v = document.createElement("video");
  const can = (type: string) => v.canPlayType(type) !== "";
  return {
    hevc: can('video/mp4; codecs="hvc1.1.6.L93.B0"') || can('video/mp4; codecs="hev1.1.6.L93.B0"'),
    av1: can('video/mp4; codecs="av01.0.05M.08"'),
    dolbyVision: can('video/mp4; codecs="dvh1.05.06"'),
    hdr: hdrScreen().matches,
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
  const mine = () => !swapping && v.dataset.generation === String(generation);
  v.addEventListener("loadedmetadata", () => {
    if (!mine()) return;
    // The browser's own HLS opens a list still being written near its end too.
    if (startAt === 0 && !shownPicture && playlist && way !== "hls" && !Number.isFinite(v.duration) && v.seekable.length) v.currentTime = v.seekable.start(0);
    emit({ type: "fileLoaded" });
    prop("duration", Number.isFinite(v.duration) ? v.duration : 0);
    prop("track-list", trackList());
    prop("volume", Math.round(level * 100));
    prop("mute", v.muted);
    prop("pip-available", !!document.pictureInPictureEnabled);
    // Asked to start in the middle of a file whose server only sends it whole: it would start
    // over. The page decides (the next source, in automatic mode).
    if (startAt) checkStart(v, generation);
  });
  v.addEventListener("durationchange", () => mine() && Number.isFinite(v.duration) && prop("duration", v.duration));
  v.addEventListener("timeupdate", () => {
    if (!mine() || blind) return;
    prop("time-pos", v.currentTime);
    tellLoaded(v);
    // By a hair it also moves when its speed changes.
    if (foundAt !== null && !filling && v.currentTime > foundAt + 0.2) goesOn(v);
    else if (!dry) look(v);
  });
  v.addEventListener("progress", () => mine() && tellLoaded(v));
  v.addEventListener("playing", () => {
    if (!mine() || filling) return;
    goesOn(v);
    if (shownPicture || !needsPicture || v.videoWidth) playing(v);
    else blind ??= setTimeout(() => (v.videoWidth ? playing(v) : noPicture(v)), BLIND_MS);
  });
  v.addEventListener("resize", () => mine() && blind && v.videoWidth && playing(v));
  v.addEventListener("seeked", () => mine() && shownPicture && emit({ type: "playbackRestart" }));
  v.addEventListener("waiting", () => mine() && stops(v));
  v.addEventListener("pause", () => mine() && !v.ended && prop("pause", true));
  v.addEventListener("play", () => {
    if (!mine()) return;
    prop("pause", false);
    wakeSound(v);
  });
  v.addEventListener("volumechange", () => {
    if (!mine()) return;
    if (isTaken(v)) setTakenVolume(v.muted ? 0 : level);
    else level = v.volume;
    prop("volume", Math.round(level * 100));
    prop("mute", v.muted);
    // Unmuted by a click: the first one on this page may be what the sound mode waited for.
    if (!v.muted && !isTaken(v)) applySound(generation).catch(() => {});
  });
  v.addEventListener("ended", () => {
    if (!mine()) return;
    atEnd = true;
    prop("eof-reached", true);
  });
  v.addEventListener("seeking", () => {
    if (!mine()) return;
    if (filling || foundAt !== null) {
      stopFilling();
      // The film still waits, now for what is there. Firefox doesn't say so again, and no browser
      // has to say that it goes on where there was enough all along.
      v.addEventListener("seeked", () => mine() && v.readyState >= v.HAVE_FUTURE_DATA && prop("paused-for-cache", false), { once: true });
    }
    dry = false;
    // The place asked for, at once (as mpv does): if the source breaks on the jump, the next
    // one starts there and not where the film was before.
    prop("time-pos", v.currentTime);
    if (atEnd && v.currentTime < v.duration - 0.5) {
      atEnd = false;
      prop("eof-reached", false);
      // Back from the end means "keep watching", but the browser paused there (and the page
      // wasn't told: at the end nothing else is meant by it).
      v.addEventListener("seeked", () => mine() && start(v, generation), { once: true });
    }
  });
  v.addEventListener("error", () => {
    if (v.dataset.generation !== String(generation) || !v.error) return;
    if (way === "plain" && (playlist || v.error.code === MediaError.MEDIA_ERR_SRC_NOT_SUPPORTED)) asPlaylist(v, mediaError(v.error));
    else broke(v, mediaError(v.error));
  });
  // Right after new tracks come the browser picks by itself: Chromium puts a second one on over
  // ours, Safari switches ours off. Ours is put back, for that moment only: a later change can be
  // the person's, in the system's own full-screen player.
  v.textTracks.addEventListener("change", () => (performance.now() < oursUntil ? showSub(subOn) : pickedOutside()));
  // How many lines the controls take depends on the window (a phone turned on its side).
  addEventListener("resize", arrangeCues);
  v.addEventListener("enterpictureinpicture", () => prop("pip", true));
  v.addEventListener("leavepictureinpicture", () => prop("pip", false));
  document.body.prepend(v);
  video = v;
  return v;
}

/** The last picture of the source that gave way, over the `<video>` that opens the next one
 * (Seamless Failover): emptied, it would be black until that one has a picture of its own. */
let lastPicture: HTMLCanvasElement | null = null;

function holdPicture(v: HTMLVideoElement) {
  dropPicture();
  // Between two episodes the player's page has nothing of the film on the screen.
  if (!shownPicture || !v.videoWidth || !document.documentElement.classList.contains("playing")) return;
  const c = document.createElement("canvas");
  // No sharper than this screen shows it: a 4K picture is 33 MB.
  const size = Math.min(1, (innerWidth * devicePixelRatio) / v.videoWidth);
  c.width = Math.round(v.videoWidth * size);
  c.height = Math.round(v.videoHeight * size);
  const drawn = c.getContext("2d");
  if (!drawn) return;
  drawn.drawImage(v, 0, 0, c.width, c.height);
  c.className = "web-player-last";
  c.style.cssText = v.style.cssText;
  v.after(c);
  lastPicture = c;
}

function dropPicture() {
  lastPicture?.remove();
  lastPicture = null;
}

/** The first picture, and every restart after a seek (mpv's playback-restart). */
function playing(v: HTMLVideoElement) {
  stopLooking();
  // It plays a moment before its picture is on the screen, where the browser can tell.
  if (lastPicture && v.videoWidth && v.requestVideoFrameCallback) v.requestVideoFrameCallback(dropPicture);
  else dropPicture();
  if (!shownPicture) probeSound(v);
  shownPicture = true;
  emit({ type: "playbackRestart" });
}

/** A `<video>` plays the sound of a film whose picture it can't decode and says nothing of it. No
 * other way to load the same file would show it: the page goes to the next source (R-PLAY-12). */
function noPicture(v: HTMLVideoElement) {
  unload(v);
  emit({ type: "endFile", reason: "error", error: "this browser can't decode the picture" });
}

function stopLooking() {
  clearTimeout(blind);
  blind = undefined;
}

/** Whether `stream` is sound and nothing else (some podcast add-ons call their shows series). */
function soundOnly(stream: Stream): boolean {
  return [stream.url, stream.behaviorHints.filename].some((name) => /\.(mp3|m4a|m4b|aac|ogg|oga|opus|flac|wav|weba)(\?|#|$)/i.test(name ?? ""));
}

/** Once a film plays in the original mode: whether the modes could be offered for it. Asked only
 * now, so it never delays the picture. (With a mode chosen it was asked before loading.) */
async function probeSound(v: HTMLVideoElement) {
  // Taking its sound means loading it again: not where that would start the film over.
  if (way !== "plain" || shaped || mode !== "original" || !canJump(v)) return;
  const mine = generation;
  const by = await wayToShape();
  if (by && mine === generation && way === "plain") offerSound(by);
}

/** A `<video>` whose sound was taken can only play what may be taken: a new one in its place. */
function replaceElement(old: HTMLVideoElement): HTMLVideoElement {
  const muted = old.muted;
  releaseSound(old);
  // Whatever it still says is about nothing the page plays.
  old.dataset.generation = "";
  old.remove();
  video = null;
  const v = element();
  v.dataset.generation = String(generation);
  v.append(...subs.map((s) => s.track));
  newTracks();
  v.volume = level;
  v.muted = muted;
  return v;
}

/** Whether the source can be entered anywhere. A server that ignores byte ranges leaves nothing
 * seekable but the start, and Chromium answers a jump by going back to 0. */
function canJump(v: HTMLVideoElement): boolean {
  if (hls || !Number.isFinite(v.duration)) return true;
  return v.seekable.length > 0 && v.seekable.end(v.seekable.length - 1) > 0;
}

/** Says so when the film can't start where it was asked to. A browser may know the film's length
 * a moment before where it can be entered (Safari: nothing at all, `seekable` empty): it gets that
 * moment, or resuming would pass over every source. */
function checkStart(v: HTMLVideoElement, mine: number, waited = 0) {
  if (mine !== generation || canJump(v)) return;
  if (v.seekable.length > 0 || waited >= 2000) prop("seek-refused", true);
  else setTimeout(() => checkStart(v, mine, waited + 100), 100);
}

/** How far the film is loaded, and whether the browser takes no more of it for now. (What hls.js
 * takes isn't the browser's to say.) */
function tellLoaded(v: HTMLVideoElement) {
  prop("demuxer-cache-time", bufferedEnd(v));
  prop("demuxer-cache-idle", !hls && v.networkState === v.NETWORK_IDLE);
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
  hls?.subtitleTracks.forEach((s, i) => {
    const id = PLAYLIST_SUBS + i;
    list.push({ id, type: "sub", lang: s.lang, title: s.name, selected: id === subOn });
  });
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
  subOn = 0;
  oursUntil = 0;
  subDelay = 0;
  atEnd = false;
  shownPicture = false;
  stopLooking();
  stopFilling();
  speed = 1;
  swapping = false;
  clearInterval(frames);
  v.removeAttribute("src");
  v.load();
}

/** The player preferences Settings saved (the subset a `<video>` can follow). */
async function prefs(): Promise<PlayerPrefs> {
  return readPlayerPrefs(await ask("player_prefs_get", {}).catch(() => null));
}

/** Settings' subtitle look, as the cues' style (mpv's sub-scale, sub-color, sub-style, sub-bold). */
function styleCues(p: PlayerPrefs) {
  subScale = Math.min(2.5, Math.max(0.5, p.subScale ?? 1));
  const color = p.subColor && /^#[0-9a-f]{6}$/i.test(p.subColor) ? p.subColor : "#FFFFFF";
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
  tag.textContent = `video.web-player::cue { font-size: ${(subScale * SUB_SIZE * 100).toFixed(2)}vmin; color: ${color}; font-weight: ${p.subBold ? 700 : 400}; ${look} }`;
}

// ---- Predictive Preloading (player/preload.ts) ------------------------------------------
/** The next episode, loading out of sight behind the film. Chromium and Firefox give what came of an
 * address to whoever else plays it, for as long as this one is there. */
let waiting: HTMLVideoElement | null = null;
/** How long the next episode may take to say how long it is. */
const PRELOAD_MS = 20_000;

function dropWaiting() {
  const v = waiting;
  waiting = null;
  if (!v) return;
  v.removeAttribute("src");
  v.load();
}

/** Counts what was asked to be opened ahead: only the last one is. */
let preloads = 0;

/** Opens the next episode behind the film and loads its beginning, as much as the browser likes; with
 * no `stream`, lets go of the one opened. `may`: whether the core lets it be opened now. False when it
 * can't be: hls.js' playlists are fed to the one `<video>` that plays them. Fails when it won't play. */
export async function webPreload(stream: Stream | null, may: () => Promise<unknown>): Promise<boolean> {
  dropWaiting();
  const film = generation;
  const mine = ++preloads;
  const still = () => film === generation && mine === preloads;
  const address = stream?.url;
  if (!address || isPlaylist(address) || (await may()) !== true || !still()) return false;
  // Asked for as it will be when it plays, or it is another file to the browser.
  const shared = mode !== "original" && soundCapable() && (await allowsCors(address));
  if (!still()) return false;
  const v = (waiting = document.createElement("video"));
  v.preload = "auto";
  v.muted = true;
  if (shared) v.crossOrigin = "anonymous";
  const opened = await new Promise<boolean>((done) => {
    v.addEventListener("loadedmetadata", () => done(true), { once: true });
    v.addEventListener("error", () => done(false), { once: true });
    setTimeout(done, PRELOAD_MS, false);
    v.src = address;
  });
  const error = v.error;
  if (!opened && v === waiting) dropWaiting();
  if (!error) return opened && v === waiting;
  // As the film it has other ways to open: `broke` without its sound taken, `asPlaylist`.
  if (shared || (feedsHls() && (await opensAsPlaylist(address))) || !still()) return false;
  throw mediaError(error);
}

/** Starts `stream`, at `resumeAt` seconds; the title's events follow as "player" events. */
export async function webPlay(stream: Stream, resumeAt: number | null, kind: string | null, videoId: string | null): Promise<PlaybackInfo> {
  if (!stream.url) throw "no_playable_source";
  let v = element();
  holdPicture(v);
  unload(v);
  const mine = ++generation;
  url = stream.url;
  playlist = isPlaylist(url);
  failed.clear();
  v.dataset.generation = String(mine);
  offerSound(null);
  startAt = resumeAt;
  needsPicture = ["movie", "series", "anime"].includes(kind ?? "") && !soundOnly(stream);
  const p = await prefs();
  if (mine !== generation) throw "cancelled";
  styleCues(p);
  mode = soundMode(p);
  let how: Way = playlist && !playsHls(v) ? "hls" : "plain";
  if (how === "hls") offerSound(soundCapable() ? how : null);
  else if (mode !== "original") {
    const by = await wayToShape();
    if (mine !== generation) throw "cancelled";
    if (by) offerSound((how = by));
  }
  if (how === "plain" && isTaken(v)) v = replaceElement(v);
  // The starting volume applies once per session, like the apps; after that the one set in the
  // player carries on.
  if (!startingVolumeSet && typeof p.volume === "number") {
    startingVolumeSet = true;
    setLevel(Math.min(100, Math.max(0, p.volume)) / 100);
  }
  await load(v, how, startAt, mine);
  // What was loaded ahead is this film's now, or nobody's.
  const ahead = waiting;
  if (ahead) v.addEventListener("loadeddata", () => ahead === waiting && dropWaiting(), { once: true });
  if (ahead && ahead.src !== v.src) dropWaiting();
  // Before the first sound, so the film doesn't start in one mode and go on in another.
  await applySound(mine).catch(() => {});
  if (mine !== generation) throw "cancelled";
  start(element(), mine);
  watchFrames();
  addSubtitles(stream, kind, videoId, mine);
  return { url: stream.url, fileName: stream.behaviorHints.filename ?? null };
}

let frames: ReturnType<typeof setInterval> | undefined;

/** Looks whether this browser keeps up with the film's picture (Decoder AutoTune, player/frames.ts). */
function watchFrames() {
  const film = new FrameWatch();
  clearInterval(frames);
  frames = setInterval(() => {
    const v = video;
    const count = v?.getVideoPlaybackQuality?.();
    if (!v || !count) return;
    if (film.look({ total: count.totalVideoFrames, dropped: count.droppedVideoFrames, going: going(v) }))
      prop("decoder-overwhelmed", { lines: linesOf(v.videoWidth, v.videoHeight), codec: "", sure: false });
  }, LOOK_MS);
}

function going(v: HTMLVideoElement): Going {
  // Out of sight nothing is drawn, and at another speed there are other frames to lose.
  const seen = !document.hidden || document.pictureInPictureElement === v;
  if (!seen || !shownPicture || swapping || v.paused || v.seeking || v.ended || speed !== 1) return "off";
  if (!dry && !filling) return "runs";
  return driedAt - v.currentTime >= PLENTY_SECS ? "stuck" : "waits";
}

/** What a browser knows of the film for the technical panel, under mpv's names. Only hls.js knows more
 * than the picture: of a file, no browser says the codec, the bit rate or how fast it comes. */
export function webStats(): PlayerStat[] {
  const v = video;
  if (!v?.readyState) return [];
  const level = hls?.levels[hls.currentLevel];
  const known = {
    "file-format": hls ? "hls" : undefined,
    "current-tracks/video/codec": level?.videoCodec,
    "current-tracks/audio/codec": level?.audioCodec,
    "video-params/w": v.videoWidth || undefined,
    "video-params/h": v.videoHeight || undefined,
    "container-fps": level?.frameRate || undefined,
    "video-bitrate": level?.bitrate || undefined,
    "frame-drop-count": v.getVideoPlaybackQuality?.().droppedVideoFrames,
    // What it takes the connection for: in bits, where mpv counts bytes.
    "cache-speed": hls ? hls.bandwidthEstimate / 8 : undefined,
    "demuxer-cache-duration": bufferedEnd(v) - v.currentTime,
  };
  return Object.entries(known).flatMap(([name, value]) => (value === undefined ? [] : [{ name, value: String(value) }]));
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

/** Asks for the subtitles the source came with and for the add-ons' apart: neither waits for the
 * other (R-PLAY-10). */
function addSubtitles(stream: Stream, kind: string | null, videoId: string | null, mine: number) {
  if (stream.subtitles?.length) bringSubtitles({ kind: null, videoId: null, stream }, mine);
  if (kind && videoId) bringSubtitles({ kind, videoId, stream: { ...stream, subtitles: [] } }, mine);
}

/** The worker sends each subtitle as it is here, the best first, as a `subtitles` event under this
 * request's own channel. */
async function bringSubtitles(asked: object, mine: number) {
  const picked = subPicks;
  const channel = `t${++subtitlesAsked}`;
  const off = await webListen<{ channel: string; subtitle: WebSubtitle }>("subtitles", ({ payload }) => {
    if (payload.channel === channel && mine === generation) addSubtitle(payload.subtitle, picked);
  });
  await ask("web_subtitles", { ...asked, channel }).catch(() => {});
  off();
}

/** `picked` is `subPicks` as it was when this one was asked for. */
function addSubtitle(s: WebSubtitle, picked: number) {
  if (!video) return;
  const track = document.createElement("track");
  const url = URL.createObjectURL(new Blob([s.vtt], { type: "text/vtt" }));
  track.kind = "subtitles";
  track.label = s.title;
  track.srclang = s.lang.slice(0, 3);
  track.src = url;
  // A browser reads a subtitle's lines only once it is switched on.
  track.addEventListener("load", arrangeCues);
  video.append(track);
  subs.push({ track, lang: s.lang, title: s.title, url });
  newTracks();
  showSub(s.select && !subOn && subPicks === picked ? subs.length : subOn);
  prop("track-list", trackList());
}

/** Tracks were just put on the `<video>`: for a moment the browser picks among them by itself. */
function newTracks() {
  oursUntil = performance.now() + 1000;
}

/** Puts one subtitle on and the others off. */
function showSub(id: number) {
  subOn = id;
  subs.forEach((s, i) => (s.track.track.mode = i + 1 === id ? "showing" : "disabled"));
  if (hls) hls.subtitleTrack = id >= PLAYLIST_SUBS ? id - PLAYLIST_SUBS : -1;
  arrangeCues();
}

/** A subtitle switched in the system's own full-screen player (an iPhone's) is a pick as the menu's
 * are: the subtitles that arrive after it leave it alone. (hls.js, never there, switches its own.) */
function pickedOutside() {
  const showing = (id: number) => subs[id - 1]?.track.track.mode === "showing";
  if (hls || showing(subOn)) return;
  const on = subs.findIndex((_, i) => showing(i + 1)) + 1;
  if (on === subOn) return;
  subOn = on;
  subPicks++;
  prop("track-list", trackList());
}

/** Every cue there is (of the subtitles that were on so far): moved by the delay, from the times it
 * was written with, and out of the controls' way. */
function arrangeCues() {
  const playlists = hls?.subtitleTracks.map((s) => s.trackNode) ?? [];
  for (const node of [...subs.map((s) => s.track), ...playlists]) {
    const cues = node?.track.cues;
    if (!cues) continue;
    for (const cue of Array.from(cues) as VTTCue[]) {
      const own = cueTimes.get(cue) ?? [cue.startTime, cue.endTime];
      cueTimes.set(cue, own);
      cue.startTime = Math.max(0, own[0] + subDelay);
      cue.endTime = Math.max(0, own[1] + subDelay);
      placeCue(cue);
    }
  }
}

/** Puts a cue that goes at the bottom above the controls while they are up, and back after. */
function placeCue(cue: VTTCue) {
  if (cue.line === "auto") atBottom.add(cue);
  if (!atBottom.has(cue)) return;
  const line = controlsUp ? -linesUp(cue) : "auto";
  if (cue.line === line) return;
  // Chromium doesn't draw the first move of a cue that is on screen, only those after it.
  cue.line = 0;
  cue.line = line;
}

/** On which line from the bottom a cue starts, to end above the controls. */
function linesUp(cue: VTTCue): number {
  const letter = subScale * SUB_SIZE * Math.min(innerWidth, innerHeight);
  // A long line takes two on a narrow screen. Letters count as wide as capitals: a line too high can
  // be read, one behind the controls can't.
  const wraps = (line: string) => Math.max(1, Math.ceil((line.length * letter * 0.7) / innerWidth));
  const own = cue.text.replace(/<[^>]*>/g, "").split("\n").reduce((n, line) => n + wraps(line), 0);
  return own + Math.ceil(CONTROLS / (letter * 1.15));
}

/** mpv's commands the player screen sends: pause and mute toggles, seeks. */
export function webCommand(args: string[]) {
  const v = video;
  if (!v) return;
  const [cmd, a, how] = args;
  if (cmd === "cycle" && a === "pause") {
    // At its end a film is only paused for the browser, where "play" means from the beginning.
    if (v.ended) return;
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

/** mpv's properties the player screen sets. Others (brightness, audio delay) mean nothing for a
 * `<video>` and are ignored. */
export async function webSet(name: string, value: string) {
  if (name === "sub-margin-y") {
    // Said in mpv's terms, and before there is a `<video>`: over mpv's own margin, the controls are up.
    controlsUp = Number(value) > 22;
    return arrangeCues();
  }
  if (name === "buffer") return setBuffer(JSON.parse(value) as BufferAsk);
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
      setLevel(Math.min(100, Math.max(0, Number(value))) / 100);
      break;
    case "sound-mode":
      await setMode(value as SoundMode);
      break;
    case "speed":
      speed = Number(value) || 1;
      if (!filling) v.playbackRate = speed;
      break;
    case "sid": {
      subPicks++;
      showSub(value === "no" ? 0 : Number(value));
      prop("track-list", trackList());
      break;
    }
    case "sub-delay":
      subDelay = Number(value) || 0;
      arrangeCues();
      break;
    case "pip":
      if (value === "true" || value === "yes") {
        await v.requestPictureInPicture().catch(() => prop("pip-refused", true));
      } else if (document.pictureInPictureElement) {
        await document.exitPictureInPicture().catch(() => {});
      }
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

/** Stops whatever plays (leaving the player, or before the next source). Leaving is when "where I
 * stopped" matters most to other devices: it is sent now, as the apps do. */
export function webStop() {
  generation++;
  dropPicture();
  dropWaiting();
  if (video) unload(video);
  ask("sync_background", {}).catch(() => {});
}
