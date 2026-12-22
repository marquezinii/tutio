package app.tutio.android

import java.nio.ShortBuffer
import kotlin.math.abs
import kotlin.math.exp
import kotlin.math.ln
import kotlin.math.log10
import kotlin.math.max
import kotlin.math.min
import kotlin.math.pow

/*
 * The arithmetic of the sound modes, with no Android in it (tested on the plain JVM). It does
 * what libmpv's filters do in the Windows app: the numbers of a mode are the same file
 * (crates/tutio-core/src/sound.json) and SoundTest holds this to what those filters measure
 * (crates/tutio-core/tests/sound-cases.json). The browser has its own copy, soundWorklet.ts.
 */

/** Turns loud passages down past a level, then the whole up (ffmpeg's `acompressor`). */
internal data class Squeeze(
  val thresholdDb: Double,
  val ratio: Double,
  val kneeDb: Double,
  val attackMs: Double,
  val releaseMs: Double,
  val makeupDb: Double,
)

/** What a sound mode does (`tutio_core::sound::Shape`); the default changes nothing. */
internal data class SoundShape(
  val voiceDb: Double = 0.0,
  val restDb: Double = 0.0,
  val rest: Squeeze? = null,
  val surround: Squeeze? = null,
  val stereo: Squeeze? = null,
  val ceilingDb: Double = SoundRules.CEILING_DB,
)

/** A mode, and how far the volume goes above 100 %. */
internal data class SoundAsk(val shape: SoundShape = SoundShape(), val boostDb: Double = 0.0)

internal object SoundRules {
  /** Full scale with room for what a converter draws between two samples. */
  const val CEILING_DB = -1.0
  /** Surround layouts folded here: 3.0 to 7.1. Android knows what to do with rarer ones. */
  val FOLDABLE = 3..8

  /** A surround film is folded here when only two channels are heard anyway. Android would fold
   * it too, but its own way: what goes past full scale there is cut off. */
  fun folds(channels: Int, spatialized: Boolean, routeChannels: Int) =
    channels in FOLDABLE && !spatialized && routeChannels <= 2

  /** Media3's own volume, which stops at 100 %. */
  fun playerVolume(volume: Double, muted: Boolean, ducked: Boolean): Float =
    (if (muted) 0.0 else (volume / 100.0).coerceIn(0.0, 1.0) * (if (ducked) 0.2 else 1.0)).toFloat()

  /** What a volume above 100 % adds, as mpv counts it (cubed): 130 % is 6.8 dB. */
  fun boostDb(volume: Double) = if (volume > 100.0) 60 * log10(volume / 100.0) else 0.0
}

private fun db(v: Double) = 10.0.pow(v / 20)

/** Follows a level and answers the gain for it: `acompressor` with its RMS detection. */
private class Follower(q: Squeeze, rate: Int) {
  private val threshold = q.thresholdDb * DB
  private val kneeStart = (q.thresholdDb - q.kneeDb / 2) * DB
  private val kneeStop = (q.thresholdDb + q.kneeDb / 2) * DB
  private val ratio = q.ratio
  private val makeup = db(q.makeupDb)
  private val attack = min(1.0, 4000 / (q.attackMs * rate))
  private val release = min(1.0, 4000 / (q.releaseMs * rate))
  private val quiet = exp(2 * kneeStart)
  var level = 0.0

  /** [peak]: the loudest channel of this frame. */
  fun gain(peak: Double): Double {
    val power = peak * peak
    level += (power - level) * (if (power > level) attack else release)
    if (level <= quiet) return makeup
    val x = 0.5 * ln(level)
    val y = if (x < kneeStop) {
      val over = x - kneeStart
      x + (1 / ratio - 1) * over * over / (2 * (kneeStop - kneeStart))
    } else {
      threshold + (x - threshold) / ratio
    }
    return exp(y - x) * makeup
  }

  private companion object {
    /** One dB of amplitude, in the natural logarithm's units. */
    val DB = ln(10.0) / 20
  }
}

/**
 * 16-bit PCM in, 16-bit PCM out, for one stream format. A stereo or mono film (or a surround one
 * that isn't folded) at 100 % in the original mode comes out bit by bit. Everything runs through
 * the same few milliseconds of delay, whatever is asked, so a change of mode or volume skips and
 * repeats nothing; it fades over in [FADE_MS].
 */
internal class SoundDsp(val rate: Int, val channels: Int, val folds: Boolean) {
  val outChannels = if (folds) 2 else channels
  /** Frames the limiter looks ahead: 5 ms. */
  val lookahead = max(1, rate / 200)

  // Every layout with a centre has it third (FL FR FC ...); four channels are a quad, without.
  private val centre = if (channels == 3 || channels >= 5) 2 else -1
  private val input = FloatArray(channels)
  private val mixed = DoubleArray(outChannels)
  private val faded = DoubleArray(outChannels)

  private var asked = SoundAsk()
  private var stage = Stage(asked)
  private var leaving: Stage? = null
  private val fade = max(1, rate * FADE_MS / 1000)
  private var fadeLeft = 0
  private val limiter = Limiter()

  /** Said before every [process]: a request that arrives during a fade starts after it. */
  fun ask(next: SoundAsk) {
    if (next == asked || leaving != null) return
    leaving = stage
    asked = next
    stage = Stage(next).also { it.learn(leaving!!) }
    fadeLeft = fade
  }

  /** The film jumped: what was held back belongs to another moment. */
  fun flush() {
    limiter.clear()
    leaving = null
    fadeLeft = 0
  }

  /** Reads [frames] frames from [src]; returns how many it wrote to [out]: as many, but for the
   * first [lookahead] - 1 after a start. */
  fun process(src: ShortBuffer, frames: Int, out: ShortBuffer): Int {
    var written = 0
    for (f in 0 until frames) {
      for (c in 0 until channels) input[c] = src.get() / FULL
      if (step(out)) written++
    }
    return written
  }

  /** The end of the film: the frames still held. */
  fun drain(out: ShortBuffer): Int {
    input.fill(0f)
    var written = 0
    for (f in 1 until lookahead) if (step(out)) written++
    limiter.clear()
    return written
  }

  private fun step(out: ShortBuffer): Boolean {
    var ceiling = stage.ceiling
    stage.render(input, mixed)
    leaving?.let { old ->
      old.render(input, faded)
      val t = 1 - fadeLeft.toDouble() / fade
      for (c in mixed.indices) mixed[c] = faded[c] + (mixed[c] - faded[c]) * t
      ceiling = old.ceiling + (ceiling - old.ceiling) * t
      if (--fadeLeft <= 0) leaving = null
    }
    return limiter.step(mixed, ceiling, out)
  }

  /** One mode's mix, before the limiter. */
  private inner class Stage(ask: SoundAsk) {
    private val shape = ask.shape
    private val boost = db(ask.boostDb)
    private val split = channels > 2 && centre >= 0
    private val untouched = !folds && ask.boostDb == 0.0 && shape == SoundShape()
    private val voice = db(shape.voiceDb)
    private val rest = db(shape.restDb)
    private val onRest = if (split) shape.rest?.let { Follower(it, rate) } else null
    private val onWhole = (if (split) shape.surround else shape.stereo)?.let { Follower(it, rate) }

    /** The highest sample to let out. What the volume adds is kept off it, as with mpv. */
    val ceiling = if (untouched) 1.0 else db(min(shape.ceilingDb + ask.boostDb, SoundRules.CEILING_DB))

    /** Starts from the level [old] was hearing, not from silence. */
    fun learn(old: Stage) {
      old.onRest?.let { onRest?.level = it.level }
      old.onWhole?.let { onWhole?.level = it.level }
    }

    fun render(x: FloatArray, y: DoubleArray) {
      if (untouched) {
        for (c in y.indices) y[c] = x[c].toDouble()
        return
      }
      if (folds) fold(x, y) else for (c in y.indices) y[c] = if (split && c == centre) 0.0 else x[c].toDouble()
      if (split) {
        val g = (onRest?.gain(loudest(y)) ?: 1.0) * rest
        for (c in y.indices) y[c] *= g
        val v = x[centre] * voice
        if (folds) {
          y[0] += v * HALF
          y[1] += v * HALF
        } else {
          y[centre] = v
        }
      }
      val g = (onWhole?.gain(loudest(y)) ?: 1.0) * boost
      for (c in y.indices) y[c] *= g
    }

    /** The standard fold (ITU-R BS.775) of everything but the centre: the surrounds 3 dB down on
     * their side, the one at the back on both, no LFE. */
    private fun fold(x: FloatArray, y: DoubleArray) {
      y[0] = x[0].toDouble()
      y[1] = x[1].toDouble()
      var c = when (channels) {
        3 -> return
        4 -> 2
        5 -> 3
        7 -> 5 // FL FR FC LFE BC SL SR, as FLAC and ffmpeg (DTS, TrueHD) have 6.1
        else -> 4 // after the centre and the LFE
      }
      while (c + 1 < channels) {
        y[0] += x[c] * HALF
        y[1] += x[c + 1] * HALF
        c += 2
      }
      if (channels == 7) {
        y[0] += x[4] * HALF * HALF
        y[1] += x[4] * HALF * HALF
      }
    }

    private fun loudest(y: DoubleArray): Double {
      var m = 0.0
      for (v in y) m = max(m, abs(v))
      return m
    }
  }

  /**
   * Turns down what would pass the ceiling, starting [lookahead] frames before it, so nothing is
   * ever cut off. The gain is the lowest one needed within the window (let go of slowly), averaged
   * over the window: no sample passes, and the gain never jumps.
   */
  private inner class Limiter {
    private val held = DoubleArray(lookahead * outChannels)
    private val needed = DoubleArray(lookahead)
    private val lowest = IntArray(lookahead) // a queue of places in `needed`, lowest first
    private var head = 0
    private var queued = 0
    private val eased = DoubleArray(lookahead) { 1.0 }
    private var sum = lookahead.toDouble()
    private var turned = 0 // how many of `eased` are below 1
    private var last = 1.0
    private var slope = 0.0
    private var at = 0
    private var seen = 0

    fun clear() {
      eased.fill(1.0)
      sum = lookahead.toDouble()
      turned = 0
      last = 1.0
      slope = 0.0
      at = 0
      seen = 0
      head = 0
      queued = 0
    }

    fun step(y: DoubleArray, ceiling: Double, out: ShortBuffer): Boolean {
      var peak = 0.0
      for (c in y.indices) {
        held[at * y.size + c] = y[c]
        peak = max(peak, abs(y[c]))
      }
      // The place about to be written over leaves the queue: it is the oldest, so the first.
      if (queued > 0 && lowest[head] == at) {
        head = (head + 1) % lookahead
        queued--
      }
      val need = if (peak > ceiling) ceiling / peak else 1.0
      needed[at] = need
      while (queued > 0 && needed[lowest[(head + queued - 1) % lookahead]] >= need) queued--
      lowest[(head + queued) % lookahead] = at
      queued++

      // Let go in a straight line, back to 1 in RELEASE_MS from the last peak (as ffmpeg's does).
      val floor = needed[lowest[head]]
      var now = min(1.0, last + slope)
      if (floor <= now) {
        now = floor
        slope = (1 - floor) / (RELEASE_MS / 1000.0 * rate)
      }
      last = now
      if (eased[at] < 1.0) turned--
      if (now < 1.0) turned++
      sum += now - eased[at]
      eased[at] = now
      // Exactly 1 again once nothing is turned down: an untouched film stays bit by bit.
      if (turned == 0) sum = lookahead.toDouble()

      at = (at + 1) % lookahead
      if (seen < lookahead) seen++
      if (seen < lookahead) return false
      val g = if (turned == 0) 1.0 else sum / lookahead
      for (c in y.indices) {
        val v = Math.round(held[at * y.size + c] * g * FULL).toInt()
        out.put(v.coerceIn(-32768, 32767).toShort())
      }
      return true
    }
  }

  private companion object {
    const val FULL = 32768f
    const val FADE_MS = 50
    const val RELEASE_MS = 50
    val HALF = Math.sqrt(0.5)
  }
}
