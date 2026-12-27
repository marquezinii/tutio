package app.tutio.android

import android.net.Uri
import androidx.annotation.OptIn
import androidx.media3.common.Format
import androidx.media3.common.MediaItem
import androidx.media3.common.MimeTypes
import androidx.media3.common.util.UnstableApi
import androidx.media3.extractor.text.DefaultSubtitleParserFactory
import androidx.media3.extractor.text.SubtitleParser
import java.io.IOException

/**
 * Subtitles that arrive while the film plays (mpv's `sub-add`). ExoPlayer reads which tracks a
 * source has once, as it opens, and opening the film again for each batch of subtitles would throw
 * its buffer away: a stall in every film. So every film opens with empty slots among its tracks,
 * and a subtitle takes the next one. Media3 opens a subtitle's address, and picks its parser, only
 * when its track is switched on, and by then the slot knows its file.
 *
 * An empty slot is never listed (`PlayerPlugin.numbered`), and Media3 never switches one on by
 * itself: it has no language to go by.
 *
 * Filled on the main thread, read on the ones that load: an immutable list in a volatile.
 */
@OptIn(UnstableApi::class)
internal class SideSubtitles {
  class File(val uri: Uri, val mime: String, val title: String?, val lang: String?)

  @Volatile
  private var files: List<File> = emptyList()

  /** False when every slot is taken. */
  fun add(file: File): Boolean {
    if (files.size >= SideRules.SLOTS) return false
    files = files + file
    return true
  }

  fun clear() {
    files = emptyList()
  }

  /** The file in a slot's track; null when it is empty, or the track is one of the video's own. */
  fun of(track: Format): File? = SideRules.slot(track.id)?.let { files.getOrNull(it) }

  /** The slots, for the film's `MediaItem`. SubRip stands for any of them: every kind of file
   * replaces its lines on the screen the same way, all the track has to say beforehand. */
  fun slots(): List<MediaItem.SubtitleConfiguration> = List(SideRules.SLOTS) { n ->
    val name = SideRules.name(n)
    MediaItem.SubtitleConfiguration.Builder(Uri.parse(name)).setId(name).setMimeType(MimeTypes.APPLICATION_SUBRIP).build()
  }

  /** The address to open for `uri`: a slot's file, or `uri` itself. */
  fun resolve(uri: Uri): Uri {
    if (uri.scheme != SideRules.SCHEME) return uri
    return SideRules.slot(uri.toString())?.let { files.getOrNull(it) }?.uri ?: throw IOException("empty subtitle slot")
  }

  /** Media3's own parsers, each slot's by what its file is. */
  fun parsers(): SubtitleParser.Factory = object : SubtitleParser.Factory {
    private val media3 = DefaultSubtitleParserFactory()

    private fun real(track: Format): Format =
      of(track)?.let { track.buildUpon().setSampleMimeType(it.mime).build() } ?: track

    override fun supportsFormat(format: Format) = media3.supportsFormat(real(format))

    override fun getCueReplacementBehavior(format: Format) = media3.getCueReplacementBehavior(real(format))

    override fun create(format: Format): SubtitleParser = media3.create(real(format))
  }
}
