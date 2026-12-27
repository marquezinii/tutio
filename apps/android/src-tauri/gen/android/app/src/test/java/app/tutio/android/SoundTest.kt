package app.tutio.android

import androidx.media3.common.C
import androidx.media3.common.audio.AudioProcessor.AudioFormat
import com.fasterxml.jackson.databind.JsonNode
import com.fasterxml.jackson.databind.ObjectMapper
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.nio.ShortBuffer
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.log10
import kotlin.math.max
import kotlin.math.pow
import kotlin.math.sin
import kotlin.math.sqrt

/** The Android player's sound against the same numbers and the same reference levels as the
 * Windows one (what libmpv's filters measure): docs/som.md. */
class SoundTest {
  private val core = generateSequence(File("").absoluteFile) { it.parentFile }
    .map { File(it, "crates/tutio-core") }
    .first { it.isDirectory }
  private val modes: JsonNode = ObjectMapper().readTree(File(core, "src/sound.json"))

  private fun shape(mode: String): SoundShape {
    val o = modes.get(mode)
    fun squeeze(name: String) = o.get(name).takeUnless { it.isNull }?.let {
      fun n(k: String) = it.get(k).asDouble()
      Squeeze(n("thresholdDb"), n("ratio"), n("kneeDb"), n("attackMs"), n("releaseMs"), n("makeupDb"))
    }
    return SoundShape(
      o.get("voiceDb").asDouble(), o.get("restDb").asDouble(), squeeze("rest"), squeeze("surround"), squeeze("stereo"),
      o.get("ceilingDb").asDouble(),
    )
  }

  /** A sine of this RMS level (dBFS; -120 is silence). */
  private fun sine(i: Int, hz: Double, db: Double) = 10.0.pow(db / 20) * sqrt(2.0) * sin(2 * PI * hz * i / RATE)

  private fun pcm(frames: Int, channels: Int, at: (Int, Int) -> Double) =
    ShortArray(frames * channels) { (at(it / channels, it % channels) * 32768).coerceIn(-32768.0, 32767.0).toInt().toShort() }

  /** Everything [dsp] makes of [film], in pieces of [piece] frames, as Media3 hands them over. */
  private fun play(dsp: SoundDsp, film: ShortArray, piece: Int = 1024, before: (Int) -> SoundAsk): ShortArray {
    val out = ShortBuffer.allocate(film.size / dsp.channels * dsp.outChannels)
    val src = ShortBuffer.wrap(film)
    var at = 0
    while (src.hasRemaining()) {
      val n = minOf(piece, src.remaining() / dsp.channels)
      dsp.ask(before(at))
      dsp.process(src, n, out)
      at += n
    }
    dsp.drain(out)
    assertFalse("a frame is missing", out.hasRemaining())
    return out.array()
  }

  private fun settled(shape: SoundShape, boost: Double = 0.0, channels: Int = 2, folds: Boolean = false) =
    SoundDsp(RATE, channels, folds).also {
      // The mode was chosen before the film: past its fade, with nothing heard yet.
      val quiet = ShortArray(4800 * channels)
      it.ask(SoundAsk(shape, boost))
      it.process(ShortBuffer.wrap(quiet), 4800, ShortBuffer.allocate(4800 * it.outChannels))
      it.flush()
    }

  private fun level(out: ShortArray, channels: Int, from: Int, to: Int): Double {
    var sum = 0.0
    for (i in from until to) sum += (out[i * channels] / 32768.0).pow(2)
    return 10 * log10(max(sum / (to - from), 1e-12))
  }

  @Test
  fun every_mode_sounds_as_it_does_on_windows() {
    val cases = ObjectMapper().readTree(File(core, "tests/sound-cases.json"))
    assertEquals(27, cases.size())
    var worst = 0.0
    for (case in cases) {
      val surround = case.get("layout").asText() == "5.1"
      val channels = if (surround) 6 else 2
      val starts = case.get("tones").runningFold(0.0) { t, tone -> t + tone.get(0).asDouble() }
      val film = pcm((starts.last() * RATE).toInt(), channels) { i, c ->
        val tone = case.get("tones").get(starts.indexOfLast { it <= i.toDouble() / RATE })
        when {
          c < 2 -> sine(i, 3000.0, tone.get(2).asDouble())
          c == 2 -> sine(i, 1000.0, tone.get(1).asDouble())
          else -> 0.0
        }
      }
      val shape = shape(case.get("mode").asText())
      val out = play(settled(shape, channels = channels, folds = surround), film) { SoundAsk(shape) }
      for (heard in case.get("heard")) {
        val at = heard.get(0).asDouble()
        val to = (at * RATE).toInt()
        val got = level(out, 2, to - 960, to)
        val off = abs(got - heard.get(1).asDouble())
        worst = max(worst, off)
        assertTrue("${case.get("mode")} ${case.get("tones")} at $at s: $got, not ${heard.get(1)}", off < 0.4)
      }
    }
    println("furthest from Windows: %.2f dB".format(worst))
  }

  @Test
  fun an_untouched_film_comes_out_bit_by_bit() {
    val random = java.util.Random(1)
    for (channels in listOf(1, 2, 6)) {
      val film = ShortArray(20_000 * channels) { (random.nextInt(65536) - 32768).toShort() }
      val dsp = SoundDsp(RATE, channels, false)
      assertArrayEquals(film, play(dsp, film, piece = 777) { SoundAsk() })
    }
  }

  @Test
  fun nothing_ever_passes_the_ceiling() {
    // Every channel at full scale, in step: the worst a fold can get.
    for ((channels, folds) in listOf(1 to false, 2 to false, 3 to true, 4 to true, 5 to true, 6 to true, 7 to true, 8 to true, 6 to false)) {
      val film = pcm(RATE, channels) { i, _ -> if (i < RATE / 2) 0.0 else sine(i, 440.0, -3.02) }
      for (mode in listOf("original", "voices", "night")) for (volume in listOf(100.0, 130.0)) {
        val ask = SoundAsk(shape(mode), SoundRules.boostDb(volume))
        if (ask == SoundAsk() && !folds) continue
        val out = play(SoundDsp(RATE, channels, folds), film) { ask }
        val peak = 20 * log10(out.maxOf { abs(it.toInt()) } / 32768.0)
        assertTrue("$channels $mode $volume: $peak dBFS", peak <= -0.99)
      }
    }
  }

  @Test
  fun above_100_the_volume_adds_what_it_does_on_windows() {
    val film = pcm(RATE, 2) { i, _ -> sine(i, 1000.0, -30.0) }
    val out = play(settled(SoundShape(), SoundRules.boostDb(130.0)), film) { SoundAsk(boostDb = SoundRules.boostDb(130.0)) }
    assertEquals(-30 + 6.84, level(out, 2, RATE / 2, RATE), 0.05)
    assertEquals(0.0, SoundRules.boostDb(100.0), 0.0)
    assertEquals(0.0, SoundRules.boostDb(40.0), 0.0)
  }

  @Test
  fun a_change_during_the_film_is_a_fade_with_nothing_missing() {
    val film = pcm(4 * RATE, 6) { i, c -> if (c == 2) sine(i, 1000.0, -20.0) else 0.0 }
    val asks = listOf("original" to 100.0, "voices" to 100.0, "night" to 100.0, "night" to 130.0, "original" to 115.0, "original" to 100.0)
    // `play` also checks that as many frames come out as went in.
    val out = play(SoundDsp(RATE, 6, true), film) { at ->
      val (mode, volume) = asks[minOf(at * 2 / RATE, asks.size - 1)]
      SoundAsk(shape(mode), SoundRules.boostDb(volume))
    }
    // Whole turns of the tone, 5 ms each: no hole, no click, no step.
    val levels = (0 until 4 * RATE / 240).map { level(out, 2, it * 240, it * 240 + 240) }
    val step = levels.zipWithNext { a, b -> abs(a - b) }.drop(2).max()
    println("largest step between two 5 ms windows: %.2f dB".format(step))
    assertTrue("$step dB", step < 1.5)
  }

  @Test
  fun surround_is_folded_only_for_two_speakers() {
    assertTrue(SoundRules.folds(6, spatialized = false, routeChannels = 2))
    assertTrue(SoundRules.folds(8, spatialized = false, routeChannels = 2))
    assertFalse("stereo", SoundRules.folds(2, spatialized = false, routeChannels = 2))
    assertFalse("spatial audio wants every channel", SoundRules.folds(6, spatialized = true, routeChannels = 2))
    assertFalse("a receiver", SoundRules.folds(6, spatialized = false, routeChannels = 8))
    assertFalse("7.1.4", SoundRules.folds(12, spatialized = false, routeChannels = 2))
  }

  /** Each channel alone, folded: how loud it is on the left and on the right (dB; null: silent). */
  @Test
  fun the_surrounds_are_folded_to_their_own_side() {
    val layouts = mapOf(
      6 to "FL FR FC LFE SL SR",
      7 to "FL FR FC LFE BC SL SR",
      8 to "FL FR FC LFE BL BR SL SR",
    )
    for ((channels, layout) in layouts) layout.split(" ").forEachIndexed { at, name ->
      val film = pcm(RATE / 2, channels) { i, c -> if (c == at) sine(i, 1000.0, -20.0) else 0.0 }
      val out = play(settled(SoundShape(), channels = channels, folds = true), film) { SoundAsk() }
      val heard = listOf(out, out.copyOfRange(1, out.size - 1)).map { level(it, 2, RATE / 4, RATE / 4 + 4800) + 20 }
      val (left, right) = when (name) {
        "FL" -> 0.0 to null
        "FR" -> null to 0.0
        "FC" -> -3.0 to -3.0
        "BC" -> -6.0 to -6.0
        "SL", "BL" -> -3.0 to null
        "SR", "BR" -> null to -3.0
        else -> null to null
      }
      for ((got, want) in heard.zip(listOf(left, right))) {
        if (want == null) assertTrue("$channels $name: $got", got < -60) else assertEquals("$channels $name", want, got, 0.1)
      }
    }
  }

  @Test
  fun the_player_itself_stops_at_100() {
    assertEquals(1f, SoundRules.playerVolume(130.0, muted = false, ducked = false))
    assertEquals(0.4f, SoundRules.playerVolume(40.0, muted = false, ducked = false))
    assertEquals(0f, SoundRules.playerVolume(130.0, muted = true, ducked = false))
    assertEquals(0.2f, SoundRules.playerVolume(130.0, muted = false, ducked = true))
  }

  /** The processor as Media3 drives it: configure, flush, buffers in, the end, buffers out. */
  @Test
  fun the_processor_gives_media3_every_frame_and_ends() {
    val processor = SoundProcessor { channels, _ -> channels > 2 }
    assertFalse(processor.touches())
    val format = processor.configure(AudioFormat(RATE, 6, C.ENCODING_PCM_16BIT))
    assertEquals(2, format.channelCount)
    assertTrue(processor.isActive)
    for (turn in 0..1) {
      processor.flush()
      if (turn == 1) processor.ask(shape = shape("night"), boostDb = SoundRules.boostDb(120.0))
      val film = pcm(10_000, 6) { i, c -> if (c == 2) sine(i, 1000.0, -20.0) else 0.0 }
      val input = ByteBuffer.allocateDirect(film.size * 2).order(ByteOrder.nativeOrder())
      input.asShortBuffer().put(film)
      var bytes = 0
      while (input.hasRemaining()) {
        val piece = input.duplicate().order(ByteOrder.nativeOrder())
        piece.limit(minOf(input.limit(), input.position() + 1200))
        processor.queueInput(piece)
        assertFalse(piece.hasRemaining())
        input.position(piece.position())
        bytes += processor.output.remaining()
      }
      assertFalse(processor.isEnded)
      processor.queueEndOfStream()
      assertFalse("the tail is still to come", processor.isEnded)
      bytes += processor.output.remaining()
      assertTrue(processor.isEnded)
      assertEquals(10_000 * 4, bytes)
    }
    assertTrue(processor.touches())
    processor.reset()
  }

  private companion object {
    const val RATE = 48_000
  }
}
