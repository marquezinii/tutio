package app.tutio.android

import android.content.Context
import android.media.AudioDeviceInfo
import android.media.AudioFormat as PlatformFormat
import android.media.AudioManager
import android.media.Spatializer
import android.os.Build
import androidx.annotation.OptIn
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.Format
import androidx.media3.common.MimeTypes
import androidx.media3.common.audio.AudioProcessor.AudioFormat
import androidx.media3.common.audio.AudioProcessor.UnhandledAudioFormatException
import androidx.media3.common.audio.BaseAudioProcessor
import androidx.media3.common.util.UnstableApi
import androidx.media3.common.util.Util
import androidx.media3.exoplayer.audio.AudioSink
import androidx.media3.exoplayer.audio.DefaultAudioSink
import androidx.media3.exoplayer.audio.ForwardingAudioSink
import org.json.JSONObject
import java.nio.ByteBuffer

/**
 * What Tutio does to the sound on Android, inside Media3: the sound modes, the fold from surround
 * to two speakers and the volume above 100 %. The arithmetic is [SoundDsp]'s (SoundDsp.kt), with
 * no Android in it; here it meets Media3's audio sink. Inside the app rather than with Android's
 * own effects (DynamicsProcessing, LoudnessEnhancer): those need Android 9, are missing or
 * different on some phones, know nothing of a film's centre channel, and hang on an audio
 * session, which [PlayerPlugin] changes during calls.
 */
@OptIn(UnstableApi::class)
internal class SoundProcessor(private val folds: (channels: Int, rate: Int) -> Boolean) : BaseAudioProcessor() {
  /** Written on the main thread, read on the playback thread. */
  @Volatile
  private var asked = SoundAsk()
  private var dsp: SoundDsp? = null
  private var tailLeft = false

  fun ask(shape: SoundShape = asked.shape, boostDb: Double = asked.boostDb) {
    asked = SoundAsk(shape, boostDb)
  }

  /** Whether the sound has to be decoded to be as asked: a receiver can't be given it as it is. */
  fun touches() = asked != SoundAsk()

  override fun onConfigure(inputAudioFormat: AudioFormat): AudioFormat {
    if (inputAudioFormat.encoding != C.ENCODING_PCM_16BIT) throw UnhandledAudioFormatException(inputAudioFormat)
    val channels = inputAudioFormat.channelCount
    val out = if (folds(channels, inputAudioFormat.sampleRate)) 2 else channels
    return AudioFormat(inputAudioFormat.sampleRate, out, C.ENCODING_PCM_16BIT)
  }

  override fun onFlush() {
    val (rate, channels) = inputAudioFormat.sampleRate to inputAudioFormat.channelCount
    val folded = outputAudioFormat.channelCount != channels
    val same = dsp?.takeIf { it.rate == rate && it.channels == channels && it.folds == folded }
    if (same != null) same.flush() else dsp = if (rate > 0) SoundDsp(rate, channels, folded) else null
    tailLeft = false
  }

  override fun onReset() {
    dsp = null
    tailLeft = false
  }

  override fun queueInput(inputBuffer: ByteBuffer) {
    val dsp = dsp ?: return
    val frames = inputBuffer.remaining() / (2 * dsp.channels)
    if (frames == 0) return
    dsp.ask(asked)
    val out = replaceOutputBuffer(frames * dsp.outChannels * 2)
    val written = dsp.process(inputBuffer.asShortBuffer(), frames, out.asShortBuffer())
    inputBuffer.position(inputBuffer.position() + frames * 2 * dsp.channels)
    out.limit(out.position() + written * dsp.outChannels * 2)
  }

  // The limiter looks a few ms ahead: what it still holds when the film ends comes out then.
  override fun onQueueEndOfStream() {
    tailLeft = true
  }

  override fun isEnded() = super.isEnded() && !tailLeft

  override fun getOutput(): ByteBuffer {
    val dsp = dsp
    if (super.isEnded() && tailLeft && dsp != null) {
      tailLeft = false
      val out = replaceOutputBuffer(dsp.lookahead * dsp.outChannels * 2)
      val written = dsp.drain(out.asShortBuffer())
      out.limit(out.position() + written * dsp.outChannels * 2)
    }
    return super.getOutput()
  }
}

/** The sink with [processor] in it. Dolby and DTS still go undecoded to a receiver that takes
 * them, but only while nothing has to be done to the sound. */
@OptIn(UnstableApi::class)
internal fun soundSink(context: Context, processor: SoundProcessor): AudioSink {
  val sink = DefaultAudioSink.Builder(context).setAudioProcessors(arrayOf(processor)).build()
  return object : ForwardingAudioSink(sink) {
    private fun refuses(format: Format) = format.sampleMimeType != MimeTypes.AUDIO_RAW && processor.touches()

    override fun supportsFormat(format: Format) = !refuses(format) && super.supportsFormat(format)

    override fun getFormatSupport(format: Format) =
      if (refuses(format)) AudioSink.SINK_FORMAT_UNSUPPORTED else super.getFormatSupport(format)
  }
}

/** Whether a surround film has to be folded here: nothing after us puts its channels to use. */
@OptIn(UnstableApi::class)
internal fun foldsHere(context: Context, channels: Int, rate: Int): Boolean {
  if (channels !in SoundRules.FOLDABLE) return false
  val audio = context.getSystemService(Context.AUDIO_SERVICE) as AudioManager
  return SoundRules.folds(channels, spatialized(audio, channels, rate), routeChannels(audio))
}

/** The most channels an HDMI output takes (a TV, a receiver); 2 for a phone's own speakers and
 * for headphones. */
private fun routeChannels(audio: AudioManager): Int =
  audio.getDevices(AudioManager.GET_DEVICES_OUTPUTS)
    .filter { it.type in listOf(AudioDeviceInfo.TYPE_HDMI, AudioDeviceInfo.TYPE_HDMI_ARC, AudioDeviceInfo.TYPE_HDMI_EARC) }
    .flatMap { it.channelCounts.asList() }
    .maxOrNull() ?: 2

/** Spatial audio (Android 12L on, on phones that have it): Android turns every channel into
 * sound around the head, so it gets them all. */
private fun spatialized(audio: AudioManager, channels: Int, rate: Int): Boolean {
  if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S_V2) return false
  val spatializer = audio.spatializer
  if (spatializer.immersiveAudioLevel == Spatializer.SPATIALIZER_IMMERSIVE_LEVEL_NONE) return false
  val format = PlatformFormat.Builder()
    .setEncoding(PlatformFormat.ENCODING_PCM_16BIT)
    .setSampleRate(rate)
    .setChannelMask(Util.getAudioTrackChannelConfig(channels))
    .build()
  return spatializer.isAvailable && spatializer.isEnabled &&
    spatializer.canBeSpatialized(AudioAttributes.DEFAULT.platformAudioAttributes, format)
}

/** The mode's numbers as Rust sends them (`tutio_core::sound`, sound.json's names). */
internal fun soundShape(o: JSONObject): SoundShape {
  fun squeeze(name: String) = o.optJSONObject(name)?.let {
    Squeeze(
      thresholdDb = it.getDouble("thresholdDb"),
      ratio = it.getDouble("ratio"),
      kneeDb = it.getDouble("kneeDb"),
      attackMs = it.getDouble("attackMs"),
      releaseMs = it.getDouble("releaseMs"),
      makeupDb = it.getDouble("makeupDb"),
    )
  }
  return SoundShape(
    voiceDb = o.getDouble("voiceDb"),
    restDb = o.getDouble("restDb"),
    rest = squeeze("rest"),
    surround = squeeze("surround"),
    stereo = squeeze("stereo"),
    ceilingDb = o.getDouble("ceilingDb"),
  )
}
