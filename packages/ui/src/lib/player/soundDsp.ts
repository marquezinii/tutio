// The arithmetic of the sound modes for the browser, where neither mpv nor Media3 is around. It
// does what libmpv's filters do in the Windows app and SoundDsp.kt in the Android one: a mode's
// numbers come from the core (crates/tutio-core/src/sound.json, through the worker's `web_sound`)
// and soundDsp.test.ts holds this to the same reference levels as the other two
// (crates/tutio-core/tests/sound-cases.json). soundWorklet.ts runs it on the audio thread.

/** Turns loud passages down past a level, then the whole up (ffmpeg's `acompressor`). */
export interface Squeeze {
  thresholdDb: number;
  ratio: number;
  kneeDb: number;
  attackMs: number;
  releaseMs: number;
  makeupDb: number;
}

/** What a sound mode does (`tutio_core::sound::Shape`). */
export interface SoundShape {
  voiceDb: number;
  restDb: number;
  rest: Squeeze | null;
  surround: Squeeze | null;
  stereo: Squeeze | null;
  ceilingDb: number;
}

/** Changes nothing. */
export const UNTOUCHED: SoundShape = { voiceDb: 0, restDb: 0, rest: null, surround: null, stereo: null, ceilingDb: -1 };

const FADE_MS = 50;
const RELEASE_MS = 50;
const HALF = Math.SQRT1_2;
/** One dB of amplitude, in the natural logarithm's units. */
const DB = Math.LN10 / 20;
const db = (v: number) => 10 ** (v / 20);

/** Follows a level and answers the gain for it. */
class Follower {
  level = 0;
  private threshold: number;
  private kneeStart: number;
  private kneeStop: number;
  private ratio: number;
  private makeup: number;
  private attack: number;
  private release: number;
  private quiet: number;

  constructor(q: Squeeze, rate: number) {
    this.threshold = q.thresholdDb * DB;
    this.kneeStart = (q.thresholdDb - q.kneeDb / 2) * DB;
    this.kneeStop = (q.thresholdDb + q.kneeDb / 2) * DB;
    this.ratio = q.ratio;
    this.makeup = db(q.makeupDb);
    this.attack = Math.min(1, 4000 / (q.attackMs * rate));
    this.release = Math.min(1, 4000 / (q.releaseMs * rate));
    this.quiet = Math.exp(2 * this.kneeStart);
  }

  /** `peak`: the loudest channel of this frame. */
  gain(peak: number): number {
    const power = peak * peak;
    this.level += (power - this.level) * (power > this.level ? this.attack : this.release);
    if (this.level <= this.quiet) return this.makeup;
    const x = 0.5 * Math.log(this.level);
    let y = this.threshold + (x - this.threshold) / this.ratio;
    if (x < this.kneeStop) {
      const over = x - this.kneeStart;
      y = x + ((1 / this.ratio - 1) * over * over) / (2 * (this.kneeStop - this.kneeStart));
    }
    return Math.exp(y - x) * this.makeup;
  }
}

function loudest(y: Float64Array): number {
  let m = 0;
  for (let c = 0; c < y.length; c++) m = Math.max(m, Math.abs(y[c]));
  return m;
}

/** One mode's mix, before the limiter. */
class Stage {
  readonly ceiling: number;
  private untouched: boolean;
  private split: boolean;
  private voice: number;
  private rest: number;
  private onRest: Follower | null;
  private onWhole: Follower | null;

  constructor(
    shape: SoundShape,
    rate: number,
    private channels: number,
    private folds: boolean,
  ) {
    // Every layout with a centre has it third (L R C ...); four channels are a quad, without.
    this.split = channels === 3 || channels >= 5;
    const shapes = shape.voiceDb || shape.restDb || shape.rest || shape.surround || shape.stereo;
    this.untouched = !folds && !shapes && shape.ceilingDb >= UNTOUCHED.ceilingDb;
    this.ceiling = this.untouched ? Infinity : db(Math.min(shape.ceilingDb, UNTOUCHED.ceilingDb));
    this.voice = db(shape.voiceDb);
    this.rest = db(shape.restDb);
    this.onRest = this.split && shape.rest ? new Follower(shape.rest, rate) : null;
    const whole = this.split ? shape.surround : shape.stereo;
    this.onWhole = whole ? new Follower(whole, rate) : null;
  }

  /** Starts from the level `old` was hearing, not from silence. */
  learn(old: Stage) {
    if (this.onRest && old.onRest) this.onRest.level = old.onRest.level;
    if (this.onWhole && old.onWhole) this.onWhole.level = old.onWhole.level;
  }

  render(x: Float64Array, y: Float64Array) {
    if (this.untouched) {
      y.set(x);
      return;
    }
    if (this.folds) this.fold(x, y);
    else {
      y.set(x);
      if (this.split) y[2] = 0;
    }
    if (this.split) {
      const g = (this.onRest?.gain(loudest(y)) ?? 1) * this.rest;
      for (let c = 0; c < y.length; c++) y[c] *= g;
      const v = x[2] * this.voice;
      if (this.folds) {
        y[0] += v * HALF;
        y[1] += v * HALF;
      } else y[2] = v;
    }
    if (this.onWhole) {
      const g = this.onWhole.gain(loudest(y));
      for (let c = 0; c < y.length; c++) y[c] *= g;
    }
  }

  /** The standard fold (ITU-R BS.775) of everything but the centre: the surrounds 3 dB down on
   * their side, the one at the back on both, no LFE. */
  private fold(x: Float64Array, y: Float64Array) {
    const n = this.channels;
    y[0] = x[0];
    y[1] = x[1];
    if (n === 3) return;
    let c = n === 4 ? 2 : n === 5 ? 3 : 4; // after the centre and the LFE
    for (; c + 1 < n; c += 2) {
      y[0] += x[c] * HALF;
      y[1] += x[c + 1] * HALF;
    }
    if (c < n) {
      y[0] += x[c] / 2;
      y[1] += x[c] / 2;
    }
  }
}

/**
 * Turns down what would pass the ceiling, starting `ahead` frames before it, so nothing is ever
 * cut off. The gain is the lowest one needed within the window (let go of slowly), averaged over
 * the window: no sample passes, and the gain never jumps.
 */
class Limiter {
  private held: Float64Array;
  private needed: Float64Array;
  /** A queue of places in `needed`, lowest first. */
  private lowest: Int32Array;
  private head = 0;
  private queued = 0;
  private eased: Float64Array;
  private sum: number;
  /** How many of `eased` are below 1. */
  private turned = 0;
  private last = 1;
  private release: number;
  private slope = 0;
  private at = 0;

  constructor(
    private ahead: number,
    private channels: number,
    rate: number,
  ) {
    this.held = new Float64Array(ahead * channels);
    this.needed = new Float64Array(ahead).fill(1);
    this.lowest = new Int32Array(ahead);
    this.eased = new Float64Array(ahead).fill(1);
    this.sum = ahead;
    this.release = (RELEASE_MS / 1000) * rate;
  }

  /** Takes the frame `y` and leaves in it the one from `ahead` - 1 frames ago, held in check. */
  step(y: Float64Array, ceiling: number) {
    const { ahead, channels, held, needed, lowest, eased, at } = this;
    const peak = loudest(y);
    for (let c = 0; c < channels; c++) held[at * channels + c] = y[c];
    // The place written over is the oldest one, so the queue's first if it is there at all.
    if (this.queued && lowest[this.head] === at) {
      this.head = (this.head + 1) % ahead;
      this.queued--;
    }
    const need = peak > ceiling ? ceiling / peak : 1;
    needed[at] = need;
    while (this.queued && needed[lowest[(this.head + this.queued - 1) % ahead]] >= need) this.queued--;
    lowest[(this.head + this.queued) % ahead] = at;
    this.queued++;

    // Let go in a straight line, back to 1 in RELEASE_MS from the last peak (as ffmpeg's does).
    const floor = needed[lowest[this.head]];
    let now = Math.min(1, this.last + this.slope);
    if (floor <= now) {
      now = floor;
      this.slope = (1 - floor) / this.release;
    }
    this.last = now;
    if (eased[at] < 1) this.turned--;
    if (now < 1) this.turned++;
    this.sum += now - eased[at];
    eased[at] = now;
    // Exactly 1 again once nothing is turned down.
    if (!this.turned) this.sum = ahead;

    this.at = (at + 1) % ahead;
    const g = this.turned ? this.sum / ahead : 1;
    for (let c = 0; c < channels; c++) y[c] = held[this.at * channels + c] * g;
  }
}

/** One stream's sound, `channels` in and the same (or, folded, two) out, always `latency` frames
 * late. A change of mode fades over in 50 ms and leaves no gap. */
export class SoundDsp {
  readonly outChannels: number;
  readonly latency: number;
  private x: Float64Array;
  private y: Float64Array;
  private faded: Float64Array;
  private asked = UNTOUCHED;
  private stage: Stage;
  private leaving: Stage | null = null;
  private fade: number;
  private fadeLeft = 0;
  private limiter: Limiter;

  constructor(
    readonly rate: number,
    readonly channels: number,
    readonly folds: boolean,
    first: SoundShape = UNTOUCHED,
  ) {
    this.outChannels = folds ? 2 : channels;
    const ahead = Math.max(1, Math.floor(rate / 200));
    this.latency = ahead - 1;
    this.x = new Float64Array(channels);
    this.y = new Float64Array(this.outChannels);
    this.faded = new Float64Array(this.outChannels);
    this.fade = Math.max(1, Math.floor((rate * FADE_MS) / 1000));
    this.asked = first;
    this.stage = this.stageFor(first);
    this.limiter = new Limiter(ahead, this.outChannels, rate);
  }

  private stageFor(shape: SoundShape) {
    return new Stage(shape, this.rate, this.channels, this.folds);
  }

  /** Asked before every `process`: a mode that arrives during a fade starts after it. */
  ask(shape: SoundShape) {
    if (shape === this.asked || this.leaving) return;
    this.leaving = this.stage;
    this.asked = shape;
    this.stage = this.stageFor(shape);
    this.stage.learn(this.leaving);
    this.fadeLeft = this.fade;
  }

  /** One block, a plane per channel. An input with no channels (paused) is silence. */
  process(input: Float32Array[], output: Float32Array[]) {
    const { x, y, faded } = this;
    const frames = output[0]?.length ?? 0;
    for (let i = 0; i < frames; i++) {
      for (let c = 0; c < this.channels; c++) x[c] = input[c]?.[i] ?? 0;
      this.stage.render(x, y);
      let ceiling = this.stage.ceiling;
      if (this.leaving) {
        this.leaving.render(x, faded);
        const t = 1 - this.fadeLeft / this.fade;
        for (let c = 0; c < y.length; c++) y[c] = faded[c] + (y[c] - faded[c]) * t;
        // An untouched stream has no ceiling of its own; full scale stands in while it fades.
        const [from, to] = [Math.min(1, this.leaving.ceiling), Math.min(1, ceiling)];
        ceiling = from + (to - from) * t;
        if (--this.fadeLeft <= 0) this.leaving = null;
      }
      this.limiter.step(y, ceiling);
      for (let c = 0; c < output.length; c++) output[c][i] = y[Math.min(c, y.length - 1)];
    }
  }
}
