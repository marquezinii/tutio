package app.tutio.android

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

  /** The page's comma-separated language list, in order, blanks dropped. */
  fun languageList(s: String): Array<String> =
    s.split(',').map { it.trim() }.filter { it.isNotEmpty() }.toTypedArray()
}

/** When a staged update may install quietly: times and counts only, no Android. */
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
}
