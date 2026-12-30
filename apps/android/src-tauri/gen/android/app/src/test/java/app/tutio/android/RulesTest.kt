package app.tutio.android

import android.content.pm.PackageInstaller
import android.text.style.AbsoluteSizeSpan
import android.text.style.BackgroundColorSpan
import android.text.style.ForegroundColorSpan
import android.text.style.RelativeSizeSpan
import android.text.style.StyleSpan
import android.text.style.TypefaceSpan
import android.text.style.UnderlineSpan
import androidx.media3.common.C
import androidx.media3.common.MimeTypes
import androidx.media3.common.text.RubySpan
import androidx.media3.common.text.TextEmphasisSpan
import java.io.IOException
import java.net.ConnectException
import java.net.SocketTimeoutException
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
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
  fun a_network_is_known_by_what_stays_the_same_on_it() {
    val wifi = setOf("wifi")
    val home = NetworkRules.name(wifi, listOf("192.168.1.1", "fe80::1%wlan0"), listOf("192.168.1.1", "2804:14c:1::1"), null)
    assertEquals("wifi|192.168.1.1|fe80::1", home)
    // Another day: in another order, and with another address lent by the provider.
    assertEquals(home, NetworkRules.name(wifi, listOf("fe80::1%wlan1", "192.168.1.1"), listOf("2804:14c:9::1", "192.168.1.1"), " "))
    // Another router at the same usual address.
    assertNotEquals(home, NetworkRules.name(wifi, listOf("192.168.1.1", "fe80::2%wlan0"), listOf("192.168.1.1"), null))
    assertNotEquals(home, NetworkRules.name(setOf("wifi", "vpn"), listOf("192.168.1.1", "fe80::1%wlan0"), listOf("192.168.1.1"), null))
    assertEquals("wifi|10.0.0.1|hotel.example", NetworkRules.name(wifi, listOf("10.0.0.1"), emptyList(), "hotel.example"))
    // Mobile data is one network, wherever the phone is.
    assertEquals("cell", NetworkRules.name(setOf("cell"), listOf("10.31.7.9"), listOf("8.8.8.8"), null))
    assertNull(NetworkRules.name(emptySet(), emptyList(), emptyList(), null))
  }

  @Test
  fun a_subtitle_keeps_its_italics_and_leaves_the_rest_to_the_person() {
    for (span in listOf(StyleSpan::class.java, UnderlineSpan::class.java, RubySpan::class.java, TextEmphasisSpan::class.java))
      assertTrue(span.simpleName, LineRules.keeps(span))
    for (span in listOf(ForegroundColorSpan::class.java, BackgroundColorSpan::class.java, TypefaceSpan::class.java, RelativeSizeSpan::class.java, AbsoluteSizeSpan::class.java))
      assertFalse(span.simpleName, LineRules.keeps(span))
  }

  @Test
  fun only_this_phones_engine_is_waited_for_without_end() {
    assertTrue(EngineRules.serves("http://127.0.0.1:50123/token/hash/0"))
    for (url in listOf("https://127.0.0.1.example/f.mkv", "http://127.0.0.1.example/f.mkv", "https://a.example/?u=http://127.0.0.1:1/f"))
      assertFalse(url, EngineRules.serves(url))
  }

  @Test
  fun a_torrent_with_no_new_piece_is_asked_again_for_as_long_as_it_takes() {
    // As Media3 hands it over: the timeout is the cause of its own exception.
    val silent = IOException(SocketTimeoutException("timeout"))
    for (n in listOf(1, 4, 5000)) assertEquals(250L, EngineRules.retryDelayMs(silent, n, 5000L))
  }

  @Test
  fun an_engine_that_is_gone_fails_after_a_few_tries() {
    val refused = IOException(ConnectException("refused"))
    for (n in 1..3) assertEquals(1000L, EngineRules.retryDelayMs(refused, n, 1000L))
    assertEquals(C.TIME_UNSET, EngineRules.retryDelayMs(refused, 4, 3000L))
    // What Media3 never tries again.
    assertEquals(C.TIME_UNSET, EngineRules.retryDelayMs(IOException("broken file"), 1, C.TIME_UNSET))
  }

  @Test
  fun a_subtitle_slot_is_known_by_its_track() {
    for (n in listOf(0, 7, SideRules.SLOTS - 1)) {
      assertEquals(n, SideRules.slot(SideRules.name(n)))
      assertEquals(n, SideRules.slot("3:" + SideRules.name(n)))
    }
    // The video's own tracks: a file's, a playlist's rendition, one with no id.
    for (id in listOf("3", "0:3", "subs:Portuguese", "subs:2", "tutio-sub:", "", null)) assertNull(id, SideRules.slot(id))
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

  @Test
  fun the_end_comes_after_the_place_it_is_at() {
    assertEquals(listOf("time-pos" to 600.181, "eof-reached" to true), MediaRules.atEnd(600_181L))
  }

  @Test
  fun a_seek_lands_inside_the_title() {
    // A minute into a ten-minute title, unless said otherwise.
    fun target(seconds: Double, relative: Boolean = false, percent: Double? = null, duration: Long? = 600_000L) =
      MediaRules.seekTarget(position = 60_000L, duration = duration, seconds = seconds, relative = relative, percent = percent)

    assertEquals(42_500L, target(42.5))
    assertEquals(70_000L, target(10.0, relative = true))
    assertEquals(50_000L, target(-10.0, relative = true))
    // Never before the start nor past the end.
    assertEquals(0L, target(-90.0, relative = true))
    assertEquals(600_000L, target(900.0))
    // A length not known yet caps nothing.
    assertEquals(900_000L, target(900.0, duration = null))
    // Keys 0-9: a share of the title, whatever the seconds say.
    assertEquals(300_000L, target(5.0, relative = true, percent = 50.0))
    assertEquals(600_000L, target(0.0, percent = 250.0))
    assertEquals(0L, target(0.0, percent = -5.0))
    // A share of an unknown length is nothing to aim at.
    assertNull(target(0.0, percent = 50.0, duration = null))
  }

  @Test
  fun only_a_live_stream_with_nowhere_to_resume_opens_at_its_default_position() {
    assertEquals(90_000L, MediaRules.startPosition(90_000L, live = false))
    assertEquals(90_000L, MediaRules.startPosition(90_000L, live = true))
    // A film still being written has its default position near its end: 0 is named outright.
    assertEquals(0L, MediaRules.startPosition(0L, live = false))
    assertEquals(0L, MediaRules.startPosition(-5_000L, live = false))
    // Not 0: named outright, that is the oldest moment of a live window, not its edge.
    assertEquals(C.TIME_UNSET, MediaRules.startPosition(0L, live = true))
  }

  @Test
  fun a_picture_that_cant_be_decoded_is_a_source_that_fails() {
    assertTrue(MediaRules.soundOverBlack(hasVideo = true, decodable = false))
    assertFalse(MediaRules.soundOverBlack(hasVideo = true, decodable = true))
    // A radio.
    assertFalse(MediaRules.soundOverBlack(hasVideo = false, decodable = false))
  }

  @Test
  fun play_needs_a_film_on_screen() {
    assertTrue(MediaRules.plays(asked = true, onScreen = true, videoOpen = true))
    assertFalse(MediaRules.plays(asked = false, onScreen = true, videoOpen = true))
    // Nothing starts behind another app.
    assertFalse(MediaRules.plays(asked = true, onScreen = false, videoOpen = true))
    // The small window's button after the film ended: nothing to play.
    assertFalse(MediaRules.plays(asked = true, onScreen = true, videoOpen = false))
  }

  /** As the app starts, Tauri lists each plugin's methods with their types: one type the phone's
   * Android doesn't have and Tutio never opens there. Android 7 is the oldest it runs on. */
  @Test
  fun a_plugin_method_names_only_types_android_7_has() {
    val android7 = setOf(
      "android.app.Activity",
      "android.content.Context",
      "android.content.DialogInterface",
      "android.content.Intent",
      "android.media.AudioManager",
      "android.net.Uri",
      "android.os.Handler",
      "android.view.View",
      "android.webkit.WebView",
    )
    for (plugin in listOf(PlayerPlugin::class.java, FilesPlugin::class.java, UpdatePlugin::class.java)) {
      val named = plugin.declaredMethods.flatMap { listOf(it.returnType) + it.parameterTypes }.map { it.name }
      assertEquals(plugin.simpleName, emptySet<String>(), named.filter { it.startsWith("android.") }.toSet() - android7)
    }
  }

  @Test
  fun the_systems_buttons_reach_a_film_on_screen_only() {
    assertTrue(MediaRules.hasSession(onScreen = true, videoOpen = true))
    // Behind another app, or with the player closed, they are the music app's.
    assertFalse(MediaRules.hasSession(onScreen = false, videoOpen = true))
    assertFalse(MediaRules.hasSession(onScreen = true, videoOpen = false))
  }

  @Test
  fun a_headset_cannot_pause_a_film_before_its_picture() {
    assertTrue(MediaRules.buttonActs(play = false, started = true, opening = false))
    assertTrue(MediaRules.buttonActs(play = true, started = true, opening = false))
    // Paused while it loads, no picture ever comes and the source takes the blame.
    assertFalse(MediaRules.buttonActs(play = false, started = false, opening = false))
    assertTrue(MediaRules.buttonActs(play = true, started = false, opening = false))
  }

  @Test
  fun a_headset_cannot_bring_the_last_episode_back_while_the_next_is_found() {
    assertFalse(MediaRules.buttonActs(play = true, started = true, opening = true))
    assertFalse(MediaRules.buttonActs(play = false, started = true, opening = true))
  }

  @Test
  fun the_screen_stays_on_while_a_film_plays_or_is_looked_for() {
    assertTrue(MediaRules.screenStaysOn(filmShown = true, playing = true, opening = false))
    assertFalse(MediaRules.screenStaysOn(filmShown = true, playing = false, opening = false))
    assertFalse(MediaRules.screenStaysOn(filmShown = false, playing = true, opening = false))
    // The next episode's source is being found: the last one is paused, or no film is open yet.
    assertTrue(MediaRules.screenStaysOn(filmShown = true, playing = false, opening = true))
    assertTrue(MediaRules.screenStaysOn(filmShown = false, playing = false, opening = true))
  }

  @Test
  fun the_small_window_goes_back_and_forward_in_a_film() {
    val all = listOf(PipAction.BACK, PipAction.TOGGLE, PipAction.FORWARD)
    assertEquals(all, PipRules.actions(live = false, max = 3))
    assertEquals(all, PipRules.actions(live = false, max = 5))
    // Nowhere to go in a live stream; a phone with room for fewer keeps play and pause.
    assertEquals(listOf(PipAction.TOGGLE), PipRules.actions(live = true, max = 3))
    assertEquals(listOf(PipAction.TOGGLE), PipRules.actions(live = false, max = 2))
  }

  @Test
  fun an_old_webview_is_named_only_when_the_page_never_started() {
    assertTrue(WebViewRules.tooOld("69.0.3497.100", pageStarted = false))
    assertTrue(WebViewRules.tooOld("110.0.5481.153", pageStarted = false))
    assertFalse(WebViewRules.tooOld("111.0.5563.116", pageStarted = false))
    assertFalse(WebViewRules.tooOld("149.0.7000.1", pageStarted = false))
    // It works, whatever its number.
    assertFalse(WebViewRules.tooOld("83.0.4103.106", pageStarted = true))
    // An unknown version is no reason to send anybody to a store.
    for (unknown in listOf("", "unknown", null)) assertFalse(WebViewRules.tooOld(unknown, pageStarted = false))
  }

  private val min = 60 * 1000L

  @Test
  fun the_subtitle_delay_becomes_microseconds_within_a_minute() {
    assertEquals(300_000L, MediaRules.delayUs(0.3))
    assertEquals(-1_200_000L, MediaRules.delayUs(-1.2))
    assertEquals(0L, MediaRules.delayUs(0.0))
    assertEquals(60_000_000L, MediaRules.delayUs(1e9))
    assertEquals(-60_000_000L, MediaRules.delayUs(-1e9))
    assertEquals(0L, MediaRules.delayUs(Double.NaN))
    assertEquals(0L, MediaRules.delayUs(Double.POSITIVE_INFINITY))
  }

  @Test
  fun picture_in_picture_needs_android_8_and_the_feature() {
    assertFalse(PipRules.supported(24, true))
    assertFalse(PipRules.supported(25, true))
    assertTrue(PipRules.supported(26, true))
    assertFalse(PipRules.supported(34, false))
  }

  @Test
  fun leaving_enters_picture_in_picture_only_while_a_film_plays() {
    assertTrue(PipRules.enterOnLeave(videoOpen = true, pictureShown = true, playing = true))
    assertFalse(PipRules.enterOnLeave(videoOpen = true, pictureShown = true, playing = false))
    // Still connecting: there is no picture to show yet.
    assertFalse(PipRules.enterOnLeave(videoOpen = true, pictureShown = false, playing = true))
    assertFalse(PipRules.enterOnLeave(videoOpen = false, pictureShown = true, playing = true))
    // Android 12+ enters by itself; the app's own entry is for 8 to 11 only.
    assertTrue(PipRules.enterFromLeaveHint(26))
    assertTrue(PipRules.enterFromLeaveHint(30))
    assertFalse(PipRules.enterFromLeaveHint(31))
  }

  @Test
  fun the_window_closes_with_the_player_screen() {
    assertTrue(PipRules.closesWindow(inPip = true, playerOpen = false))
    // The next episode opens its player screen in the window.
    assertFalse(PipRules.closesWindow(inPip = true, playerOpen = true))
    // Left at full screen: the app stays in front.
    assertFalse(PipRules.closesWindow(inPip = false, playerOpen = false))
  }

  @Test
  fun the_window_takes_the_picture_shape_within_androids_limits() {
    assertEquals(Pair(1778, 1000), PipRules.aspect(1920, 1080, 1f))
    // Anamorphic DVD: 720×576 with wide pixels is 16:9.
    assertEquals(Pair(1778, 1000), PipRules.aspect(720, 576, 64f / 45f))
    // Scope (2.40:1) and a tall phone video are kept inside 2.39:1 and 1:2.39.
    assertEquals(Pair(2380, 1000), PipRules.aspect(1920, 800, 1f))
    assertEquals(Pair(420, 1000), PipRules.aspect(500, 2000, 1f))
    // No size yet, or a nonsense pixel shape.
    assertNull(PipRules.aspect(0, 0, 1f))
    assertNull(PipRules.aspect(1920, 0, 1f))
    assertEquals(Pair(1778, 1000), PipRules.aspect(1920, 1080, Float.NaN))
  }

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

  @Test
  fun a_clock_value_from_another_boot_is_absent() {
    // Same boot: kept.
    assertEquals(42L, UpdateRules.thisBoot(42L, savedBoot = 7, boot = 7))
    // Another boot: gone, however current it looks by the clock (which started over).
    assertNull(UpdateRules.thisBoot(42L, savedBoot = 7, boot = 8))
    // The phone doesn't say which boot this is, or the value is from before boots were kept:
    // kept, and the clock's own checks decide (a value later than now, a hold too far off).
    assertEquals(42L, UpdateRules.thisBoot(42L, savedBoot = 7, boot = null))
    assertEquals(42L, UpdateRules.thisBoot(42L, savedBoot = null, boot = 8))
    assertNull(UpdateRules.thisBoot(null, savedBoot = 7, boot = 7))

    // A commit two minutes into the last boot, read a minute into this one, isn't installing.
    val committedAt = UpdateRules.thisBoot(2 * min, savedBoot = 7, boot = 8)
    assertFalse(UpdateRules.committing(committedAt, 3 * min))
    // Without boot counts the clock's check is what is left: a commit "later" than now.
    assertFalse(UpdateRules.committing(UpdateRules.thisBoot(5 * min, 7, null), 3 * min))
    // A ten-minute hold set a minute into the last boot isn't one this boot.
    val until = UpdateRules.thisBoot(11 * min, savedBoot = 7, boot = 8) ?: 0L
    assertEquals(0L, UpdateRules.left(until - 2 * min))
    // A new hold ends where it asks, not at a later end left from the last boot.
    val stale = UpdateRules.thisBoot(27 * min, savedBoot = 7, boot = 8) ?: 0L
    assertEquals(7 * min, UpdateRules.holdUntil(2 * min, 5 * min, stale))
    val current = UpdateRules.thisBoot(27 * min, savedBoot = 8, boot = 8) ?: 0L
    assertEquals(27 * min, UpdateRules.holdUntil(2 * min, 5 * min, current))
  }

  @Test
  fun install_now_is_silent_only_when_nothing_may_ask_the_person() {
    assertTrue(UpdateRules.silentInstall(null, confirmationPending = false, readySessionSilent = null, committing = false))
    assertTrue(UpdateRules.silentInstall(null, confirmationPending = false, readySessionSilent = true, committing = false))
    // Android 7-11, a phone that refuses silent sessions, a tap asked for lately, quiet tries
    // that kept failing, a full phone, a policy, the install switch: a dialog, or a failure.
    for (b in listOf("confirm", "retry", "space", "restricted", "permission", "autoblocker", "unverified", "incompatible", "device")) {
      assertFalse(b, UpdateRules.silentInstall(b, confirmationPending = false, readySessionSilent = null, committing = false))
    }
    // Android's dialog for the last commit is shown again instead.
    assertFalse(UpdateRules.silentInstall(null, confirmationPending = true, readySessionSilent = null, committing = false))
    // A session written to ask is committed as it is.
    assertFalse(UpdateRules.silentInstall(null, confirmationPending = false, readySessionSilent = false, committing = false))
    // Installing already: "Install now" does nothing, Android may still be asking.
    assertFalse(UpdateRules.silentInstall(null, confirmationPending = false, readySessionSilent = null, committing = true))
  }

  @Test
  fun only_a_clear_key_mismatch_refuses_an_apk() {
    assertTrue(UpdateRules.signedByAnotherKey(theirs = setOf("other"), ours = setOf("tutio")))
    assertTrue(UpdateRules.signedByAnotherKey(theirs = setOf("other", "another"), ours = setOf("tutio")))
    // The same key, or a rotation that keeps the old key in its history.
    assertFalse(UpdateRules.signedByAnotherKey(theirs = setOf("tutio"), ours = setOf("tutio")))
    assertFalse(UpdateRules.signedByAnotherKey(theirs = setOf("rotated", "tutio"), ours = setOf("tutio")))
    // A side that couldn't be read passes: Android checks it again when installing.
    assertFalse(UpdateRules.signedByAnotherKey(theirs = emptySet(), ours = setOf("tutio")))
    assertFalse(UpdateRules.signedByAnotherKey(theirs = setOf("other"), ours = emptySet()))
  }

  @Test
  fun only_final_install_failures_are_terminal() {
    val conflict = PackageInstaller.STATUS_FAILURE_CONFLICT
    val incompatible = PackageInstaller.STATUS_FAILURE_INCOMPATIBLE
    fun r(status: Int, legacy: Int?, message: String? = null) = UpdateRules.resultFor(status, legacy, message)

    // Another key's copy is installed: final.
    assertEquals("incompatible", r(conflict, -7))
    assertEquals(
      "incompatible",
      r(conflict, null, "INSTALL_FAILED_UPDATE_INCOMPATIBLE: Existing package app.tutio.android signatures do not match newer version; ignoring!"),
    )
    // Transient or fixable conflicts (the old version couldn't be removed, another app holds a
    // provider or a permission), or a conflict Android didn't detail: another try later.
    for (legacy in listOf(-10, -1, -13, -112, null)) assertEquals("$legacy", "failed", r(conflict, legacy))
    assertEquals("failed", r(conflict, null, "INSTALL_FAILED_REPLACE_COULDNT_DELETE: x"))
    // The legacy code wins over a message that says otherwise.
    assertEquals("failed", r(conflict, -10, "INSTALL_FAILED_UPDATE_INCOMPATIBLE: x"))

    // This phone can't take the build (too old or too new an Android, no matching ABI, a
    // missing feature or library, a target this Android no longer installs): final.
    for (legacy in listOf(-12, -14, -16, -17, -9, -29, -113)) assertEquals("$legacy", "device", r(incompatible, legacy))
    assertEquals("device", r(incompatible, null, "INSTALL_FAILED_OLDER_SDK: Requires newer sdk version #36"))
    // A parent or employer forbids installing apps: until they don't.
    assertEquals("restricted", r(incompatible, -111))
    assertEquals("restricted", r(incompatible, null, "INSTALL_FAILED_USER_RESTRICTED: User is restricted"))
    // Messages as an Android 7 emulator (API 24, the app's minSdk) gave them for a session install
    // (2026-12-19): an APK signed with another key over the installed app, and an arm64-only APK
    // on an x86_64 phone.
    assertEquals(
      "incompatible",
      r(conflict, null, "INSTALL_FAILED_UPDATE_INCOMPATIBLE: Package app.tutio.android signatures do not match the previously installed version; ignoring!"),
    )
    assertEquals("device", r(incompatible, null, "INSTALL_FAILED_NO_MATCHING_ABIS: Failed to extract native libraries, res=-113"))
    // Not detailed: not taken as final.
    assertEquals("failed", r(incompatible, null))
    assertEquals("failed", r(incompatible, null, "something else"))

    assertEquals("space", r(PackageInstaller.STATUS_FAILURE_STORAGE, -4))
    assertEquals("failed", r(PackageInstaller.STATUS_FAILURE, -110))
    assertEquals("failed", r(PackageInstaller.STATUS_FAILURE_BLOCKED, null))

    for (kind in listOf("incompatible", "device")) assertTrue(kind, UpdateRules.refusesQuietly(kind))
    for (kind in listOf("failed", "space", "restricted")) assertFalse(kind, UpdateRules.refusesQuietly(kind))
  }
}
