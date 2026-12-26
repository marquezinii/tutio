package app.tutio.android

import android.content.Context
import androidx.annotation.OptIn
import androidx.media3.common.C
import androidx.media3.common.ForwardingSimpleBasePlayer
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.Player
import androidx.media3.common.util.UnstableApi
import androidx.media3.session.MediaSession
import com.google.common.util.concurrent.Futures
import com.google.common.util.concurrent.ListenableFuture

/**
 * The film as the rest of the phone reaches it, through a Media3 session: a headset's buttons, a
 * keyboard's media keys, a car's or a watch's screen. They play, pause and seek and nothing else,
 * through [plays] and [seeks], as the page's own buttons do. Outside, only the title is told: the
 * source's address stays here, as an add-on's can carry a personal key.
 */
@OptIn(UnstableApi::class)
internal class SystemControls(
  private val context: Context,
  private val film: Player,
  private val plays: (Boolean) -> Unit,
  private val seeks: (Long) -> Unit,
) : ForwardingSimpleBasePlayer(film) {
  /** What is on, as [refresh] last heard it. */
  data class NowPlaying(val title: String = "", val show: String? = null, val live: Boolean = false, val stepMs: Long = 10_000)

  private var now = NowPlaying()
  private var session: MediaSession? = null

  /** The film's session, or none ([MediaRules.hasSession]): let go of rather than kept idle, or
   * the buttons could still come here instead of to the music app. */
  fun refresh(on: Boolean, now: NowPlaying) {
    if (now != this.now) {
      this.now = now
      invalidateState()
    }
    if (!on) {
      session?.release()
      session = null
    } else if (session == null) {
      session = MediaSession.Builder(context, this).build()
    }
  }

  override fun getState(): State {
    val state = super.getState()
    val commands = Player.Commands.Builder()
      .addAll(
        Player.COMMAND_PLAY_PAUSE,
        Player.COMMAND_GET_CURRENT_MEDIA_ITEM,
        Player.COMMAND_GET_TIMELINE,
        Player.COMMAND_GET_METADATA,
        Player.COMMAND_GET_AUDIO_ATTRIBUTES,
      )
    if (!now.live) {
      commands.addAll(Player.COMMAND_SEEK_BACK, Player.COMMAND_SEEK_FORWARD, Player.COMMAND_SEEK_IN_CURRENT_MEDIA_ITEM)
    }
    val title = MediaMetadata.Builder().setTitle(now.title).setArtist(now.show).build()
    val length = film.duration
    val item = MediaItemData.Builder("film")
      .setMediaItem(MediaItem.Builder().setMediaMetadata(title).build())
      .setIsSeekable(!now.live)
      .setDurationUs(if (length == C.TIME_UNSET) C.TIME_UNSET else length * 1000)
      .build()
    return State.Builder()
      .setAvailableCommands(commands.build())
      .setPlayWhenReady(state.playWhenReady, state.playWhenReadyChangeReason)
      .setPlaybackState(state.playbackState)
      .setPlaybackParameters(state.playbackParameters)
      .setAudioAttributes(state.audioAttributes)
      .setSeekBackIncrementMs(now.stepMs)
      .setSeekForwardIncrementMs(now.stepMs)
      .setPlaylist(listOf(item))
      .setContentPositionMs(state.contentPositionMsSupplier)
      .build()
  }

  override fun handleSetPlayWhenReady(playWhenReady: Boolean): ListenableFuture<*> {
    plays(playWhenReady)
    return Futures.immediateVoidFuture()
  }

  override fun handleSeek(mediaItemIndex: Int, positionMs: Long, seekCommand: Int): ListenableFuture<*> {
    if (positionMs != C.TIME_UNSET) seeks(positionMs)
    return Futures.immediateVoidFuture()
  }
}
