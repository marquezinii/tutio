package app.tutio.android

import androidx.media3.common.MimeTypes
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** Characterization of the plugins' Android-free rules (Rules.kt), on the plain JVM. */
class RulesTest {
  /** Stands in for Media3's normalizer (it needs Android): knows two codes, as Media3 does. */
  private val media3 = { l: String -> mapOf("spa" to "es", "por" to "pt")[l.lowercase()] }

  @Test
  fun languages_are_compared_by_their_base() {
    fun base(l: String?) = MediaRules.baseLang(l, media3)
    for (l in listOf("spa", "es-ES", "es", "ES_es")) assertEquals(l, "es", base(l))
    for (l in listOf("por", "pob", "pt-BR", "pb", "PB", "pt_BR")) assertEquals(l, "pt", base(l))
    // What the normalizer doesn't know is kept as written, lowercased.
    assertEquals("eng", base("ENG"))
    assertNull(base(null))
    assertNull(base("  "))
  }

  @Test
  fun a_link_names_its_stream_type_in_a_segment_or_a_query() {
    // Media3 recognizes the endings itself.
    assertNull(MediaRules.streamMime("/a/index.M3U8", listOf("a", "index.M3U8")))
    assertNull(MediaRules.streamMime("/a/manifest.mpd", listOf("a", "manifest.mpd")))
    assertEquals(MimeTypes.APPLICATION_M3U8, MediaRules.streamMime("/play", listOf("play", "M3U8")))
    assertEquals(MimeTypes.APPLICATION_M3U8, MediaRules.streamMime("/p", listOf("p", "https://x/index.m3u8")))
    assertEquals(MimeTypes.APPLICATION_M3U8, MediaRules.streamMime("/index.m3u8/token", listOf("index.m3u8", "token")))
    assertEquals(MimeTypes.APPLICATION_MPD, MediaRules.streamMime("/v", listOf("v", "mpd")))
    // Folder names say nothing: progressive files live under them too.
    assertNull(MediaRules.streamMime("/hls/movie.mp4", listOf("hls", "movie.mp4")))
    assertNull(MediaRules.streamMime("/m3u8s/movie.mp4", listOf("m3u8s", "movie.mp4")))
    assertNull(MediaRules.streamMime(null, emptyList()))
  }

  @Test
  fun subtitles_are_typed_by_their_ending_and_default_to_subrip() {
    assertEquals(MimeTypes.TEXT_VTT, MediaRules.subtitleMime("/s/pt.VTT"))
    assertEquals(MimeTypes.TEXT_SSA, MediaRules.subtitleMime("/s/pt.ass"))
    assertEquals(MimeTypes.TEXT_SSA, MediaRules.subtitleMime("/s/pt.ssa"))
    assertEquals(MimeTypes.APPLICATION_TTML, MediaRules.subtitleMime("/s/pt.ttml"))
    assertEquals(MimeTypes.APPLICATION_TTML, MediaRules.subtitleMime("/s/pt.xml"))
    assertEquals(MimeTypes.APPLICATION_SUBRIP, MediaRules.subtitleMime("/s/pt.srt"))
    assertEquals(MimeTypes.APPLICATION_SUBRIP, MediaRules.subtitleMime("/subtitles/1234"))
    assertEquals(MimeTypes.APPLICATION_SUBRIP, MediaRules.subtitleMime(null))
  }

  @Test
  fun preferred_languages_keep_their_order_without_blanks() {
    assertArrayEquals(arrayOf("pt-BR", "pt", "en"), MediaRules.languageList(" pt-BR, pt,,en , "))
    assertArrayEquals(arrayOf<String>(), MediaRules.languageList(""))
  }

  private val min = 60 * 1000L

  @Test
  fun a_hold_lasts_at_most_half_an_hour_and_the_later_end_counts() {
    assertEquals(5 * min, UpdateRules.left(5 * min))
    assertEquals(30 * min, UpdateRules.left(30 * min))
    // Over, or further off than any hold: the phone restarted and the clock went back.
    assertEquals(0L, UpdateRules.left(0))
    assertEquals(0L, UpdateRules.left(-1))
    assertEquals(0L, UpdateRules.left(30 * min + 1))

    val now = 1_000_000L
    assertEquals(now + 30 * min, UpdateRules.holdUntil(now, 2 * 60 * min, 0))
    // A shorter second reason keeps the first one's end; a longer one moves it.
    assertEquals(now + 10 * min, UpdateRules.holdUntil(now, 5 * min, now + 10 * min))
    assertEquals(now + 20 * min, UpdateRules.holdUntil(now, 20 * min, now + 10 * min))
    // A stale end (from before a restart) is ignored.
    assertEquals(now + 5 * min, UpdateRules.holdUntil(now, 5 * min, now + 90 * min))
  }

  @Test
  fun three_quiet_failures_rest_for_a_day() {
    assertFalse(UpdateRules.tooManyFailures(2))
    assertTrue(UpdateRules.tooManyFailures(3))
    val day = UpdateRules.DAY_MS
    assertFalse(UpdateRules.restOver(failedAt = 0, now = day))
    assertTrue(UpdateRules.restOver(failedAt = 0, now = day + 1))
  }

  @Test
  fun a_tap_asked_for_is_waited_for_a_day() {
    val day = UpdateRules.DAY_MS
    assertTrue(UpdateRules.waitingForTap("confirm", confirmAt = 0, now = day - 1))
    assertFalse(UpdateRules.waitingForTap("confirm", confirmAt = 0, now = day))
    assertFalse(UpdateRules.waitingForTap("failed", confirmAt = 0, now = 1))
    assertFalse(UpdateRules.waitingForTap(null, confirmAt = 0, now = 1))
  }

  @Test
  fun only_androids_final_answers_stop_quiet_tries() {
    for (r in listOf("unverified", "incompatible", "device")) assertTrue(r, UpdateRules.refusesQuietly(r))
    for (r in listOf(null, "confirm", "failed", "space", "ok")) assertFalse("$r", UpdateRules.refusesQuietly(r))
  }

  @Test
  fun a_commit_is_still_installing_for_two_minutes() {
    assertFalse(UpdateRules.committing(null, 5))
    assertTrue(UpdateRules.committing(100, 100))
    assertTrue(UpdateRules.committing(0, 2 * min - 1))
    assertFalse(UpdateRules.committing(0, 2 * min))
    // The clock went back: the phone restarted, that install is long over.
    assertFalse(UpdateRules.committing(500, 100))
  }
}
