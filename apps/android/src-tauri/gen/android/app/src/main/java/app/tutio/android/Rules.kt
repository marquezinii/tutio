package app.tutio.android

import android.content.pm.PackageInstaller
import androidx.media3.common.MimeTypes
import androidx.media3.common.util.Util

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

  data class AudioTrack(val language: String?, val label: String?)

  /** Mirrors core's audio_tracks::preferred_audio_index: no separate Android language scoring. */
  fun preferredAudioIndex(preferences: String, tracks: List<AudioTrack>, normalize: (String) -> String? = ::baseLang): Int? {
    fun regional(code: String) = code in listOf("pt-br", "pt_br", "pob", "pb")
    fun generic(code: String) = code in listOf("pt", "por", "pt-pt")
    fun portuguese(code: String) = regional(code) || generic(code)
    fun brazil(track: AudioTrack): Boolean {
      val code = track.language?.trim()?.lowercase().orEmpty()
      if (regional(code)) return true
      if (code !in listOf("pt", "por")) return false
      val label = track.label?.lowercase().orEmpty()
      return "português (brasil)" in label || "portugues (brasil)" in label ||
        "português brasileiro" in label || "portugues brasileiro" in label ||
        "brazilian portuguese" in label || "pt-br" in label
    }
    val wanted = preferences.split(',').map { it.trim().lowercase() }.filter { it.isNotEmpty() }
    val brazilWanted = wanted.any(::regional)
    val genericWanted = wanted.any(::generic)
    var portugueseDone = false
    for (code in wanted) {
      if (portuguese(code)) {
        if (portugueseDone) continue
        portugueseDone = true
        if (brazilWanted) tracks.indexOfFirst(::brazil).takeIf { it >= 0 }?.let { return it }
        if (genericWanted) tracks.indexOfFirst { generic(it.language?.trim()?.lowercase().orEmpty()) }.takeIf { it >= 0 }?.let { return it }
        continue
      }
      tracks.indexOfFirst { track ->
        track.language?.let { language -> normalize(language) == normalize(code) } == true
      }.takeIf { it >= 0 }?.let { return it }
    }
    return null
  }

  fun preferredAudioTrack(preferences: String, tracks: List<AudioTrack>, normalize: (String) -> String? = ::baseLang): AudioTrack? =
    preferredAudioIndex(preferences, tracks, normalize)?.let(tracks::get)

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

  /** Whether a play asked for starts the film: it has to be on screen (full or in the small
   * window), and there has to be one: the window's button outlives a film that ended there. */
  fun plays(asked: Boolean, onScreen: Boolean, videoOpen: Boolean) = asked && onScreen && videoOpen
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

  /** The window's shape for a [width]×[height] picture with pixels [pixelRatio] wide, as a
   * fraction in thousandths, within Android's limits; null while the size is unknown. */
  fun aspect(width: Int, height: Int, pixelRatio: Float): Pair<Int, Int>? {
    if (width <= 0 || height <= 0) return null
    val pixels = if (pixelRatio > 0f && pixelRatio.isFinite()) pixelRatio.toDouble() else 1.0
    val ratio = (width * pixels / height).coerceIn(1 / MAX_RATIO, MAX_RATIO)
    return Pair(Math.round(ratio * 1000).toInt(), 1000)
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
