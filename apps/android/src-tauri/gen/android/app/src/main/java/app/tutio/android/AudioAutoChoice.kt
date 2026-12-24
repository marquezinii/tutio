package app.tutio.android

/** Once per attempt; manual language+label is carried to a replacement source, never its id. */
internal class AudioAutoChoice(
  private var preferences: String,
  private val normalize: (String) -> String? = MediaRules::baseLang,
) {
  private var attempted = 0
  private var remembered: MediaRules.AudioTrack? = null

  /** Reapplying the same setting on a source fallback preserves the person's memory. */
  fun updatePreferences(value: String) {
    if (value == preferences) return
    preferences = value
    attempted = -1
    remembered = null
  }

  fun choose(attempt: Int, tracks: List<MediaRules.AudioTrack>): MediaRules.AudioTrack? {
    if (attempt <= attempted || tracks.isEmpty()) return null
    attempted = attempt
    val previous = remembered ?: return MediaRules.preferredAudioTrack(preferences, tracks, normalize)
    return tracks.firstOrNull {
      it.language?.trim()?.lowercase() == previous.language?.trim()?.lowercase() &&
        it.label?.trim()?.lowercase() == previous.label?.trim()?.lowercase()
    }
  }

  fun manual(attempt: Int, track: MediaRules.AudioTrack) {
    attempted = maxOf(attempted, attempt)
    remembered = track
  }
}
