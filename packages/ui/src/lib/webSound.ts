// The sound modes in the browser: a <video>'s sound taken through an AudioWorklet
// (player/soundWorklet.ts). What a browser allows sets the limits, and each one is kept here:
//
// - Taking the sound of a file whose server didn't allow it (CORS) gives silence, not an error.
//   So only two kinds of source are taken: what hls.js feeds the <video> itself, and a file
//   loaded with `crossorigin` after a probe showed its server allows that (`allowsCors`).
// - Taken, an element can't be given back: the next source that can't be taken needs a new
//   <video> (webPlayer.ts sees to it, by `taken`).
// - An AudioContext only runs after a click on the page. Until it runs nothing is taken.
//
// In the original mode nothing is taken at all, until another mode was chosen: the browser plays
// the film as it always did.
import type { SoundShape } from "./player/soundDsp";

let context: AudioContext | null = null;
let ready: Promise<void> | null = null;
let source: MediaElementAudioSourceNode | null = null;
let node: AudioWorkletNode | null = null;
let volume: GainNode | null = null;
let taken: HTMLVideoElement | null = null;

/** Whether this browser can shape sound at all. */
export const soundCapable = () => typeof AudioContext !== "undefined" && typeof AudioWorkletNode !== "undefined";

/** Whether this element's sound goes through here (for good: see above). */
export const isTaken = (v: HTMLVideoElement) => taken === v;

/** Whether the file's server lets this page read it: two bytes, without cookies. Anything but a
 * clear yes is a no. */
export async function allowsCors(url: string, ask: typeof fetch = fetch): Promise<boolean> {
  const stop = new AbortController();
  const timer = setTimeout(() => stop.abort(), 5000);
  try {
    const r = await ask(url, { mode: "cors", credentials: "omit", headers: { Range: "bytes=0-1" }, signal: stop.signal });
    return r.ok;
  } catch {
    return false;
  } finally {
    clearTimeout(timer);
    // A server that ignores the range would go on sending the whole film.
    stop.abort();
  }
}

async function running(): Promise<AudioContext | null> {
  context ??= new AudioContext({ latencyHint: "balanced" });
  const ctx = context;
  // Without a click so far, resume() may never answer: a moment, then no.
  if (ctx.state !== "running") await Promise.race([ctx.resume().catch(() => {}), new Promise((r) => setTimeout(r, 500))]);
  if (ctx.state !== "running") return null;
  ready ??= import("./player/soundWorklet.ts?worker&url").then(({ default: url }) => ctx.audioWorklet.addModule(url));
  await ready.catch((e) => {
    ready = null;
    throw e;
  });
  return ctx;
}

/** The calls below, one after the other. An element can be taken only once: of two at the same
 * time, the second would cut the first one's way to the speakers and then fail. */
let turn: Promise<unknown> = Promise.resolve();

/**
 * Puts `shape` in force on `v`. True once its sound goes through here; false when the browser
 * doesn't let it yet (the film goes on as it was, with its own sound). `still`: whether `v` is
 * still what plays when everything is ready. Only for a source that may be taken.
 */
export function shapeSound(v: HTMLVideoElement, shape: SoundShape, still: () => boolean): Promise<boolean> {
  const mine = turn.then(() => shapeNow(v, shape, still));
  turn = mine.catch(() => {});
  return mine;
}

async function shapeNow(v: HTMLVideoElement, shape: SoundShape, still: () => boolean): Promise<boolean> {
  if (taken === v && node) {
    node.port.postMessage(shape);
    if (context && context.state !== "running") context.resume().catch(() => {});
    return true;
  }
  const ctx = await running().catch(() => null);
  if (!ctx || !still()) return false;
  const speakers = ctx.destination.maxChannelCount;
  // A surround system gets every channel; anything else two, folded in the worklet.
  if (speakers >= 6) ctx.destination.channelCount = Math.min(speakers, 8);
  const mine = new AudioWorkletNode(ctx, "tutio-sound", {
    channelCount: 8,
    channelCountMode: "max",
    channelInterpretation: "discrete",
    ...(speakers >= 6 ? {} : { outputChannelCount: [2] }),
    processorOptions: { shape },
  });
  const gain = new GainNode(ctx, { gain: v.volume });
  // From here on the element has no way to the speakers but this one.
  const src = ctx.createMediaElementSource(v);
  source?.disconnect();
  node?.disconnect();
  volume?.disconnect();
  src.connect(mine).connect(gain).connect(ctx.destination);
  // The volume comes after the modes, or turning a film down would undo them.
  v.volume = 1;
  [source, node, volume, taken] = [src, mine, gain, v];
  return true;
}

/** The volume of a taken element (0 to 1), without a click. */
export function setTakenVolume(level: number) {
  if (context && volume) volume.gain.setTargetAtTime(level, context.currentTime, 0.015);
}

/** The film plays (again): a browser may have paused the sound meanwhile (a phone call, sleep). */
export function wakeSound(v: HTMLVideoElement) {
  if (taken === v && context && context.state !== "running") context.resume().catch(() => {});
}

/** `v` goes away: nothing of it stays connected. */
export function releaseSound(v: HTMLVideoElement) {
  if (taken !== v) return;
  source?.disconnect();
  node?.disconnect();
  volume?.disconnect();
  source = node = volume = taken = null;
}
