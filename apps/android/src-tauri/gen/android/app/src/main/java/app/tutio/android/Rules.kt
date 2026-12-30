package app.tutio.android

import android.content.pm.PackageInstaller
import android.text.style.StyleSpan
import android.text.style.UnderlineSpan
import androidx.media3.common.C
import androidx.media3.common.MimeTypes
import androidx.media3.common.text.LanguageFeatureSpan
import androidx.media3.common.util.Util
import java.net.SocketTimeoutException

/** Which network the phone is on, for the automatic choice of a source: each has its own record. */
internal object NetworkRules {
  /**
   * What tells this network from the others, without the location permission its Wi-Fi name would
   * need: what it goes over ([ways]), its gateways and its DNS servers (by address), and the domain
   * its router gives. Mobile data is one network wherever it is, whatever the addresses of the day.
   * Two routers with the same address and nothing else to tell them apart are one network here.
   * Null: no network. It never leaves the phone, and is kept hashed (`sources::network_name`).
   */
  fun name(ways: Set<String>, gateways: List<String>, dns: List<String>, domains: String?): String? {
    if (ways.isEmpty()) return null
    if (ways == setOf("cell")) return "cell"
    // An IPv6 address the provider lends changes by itself; a router's own (fe80::) doesn't.
    val steady = (gateways + dns).map { it.substringBefore('%') }.filter { '.' in it || it.startsWith("fe80:") }
    return (ways.sorted() + steady.distinct().sorted() + listOfNotNull(domains?.ifBlank { null })).joinToString("|")
  }
}

/** The player's decisions that need nothing from Android, so plain JVM tests reach them. */
internal object MediaRules {
  /** "spa", "es-ES" and "es" are one language; so are "por", "pob" and "pt-BR". [normalize] is
   * Media3's (three-letter codes to two), which needs Android; tests pass their own. */
  fun baseLang(l: String?, normalize: (String) -> String? = Util::normalizeLanguageCode): String? {
    if (l.isNullOrBlank()) return null
    val n = (normalize(l) ?: l).lowercase().substringBefore('-').substringBefore('_')
    return if (n == "pob" || n == "pb") "pt" else n
  }

  /**
   * The stream type a link names, from its path and its path segments and query values: HLS or
   * DASH named in a query (`?format=m3u8`, `?url=…/index.m3u8`) or a path segment
   * (`/index.m3u8/token`); null leaves it to Media3, which sees `.m3u8`/`.mpd` endings itself.
   */
  fun streamMime(path: String?, parts: List<String>): String? {
    val p = path?.lowercase() ?: ""
    if (p.endsWith(".m3u8") || p.endsWith(".mpd")) return null
    val lower = parts.map { it.lowercase() }
    fun names(ext: String) = lower.any { it == ext || it.endsWith(".$ext") }
    return when {
      names("m3u8") -> MimeTypes.APPLICATION_M3U8
      names("mpd") -> MimeTypes.APPLICATION_MPD
      else -> null
    }
  }

  /** A subtitle file's type from its path; SubRip when the path says nothing. */
  fun subtitleMime(path: String?): String {
    val p = path?.lowercase() ?: ""
    return when {
      p.endsWith(".vtt") -> MimeTypes.TEXT_VTT
      p.endsWith(".ass") || p.endsWith(".ssa") -> MimeTypes.TEXT_SSA
      p.endsWith(".ttml") || p.endsWith(".xml") -> MimeTypes.APPLICATION_TTML
      else -> MimeTypes.APPLICATION_SUBRIP
    }
  }

  /** The furthest the subtitle delay goes either way; the page stops at 30 s already. */
  const val MAX_DELAY_SECONDS = 60.0

  /** The page's subtitle delay in seconds as the text renderer's shift in µs; nonsense is 0. */
  fun delayUs(seconds: Double): Long =
    if (seconds.isFinite()) Math.round(seconds.coerceIn(-MAX_DELAY_SECONDS, MAX_DELAY_SECONDS) * 1_000_000) else 0L

  /** The page's comma-separated language list, in order, blanks dropped. */
  fun languageList(s: String): Array<String> =
    s.split(',').map { it.trim() }.filter { it.isNotEmpty() }.toTypedArray()

  /**
   * Where a seek lands (ms), never before the start nor past the end: [seconds] counted from
   * the start, or from [position] when [relative]; with [percent] (keys 0-9), that share of the
   * title instead. [duration] is null while the length isn't known: nothing caps the seek then,
   * and a share of it is nothing to aim at (null: no seek).
   */
  fun seekTarget(position: Long, duration: Long?, seconds: Double, relative: Boolean, percent: Double?): Long? {
    val target = if (percent != null) {
      if (duration == null) return null
      (duration * percent.coerceIn(0.0, 100.0) / 100.0).toLong()
    } else {
      (if (relative) position else 0L) + (seconds * 1000).toLong()
    }
    return (if (duration != null) target.coerceAtMost(duration) else target).coerceAtLeast(0)
  }

  /** What the page hears as the film ends, in this order: where it is comes first. The position is
   * read twice a second, and skipping the credits can take less: the last one told would be from
   * before them, which is how a source that drops looks. */
  fun atEnd(positionMs: Long): List<Pair<String, Any>> = listOf("time-pos" to positionMs / 1000.0, "eof-reached" to true)

  /** Where a file opens (ms), as Media3 takes it. A live stream with no resume point takes its
   * default position, the edge (0 named outright is the oldest moment of its window). Anything
   * else names its start: a film still being written has its default position near its end. */
  fun startPosition(resumeMs: Long, live: Boolean): Long =
    if (live && resumeMs <= 0) C.TIME_UNSET else resumeMs.coerceAtLeast(0)

  /** Whether a file has a picture that this phone can't decode: Media3 plays its sound over black
   * and reports no error. A radio's stream has no picture to miss. */
  fun soundOverBlack(hasVideo: Boolean, decodable: Boolean) = hasVideo && !decodable

  /** Whether a play asked for starts the film: it has to be on screen (full or in the small
   * window), and there has to be one: the window's button outlives a film that ended there. */
  fun plays(asked: Boolean, onScreen: Boolean, videoOpen: Boolean) = asked && onScreen && videoOpen

  /** Whether a headset's buttons and the media keys are the film's. Not once it is behind another
   * app: nothing would play there, and they are the music app's again. */
  fun hasSession(onScreen: Boolean, videoOpen: Boolean) = onScreen && videoOpen

  /** Whether a play or pause pressed outside the page counts. A film paused before its picture
   * [started] never shows one, and its source takes the blame: the page's button waits too. And
   * while the page is [opening] the next episode, the film still here is the last one, paused:
   * play would bring it back under the search. */
  fun buttonActs(play: Boolean, started: Boolean, opening: Boolean) = !opening && (play || started)

  /** The screen stays on while a film plays (or loads to play) and while the page is still
   * [opening] one, with nothing on screen yet or the last episode paused; not on a paused film. */
  fun screenStaysOn(filmShown: Boolean, playing: Boolean, opening: Boolean) = opening || (filmShown && playing)
}

/**
 * The torrent engine's stream, from its server on this phone. It answers at once and then sends
 * nothing until the next piece arrives, for as long as that takes: silence there is no failure
 * (R-PLAY-14; the page's own clock gives up on a source, in automatic mode).
 */
internal object EngineRules {
  /** How long a read waits before it is asked for again. Not longer: a seek only starts once the
   * read under way comes back. */
  const val READ_TIMEOUT_MS = 5_000

  private const val ASK_AGAIN_MS = 250L

  /** The failures in a row it takes to give up, as Media3 does with any other source. */
  private const val RETRIES = 3

  fun serves(url: String) = url.startsWith("http://127.0.0.1:")

  /**
   * How long (ms) to wait before a load that failed is tried again, or `C.TIME_UNSET` to give up.
   * [usual] is Media3's own answer; [failures] counts this one, from the last data that came.
   */
  fun retryDelayMs(error: Throwable, failures: Int, usual: Long): Long = when {
    generateSequence(error) { it.cause }.any { it is SocketTimeoutException } -> ASK_AGAIN_MS
    failures > RETRIES -> C.TIME_UNSET
    else -> usual
  }
}

/** The empty tracks every film opens with, for the subtitles that arrive later (SideSubtitles.kt). */
internal object SideRules {
  /** As many as a film ever gets: its own and the subtitle add-ons', each up to the core's
   * `MAX_ADDON_SUBTITLES` (scripts/model.test.mjs compares them). */
  const val SLOTS = 48

  const val SCHEME = "tutio-sub"

  /** A slot's address, and its track's id. */
  fun name(slot: Int) = "$SCHEME:$slot"

  /** The slot an address or a track's id names, null for any other. Media3 puts the place of the
   * track's source before its id: "3:tutio-sub:2". */
  fun slot(name: String?): Int? = name?.substringAfterLast("$SCHEME:", "")?.toIntOrNull()
}

/** How a subtitle's line is drawn: in the person's colour, size and background (R-SET-6). */
internal object LineRules {
  /** What stays of the file's own style, whatever else it brings: italics are a voice off screen, a
   * thought, a song. Media3's [LanguageFeatureSpan]s belong to the writing itself (ruby, emphasis). */
  private val KEPT = listOf(StyleSpan::class.java, UnderlineSpan::class.java, LanguageFeatureSpan::class.java)

  fun keeps(span: Class<*>) = KEPT.any { it.isAssignableFrom(span) }
}

/** The small window's buttons, each a broadcast to this app only. */
internal enum class PipAction(val broadcast: String) {
  BACK("app.tutio.android.PIP_BACK"),
  TOGGLE("app.tutio.android.PIP_TOGGLE"),
  FORWARD("app.tutio.android.PIP_FORWARD"),
}

/** Picture-in-picture (the film in a small window over other apps): plain numbers, no Android. */
internal object PipRules {
  /** Phones have it from Android 8 (API 26); Android 7 kept it for TVs. */
  const val MIN_SDK = 26
  /** From Android 12 (API 31) the system enters by itself as the app is left, when told
   * beforehand (setAutoEnterEnabled): smoother than entering from onUserLeaveHint. */
  const val AUTO_ENTER_SDK = 31
  /** Android refuses (an exception) a window wider than 2.39:1 or taller than 1:2.39; a hair
   * inside, so rounding never lands on the edge. */
  const val MAX_RATIO = 2.38

  fun supported(sdk: Int, hasFeature: Boolean) = sdk >= MIN_SDK && hasFeature

  /** Leaving the app now keeps the film going in a small window: one is open, its picture has
   * arrived, and it is playing (a paused one stays paused behind, as before). */
  fun enterOnLeave(videoOpen: Boolean, pictureShown: Boolean, playing: Boolean) =
    videoOpen && pictureShown && playing

  /** Below Android 12 the app enters itself from onUserLeaveHint; from 12 the system does
   * (auto-enter), and entering again from the hint would be a second, clashing transition. */
  fun enterFromLeaveHint(sdk: Int) = sdk < AUTO_ENTER_SDK

  /** The player screen closed while in the small window (the film ended there, with nothing
   * after it): only a black window would be left, so it closes too. Asked as the screen closes,
   * not at every stop: the film also stops between two sources, and goes on in the window. */
  fun closesWindow(inPip: Boolean, playerOpen: Boolean) = inPip && !playerOpen

  /** The window's buttons, in order; [max] is how many this phone shows. Back and forward come
   * together or not at all, and a live stream has nowhere to go. */
  fun actions(live: Boolean, max: Int): List<PipAction> =
    if (live || max < PipAction.entries.size) listOf(PipAction.TOGGLE) else PipAction.entries

  /** The window's shape for a [width]×[height] picture with pixels [pixelRatio] wide, as a
   * fraction in thousandths, within Android's limits; null while the size is unknown. */
  fun aspect(width: Int, height: Int, pixelRatio: Float): Pair<Int, Int>? {
    if (width <= 0 || height <= 0) return null
    val pixels = if (pixelRatio > 0f && pixelRatio.isFinite()) pixelRatio.toDouble() else 1.0
    val ratio = (width * pixels / height).coerceIn(1 / MAX_RATIO, MAX_RATIO)
    return Pair(Math.round(ratio * 1000).toInt(), 1000)
  }
}

/** Whether the phone's WebView (which draws the whole interface) is why nothing shows. */
internal object WebViewRules {
  /** The oldest Chrome the page is built for: Vite's default target. */
  const val MIN_MAJOR = 111

  /** Only when the page never started: one that works needs no advice, whatever its [version]. */
  fun tooOld(version: String?, pageStarted: Boolean): Boolean {
    val major = version?.substringBefore('.')?.toIntOrNull() ?: return false
    return !pageStarted && major < MIN_MAJOR
  }
}

/** The updater's decisions that need nothing from Android: when a staged update may install
 * quietly (times and counts only), whose key signed an APK, what a failed install says. */
internal object UpdateRules {
  /** Quiet installs that failed for one build before waiting a day (Settings can still try). */
  const val MAX_QUIET_FAILURES = 3
  const val DAY_MS = 24 * 60 * 60 * 1000L
  /** A commit this recent is still installing: another one would trip Android's limit of one
   * silent update every 30 s, which then asks for a tap ("confirm") for this build. */
  const val COMMIT_GRACE_MS = 2 * 60 * 1000L
  /** The longest the page may hold quiet installs back. */
  const val MAX_HOLD_MS = 30 * 60 * 1000L

  /** What is left of a hold ending in [ms]; 0 when over, or too far off to be real (the phone
   * restarted since, so the clock went back). */
  fun left(ms: Long) = if (ms in 1..MAX_HOLD_MS) ms else 0L

  /** The end of a hold of [ms] asked for at [now], given the one already set: two reasons to
   * wait (a link, then the emailed code), the later end counts. */
  fun holdUntil(now: Long, ms: Long, current: Long): Long {
    val until = now + ms.coerceAtMost(MAX_HOLD_MS)
    return if (left(current - now) > 0) maxOf(current, until) else until
  }

  fun tooManyFailures(failures: Int) = failures >= MAX_QUIET_FAILURES

  /** The day of rest after [tooManyFailures] is over. */
  fun restOver(failedAt: Long, now: Long) = now - failedAt > DAY_MS

  /** The system asked for a tap less than a day ago: Settings offers it; after that one more
   * quiet try, since what asked (a busy verifier, another installer's claim) may have passed. */
  fun waitingForTap(result: String?, confirmAt: Long, now: Long) =
    result == "confirm" && now - confirmAt < DAY_MS

  /** Android's answers that no quiet try can change. */
  fun refusesQuietly(result: String?) =
    result == "unverified" || result == "incompatible" || result == "device"

  /** A build committed at [committedAt] (none: null) is still installing at [now]. Negative:
   * the phone restarted since, so that install is long over. */
  fun committing(committedAt: Long?, now: Long) =
    committedAt != null && (now - committedAt) in 0 until COMMIT_GRACE_MS

  /**
   * A value of the elapsed clock (SystemClock.elapsedRealtime, which starts over at every boot)
   * saved during boot [savedBoot], as boot [boot] sees it: absent when it is from another boot,
   * however current it looks. Boots are Settings.Global.BOOT_COUNT; null when the phone doesn't
   * say, or the value is from before boots were kept: then the clock's own checks decide (a
   * commit later than now, a hold further off than [MAX_HOLD_MS]).
   */
  fun thisBoot(value: Long?, savedBoot: Int?, boot: Int?): Long? =
    if (savedBoot != null && boot != null && savedBoot != boot) null else value

  /**
   * "Install now" would replace the app with no step the person can cancel, so stopping the
   * video and the torrent engine first is worth it. Only when nothing keeps the update from
   * installing by itself ([blocked] null: Android 12+, the install switch on, no tap asked for
   * lately, quiet tries not failing), no dialog of Android's for the last commit is waiting to
   * be shown again, the session already written (if any) asks for no tap, and no commit is
   * still going in.
   */
  fun silentInstall(blocked: String?, confirmationPending: Boolean, readySessionSilent: Boolean?, committing: Boolean) =
    blocked == null && !confirmationPending && readySessionSilent != false && !committing

  /**
   * An APK whose signing certificates are [theirs] is clearly not signed like the installed app
   * ([ours]): both known, none in common. A side that couldn't be read passes (Android checks
   * again when installing), and so does a rotation Android accepts, which keeps the old key in
   * the history.
   */
  fun signedByAnotherKey(theirs: Set<String>, ours: Set<String>) =
    theirs.isNotEmpty() && ours.isNotEmpty() && theirs.intersect(ours).isEmpty()

  /*
   * Android's internal install results (PackageManager.INSTALL_FAILED_*, hidden from apps; the
   * status intent carries one as "android.content.pm.extra.LEGACY_STATUS", and its
   * EXTRA_STATUS_MESSAGE starts with its name: PackageManager.installStatusToString). Values
   * and their public statuses from AOSP frameworks/base core/java/android/content/pm/
   * PackageManager.java (installStatusToPublicStatus). The public statuses are coarse
   * (developer.android.com/reference/android/content/pm/PackageInstaller): STATUS_FAILURE_CONFLICT
   * "conflicts (or is inconsistent with) another package already installed" covers another
   * signing key (-7) but also REPLACE_COULDNT_DELETE, ALREADY_EXISTS, CONFLICTING_PROVIDER and
   * DUPLICATE_PERMISSION; STATUS_FAILURE_INCOMPATIBLE "fundamentally incompatible with this
   * device" covers too old an Android (-12) but also USER_RESTRICTED, a policy.
   */
  const val INSTALL_FAILED_UPDATE_INCOMPATIBLE = -7
  const val INSTALL_FAILED_USER_RESTRICTED = -111
  /** This phone can't take the build, whatever is tried: MISSING_SHARED_LIBRARY, OLDER_SDK,
   * NEWER_SDK, CPU_ABI_INCOMPATIBLE, MISSING_FEATURE, DEPRECATED_SDK_VERSION, NO_MATCHING_ABIS. */
  private val DEVICE_CANT_TAKE = mapOf(
    "INSTALL_FAILED_MISSING_SHARED_LIBRARY" to -9,
    "INSTALL_FAILED_OLDER_SDK" to -12,
    "INSTALL_FAILED_NEWER_SDK" to -14,
    "INSTALL_FAILED_CPU_ABI_INCOMPATIBLE" to -16,
    "INSTALL_FAILED_MISSING_FEATURE" to -17,
    "INSTALL_FAILED_DEPRECATED_SDK_VERSION" to -29,
    "INSTALL_FAILED_NO_MATCHING_ABIS" to -113,
  )
  private val LEGACY_NAMES = DEVICE_CANT_TAKE + mapOf(
    "INSTALL_FAILED_UPDATE_INCOMPATIBLE" to INSTALL_FAILED_UPDATE_INCOMPATIBLE,
    "INSTALL_FAILED_USER_RESTRICTED" to INSTALL_FAILED_USER_RESTRICTED,
  )

  /** The internal result: Android's [legacyStatus], else the name [message] starts with. */
  private fun legacy(legacyStatus: Int?, message: String?): Int? =
    legacyStatus ?: message?.substringBefore(':')?.trim()?.let(LEGACY_NAMES::get)

  /**
   * What an install that ended with the failure [status] says about the staged build: a kind
   * [refusesQuietly] takes as final (`incompatible`: another key's copy is installed, `device`:
   * this phone can't take it), or one that counts toward the day's rest and is tried again
   * (`space`, `restricted`: a parent or employer forbids installing apps for now, `failed`).
   * Only Android's detailed result makes a verdict final: a bare CONFLICT or INCOMPATIBLE may
   * be transient or a policy.
   */
  fun resultFor(status: Int, legacyStatus: Int?, message: String?): String {
    val code = legacy(legacyStatus, message)
    return when (status) {
      PackageInstaller.STATUS_FAILURE_STORAGE -> "space"
      PackageInstaller.STATUS_FAILURE_CONFLICT ->
        if (code == INSTALL_FAILED_UPDATE_INCOMPATIBLE) "incompatible" else "failed"
      PackageInstaller.STATUS_FAILURE_INCOMPATIBLE -> when (code) {
        in DEVICE_CANT_TAKE.values -> "device"
        INSTALL_FAILED_USER_RESTRICTED -> "restricted"
        else -> "failed"
      }
      else -> "failed"
    }
  }
}
