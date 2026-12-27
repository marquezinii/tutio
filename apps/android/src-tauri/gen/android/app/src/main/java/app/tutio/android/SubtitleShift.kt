package app.tutio.android

import android.os.Handler
import androidx.annotation.OptIn
import androidx.media3.common.C
import androidx.media3.common.Format
import androidx.media3.common.util.UnstableApi
import androidx.media3.exoplayer.ForwardingRenderer
import androidx.media3.exoplayer.Renderer
import androidx.media3.exoplayer.RendererConfiguration
import androidx.media3.exoplayer.RenderersFactory
import androidx.media3.exoplayer.audio.AudioRendererEventListener
import androidx.media3.exoplayer.metadata.MetadataOutput
import androidx.media3.exoplayer.source.MediaSource
import androidx.media3.exoplayer.source.SampleStream
import androidx.media3.exoplayer.text.TextOutput
import androidx.media3.exoplayer.video.VideoRendererEventListener

/**
 * Subtitle delay (mpv's `sub-delay`) for Media3, which has none of its own: the text renderer is
 * told a position [us] earlier than the player's, so a line due at 10.0 s shows at 10.0 s + the
 * delay. Positive: later; negative: earlier. It works on every subtitle track (side-loaded files
 * and the ones inside the video alike) without rebuilding the source, so a tap never stalls the
 * film, and the SubtitleView keeps getting its cues through onCues as before.
 *
 * Limits, all small:
 * - Earlier (negative) needs the lines already loaded. Side-loaded files are read whole; lines
 *   inside the video arrive with the buffer, which runs well ahead of the picture.
 * - Right after a seek with a positive delay, a line that began less than the delay before the
 *   new spot may be skipped (the player resumes reading at the last line before that spot).
 * - Moving the delay later while a line is on screen may drop that line; the next ones show on
 *   time.
 *
 * The renderer's clock starts at Media3's large base offset (MediaPeriodQueue
 * INITIAL_RENDERER_POSITION_OFFSET_US, 10^12 µs), so taking a few seconds off never goes below 0.
 * Written on the main thread, read on the playback thread: volatile.
 */
@OptIn(UnstableApi::class)
internal class SubtitleShift {
  @Volatile
  var us: Long = 0L

  /** The renderers [base] builds, with the text ones shifted. */
  fun wrap(base: RenderersFactory): RenderersFactory = object : RenderersFactory {
    override fun createRenderers(
      handler: Handler,
      video: VideoRendererEventListener,
      audio: AudioRendererEventListener,
      text: TextOutput,
      metadata: MetadataOutput,
    ): Array<Renderer> = base.createRenderers(handler, video, audio, text, metadata)
      .map { if (it.trackType == C.TRACK_TYPE_TEXT) Shifted(it) else it }
      .toTypedArray()

    override fun createSecondaryRenderer(
      renderer: Renderer,
      handler: Handler,
      video: VideoRendererEventListener,
      audio: AudioRendererEventListener,
      text: TextOutput,
      metadata: MetadataOutput,
    ): Renderer? = base.createSecondaryRenderer(renderer, handler, video, audio, text, metadata)
  }

  inner class Shifted(renderer: Renderer) : ForwardingRenderer(renderer) {
    override fun enable(
      configuration: RendererConfiguration,
      formats: Array<out Format>,
      stream: SampleStream,
      positionUs: Long,
      joining: Boolean,
      mayRenderStartOfStream: Boolean,
      startPositionUs: Long,
      offsetUs: Long,
      mediaPeriodId: MediaSource.MediaPeriodId,
    ) = super.enable(
      configuration, formats, stream, positionUs - us, joining, mayRenderStartOfStream,
      startPositionUs, offsetUs, mediaPeriodId,
    )

    override fun resetPosition(positionUs: Long, sampleStreamIsResetToKeyFrame: Boolean) =
      super.resetPosition(positionUs - us, sampleStreamIsResetToKeyFrame)

    override fun supportsResetPositionWithoutKeyFrameReset(positionUs: Long) =
      super.supportsResetPositionWithoutKeyFrameReset(positionUs - us)

    override fun render(positionUs: Long, elapsedRealtimeUs: Long) =
      super.render(positionUs - us, elapsedRealtimeUs)

    // Media3 tells its text renderer where the film ends, so a line that lasts past it doesn't
    // keep the player from ending, but only a renderer that is a TextRenderer itself, which this
    // one isn't. Every line read is enough: the picture and the sound decide the end, and lines
    // still show until then.
    override fun isEnded() = super.isEnded() || (isCurrentStreamFinal && hasReadStreamToEnd())
  }
}
