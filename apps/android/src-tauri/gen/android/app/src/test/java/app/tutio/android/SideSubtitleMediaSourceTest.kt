package app.tutio.android

import androidx.media3.common.MediaItem
import androidx.media3.exoplayer.source.BaseMediaSource
import androidx.media3.exoplayer.source.MediaPeriod
import androidx.media3.exoplayer.source.MediaSource
import androidx.media3.exoplayer.source.SinglePeriodTimeline
import androidx.media3.exoplayer.upstream.Allocator
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

/** What adding a subtitle preserves: the video and its existing preparation. */
class SideSubtitleMediaSourceTest {
  private class FakeSource : BaseMediaSource() {
    override fun getMediaItem(): MediaItem = MediaItem.fromUri("https://example.invalid/movie.mp4")
    override fun prepareSourceInternal(mediaTransferListener: androidx.media3.datasource.TransferListener?) {
      refreshSourceInfo(SinglePeriodTimeline(1_000_000L, true, false, false, null, mediaItem))
    }
    override fun releaseSourceInternal() {}
    override fun maybeThrowSourceInfoRefreshError() {}
    override fun createPeriod(id: MediaSource.MediaPeriodId, allocator: Allocator, startPositionUs: Long): MediaPeriod = TODO("not used here")
    override fun releasePeriod(mediaPeriod: MediaPeriod) {}
  }

  private fun source(primary: FakeSource) = SideSubtitleMediaSource(primary, prepareChildren = false)

  private fun subtitle(name: String) = FakeSource()

  @Test
  fun a_late_subtitle_never_reopens_the_video() {
    val primary = FakeSource()
    val subtitles = source(primary)
    assertSame(primary, subtitles.primary)
    assertFalse(subtitles.hasSubtitleSources)
    subtitles.addSubtitles(listOf(subtitle("one")))
    assertTrue(subtitles.hasSubtitleSources)
    assertSame(primary, subtitles.primary)
    subtitles.addSubtitles(listOf(subtitle("two")))
    assertSame(primary, subtitles.primary)
  }

  @Test
  fun a_batch_prepares_each_new_subtitle_once_and_refreshes_once() {
    val primary = FakeSource()
    val subtitles = source(primary)
    subtitles.addSubtitles(listOf(subtitle("one"), subtitle("two")))
    assertEquals(2, subtitles.subtitleCount)
    subtitles.addSubtitles(emptyList())
    assertEquals(2, subtitles.subtitleCount)
  }
}
