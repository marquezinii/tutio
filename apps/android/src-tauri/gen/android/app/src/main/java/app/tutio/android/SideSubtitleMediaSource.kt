package app.tutio.android

import androidx.media3.common.C
import androidx.media3.common.Format
import androidx.media3.common.MediaItem
import androidx.media3.common.Timeline
import androidx.media3.common.TrackGroup
import androidx.media3.common.util.UnstableApi
import androidx.media3.exoplayer.LoadingInfo
import androidx.media3.exoplayer.SeekParameters
import androidx.media3.exoplayer.source.CompositeMediaSource
import androidx.media3.exoplayer.source.CompositeSequenceableLoader
import androidx.media3.exoplayer.source.MediaPeriod
import androidx.media3.exoplayer.source.MediaSource
import androidx.media3.exoplayer.source.SampleStream
import androidx.media3.exoplayer.source.SequenceableLoader
import androidx.media3.exoplayer.source.TrackGroupArray
import androidx.media3.exoplayer.trackselection.ExoTrackSelection
import androidx.media3.exoplayer.trackselection.ForwardingTrackSelection
import androidx.media3.exoplayer.upstream.Allocator

/**
 * A video and its side-loaded subtitles. The primary source is prepared once and never replaced
 * when a subtitle arrives: rebuilding it would drop the video buffer and briefly stall playback.
 * Subtitle children are additive; Media3 discovers their tracks in the existing player, without
 * another prepare() or a change of position/play state.
 *
 * The period follows MergingMediaPeriod's public contract, with public APIs only. Keeping the
 * primary alive is only half the job: the merged track groups must also map back to the correct
 * child when the person (or Media3's language preference) selects a side subtitle.
 */
@UnstableApi
internal class SideSubtitleMediaSource(
  val primary: MediaSource,
  private val prepareChildren: Boolean = true,
) : CompositeMediaSource<Int>() {
  private data class Child(val source: MediaSource, var timeline: Timeline? = null)

  private val children = linkedMapOf<Int, Child>()
  private var primaryTimeline: Timeline? = null
  val hasSubtitleSources get() = children.isNotEmpty()
  val subtitleCount get() = children.size

  override fun prepareSourceInternal(mediaTransferListener: androidx.media3.datasource.TransferListener?) {
    super.prepareSourceInternal(mediaTransferListener)
    prepareChildSource(0, primary)
  }

  override fun getMediaItem(): MediaItem = primary.mediaItem

  override fun onChildSourceInfoRefreshed(childSourceId: Int, mediaSource: MediaSource, newTimeline: Timeline) {
    if (newTimeline.periodCount != 1) return
    if (childSourceId == 0) primaryTimeline = newTimeline else children[childSourceId]?.timeline = newTimeline
    // Don't wait for a slow subtitle server before the video's own tracks can start.
    refreshSourceInfo(primaryTimeline ?: return)
  }

  override fun createPeriod(id: MediaSource.MediaPeriodId, allocator: Allocator, startPositionUs: Long): MediaPeriod {
    val periods = mutableListOf(primary.createPeriod(id, allocator, startPositionUs))
    for (child in children.values) {
      val timeline = child.timeline ?: continue
      periods += child.source.createPeriod(id.copyWithPeriodUid(timeline.getUidOfPeriod(0)), allocator, startPositionUs)
    }
    return MergingPeriod(periods)
  }

  override fun releasePeriod(mediaPeriod: MediaPeriod) {
    val merging = mediaPeriod as MergingPeriod
    primary.releasePeriod(merging.periods[0])
    var index = 1
    for (child in children.values) {
      if (index >= merging.periods.size) break
      child.source.releasePeriod(merging.periods[index++])
    }
  }

  /** Adds only new subtitle sources, never the primary. On the player's application thread. */
  fun addSubtitles(sources: List<MediaSource>) {
    if (sources.isEmpty()) return
    val next = (children.keys.maxOrNull() ?: 0) + 1
    for ((offset, source) in sources.withIndex()) {
      val id = next + offset
      children[id] = Child(source)
      if (prepareChildren) prepareChildSource(id, children.getValue(id).source)
    }
    refreshSourceInfo(primaryTimeline ?: return)
  }

  private class MergingPeriod(
    val periods: List<MediaPeriod>,
  ) : MediaPeriod, MediaPeriod.Callback {
    private var callback: MediaPeriod.Callback? = null
    private var trackGroups: TrackGroupArray? = null
    private val pending = periods.toMutableList()
    private val mergedToChild = HashMap<TrackGroup, TrackGroup>()
    private val streamPeriods = java.util.IdentityHashMap<SampleStream, Int>()
    private var enabled = emptyList<MediaPeriod>()
    private var loader: SequenceableLoader = CompositeSequenceableLoader(
      emptyList<MediaPeriod>(),
      emptyList<List<Int>>(),
    )

    override fun prepare(callback: MediaPeriod.Callback, positionUs: Long) {
      this.callback = callback
      for (period in periods) period.prepare(this, positionUs)
    }

    override fun maybeThrowPrepareError() {
      for (period in periods) period.maybeThrowPrepareError()
    }

    override fun getTrackGroups(): TrackGroupArray = trackGroups!!

    override fun selectTracks(
      selections: Array<out ExoTrackSelection>,
      mayRetainStream: BooleanArray,
      streams: Array<out SampleStream?>,
      streamResetFlags: BooleanArray,
      positionUs: Long,
    ): Long {
      val oldPeriod = IntArray(selections.size) { i -> streams[i]?.let(streamPeriods::get) ?: C.INDEX_UNSET }
      val selectedPeriod = IntArray(selections.size) { i ->
        selections[i]?.trackGroup?.id?.substringBefore(':')?.toIntOrNull() ?: C.INDEX_UNSET
      }
      streamPeriods.clear()
      var actual = positionUs
      val newStreams = arrayOfNulls<SampleStream>(selections.size)
      val childStreams = arrayOfNulls<SampleStream>(selections.size)
      val childSelections = arrayOfNulls<ExoTrackSelection>(selections.size)
      val enabledNow = mutableListOf<MediaPeriod>()
      for ((index, period) in periods.withIndex()) {
        for (i in selections.indices) {
          childStreams[i] = if (oldPeriod[i] == index) streams[i] else null
          childSelections[i] = if (selectedPeriod[i] == index) {
            ChildTrackSelection(selections[i]!!, mergedToChild.getValue(selections[i]!!.trackGroup))
          } else null
        }
        val at = period.selectTracks(childSelections, mayRetainStream, childStreams, streamResetFlags, positionUs)
        if (index == 0) actual = at else check(at == actual) { "Children enabled at different positions." }
        var used = false
        for (i in selections.indices) {
          if (selectedPeriod[i] == index) {
            newStreams[i] = childStreams[i]
            streamPeriods[childStreams[i]!!] = index
            used = true
          } else if (oldPeriod[i] == index) {
            check(childStreams[i] == null)
          }
        }
        if (used) enabledNow += period
      }
      System.arraycopy(newStreams, 0, streams, 0, newStreams.size)
      enabled = enabledNow
      loader = CompositeSequenceableLoader(enabledNow, enabledNow.map { it.trackGroups.trackTypes })
      return actual
    }

    override fun discardBuffer(positionUs: Long, toKeyframe: Boolean) {
      for (period in enabled) period.discardBuffer(positionUs, toKeyframe)
    }

    override fun reevaluateBuffer(positionUs: Long) = loader.reevaluateBuffer(positionUs)

    override fun continueLoading(loadingInfo: LoadingInfo): Boolean {
      if (pending.isEmpty()) return loader.continueLoading(loadingInfo)
      for (period in pending.toList()) period.continueLoading(loadingInfo)
      return false
    }

    override fun isLoading(): Boolean = loader.isLoading()
    override fun getBufferedPositionUs(): Long = loader.bufferedPositionUs
    override fun getNextLoadPositionUs(): Long = loader.nextLoadPositionUs

    override fun readDiscontinuity(): Long {
      var discontinuity = C.TIME_UNSET
      for (period in enabled) {
        val other = period.readDiscontinuity()
        if (other == C.TIME_UNSET) {
          if (discontinuity != C.TIME_UNSET) check(period.seekToUs(discontinuity) == discontinuity)
        } else if (discontinuity == C.TIME_UNSET) {
          discontinuity = other
          for (previous in enabled) {
            if (previous == period) break
            check(previous.seekToUs(discontinuity) == discontinuity)
          }
        } else {
          check(other == discontinuity) { "Conflicting discontinuities." }
        }
      }
      return discontinuity
    }

    override fun seekToUs(positionUs: Long): Long {
      val actual = enabled[0].seekToUs(positionUs)
      for (period in enabled.drop(1)) check(period.seekToUs(actual) == actual)
      return actual
    }

    override fun getAdjustedSeekPositionUs(positionUs: Long, seekParameters: SeekParameters): Long =
      (enabled.firstOrNull() ?: periods[0]).getAdjustedSeekPositionUs(positionUs, seekParameters)

    override fun onPrepared(mediaPeriod: MediaPeriod) {
      pending.remove(mediaPeriod)
      if (pending.isNotEmpty()) return
      val groups = mutableListOf<TrackGroup>()
      for ((index, period) in periods.withIndex()) {
        for (groupIndex in 0 until period.trackGroups.length) {
          val child = period.trackGroups.get(groupIndex)
          val formats = Array(child.length) { i ->
            child.getFormat(i).buildUpon().setId("$index:${child.getFormat(i).id ?: ""}").build()
          }
          val merged = TrackGroup("$index:${child.id}", *formats)
          mergedToChild[merged] = child
          groups += merged
        }
      }
      trackGroups = TrackGroupArray(*groups.toTypedArray())
      callback?.onPrepared(this)
    }

    override fun onContinueLoadingRequested(mediaPeriod: MediaPeriod) {
      callback?.onContinueLoadingRequested(this)
    }
  }

  private class ChildTrackSelection(
    wrapped: ExoTrackSelection,
    private val group: TrackGroup,
  ) : ForwardingTrackSelection(wrapped) {
    override fun getTrackGroup(): TrackGroup = group
    override fun getFormat(index: Int): Format = group.getFormat(wrappedInstance.getIndexInTrackGroup(index))
    override fun indexOf(format: Format): Int = wrappedInstance.indexOf(group.indexOf(format))
    override fun getSelectedFormat(): Format = group.getFormat(wrappedInstance.selectedIndexInTrackGroup)
  }
}
