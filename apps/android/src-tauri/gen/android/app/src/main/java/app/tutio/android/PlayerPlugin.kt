package app.tutio.android

import android.annotation.SuppressLint
import android.app.Activity
import android.app.PendingIntent
import android.app.PictureInPictureParams
import android.app.RemoteAction
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.graphics.drawable.Icon
import android.util.Rational
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.os.Build
import android.content.pm.ActivityInfo
import android.graphics.Color
import android.graphics.Typeface
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import android.view.SurfaceView
import android.view.ViewGroup
import android.view.WindowManager
import android.webkit.WebView
import android.view.Gravity
import android.widget.FrameLayout
import androidx.annotation.OptIn
import androidx.appcompat.app.AppCompatActivity
import androidx.core.content.ContextCompat
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.MimeTypes
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.common.TrackSelectionOverride
import androidx.media3.common.Tracks
import androidx.media3.common.text.CueGroup
import androidx.media3.common.util.UnstableApi
import androidx.media3.common.util.Util
import androidx.media3.datasource.DefaultDataSource
import androidx.media3.datasource.DefaultHttpDataSource
import androidx.media3.datasource.ResolvingDataSource
import androidx.media3.exoplayer.DefaultRenderersFactory
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.analytics.AnalyticsListener
import androidx.media3.exoplayer.audio.AudioSink
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import androidx.media3.exoplayer.source.SingleSampleMediaSource
import androidx.media3.common.VideoSize
import androidx.media3.ui.AspectRatioFrameLayout
import androidx.media3.ui.CaptionStyleCompat
import androidx.media3.ui.SubtitleView
import app.tauri.annotation.Command
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSArray
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import org.json.JSONException
import org.json.JSONObject
import java.io.File
import java.io.IOException

/**
 * Video for the Android app. Media3 draws into a SurfaceView placed *behind* the Tauri
 * WebView; the WebView turns transparent and the Svelte player page stays on top with its
 * own controls, exactly like libmpv under the WebView on Windows.
 *
 * Events go to the page (window.__tutioPlayer) with the same shape tutio-player (libmpv) emits:
 * fileLoaded, playbackRestart, endFile{reason,error}, property{name,value}.
 * Plugin commands run on the main thread, which is also Media3's thread.
 */
@OptIn(UnstableApi::class)
@TauriPlugin
// `activity` follows the one on screen: Android may recreate it (a configuration change the
// manifest doesn't declare), and views made for the old one would never show.
class PlayerPlugin(private var activity: Activity) : Plugin(activity) {
  companion object {
    /** A video is open (even paused): a silent update must not close it under the person. */
    @Volatile
    var watching = false

    /** The plugin, for MainActivity's callbacks that Tauri doesn't pass on to plugins
     * (onUserLeaveHint, onPictureInPictureModeChanged). Main thread only. */
    var current: PlayerPlugin? = null

    /** The play/pause button of the picture-in-picture window (a broadcast to this app only). */
    private const val PIP_TOGGLE = "app.tutio.android.PIP_TOGGLE"
  }

  private val main = Handler(Looper.getMainLooper())
  private var webView: WebView? = null
  private var host: FrameLayout? = null
  private var subtitleView: SubtitleView? = null
  private var ratio: AspectRatioFrameLayout? = null
  private var player: ExoPlayer? = null

  private var url: String? = null
  private var headers: Map<String, String> = emptyMap()
  private val sideSubs = mutableListOf<MediaItem.SubtitleConfiguration>()
  /** Language/label of a side-loaded subtitle to switch on once the tracks are known. */
  private var wantSub: Pair<String, String>? = null
  // True while subtitles follow the automatic choice (`sid=auto`), false once a track was picked.
  private var autoSub = true
  private var audioChoice = AudioAutoChoice("en,eng")
  private var audioAttempt = 0
  private var pendingAutomaticAudio = -1
  private var loadedSent = false
  private var lastDuration = -1.0
  private var volume = 100.0
  private var muted = false
  // False while the app is in the background: nothing starts playing then (a source that
  // finishes connecting after the person switched apps must not start sound behind them).
  // Also false in picture-in-picture (the activity is paused): background sync reads it.
  private var foreground = true
  // In picture-in-picture: the film keeps playing in the small window, and its play/pause works.
  private var inPip = false
  /** The film may play: on screen, full or in the small window. */
  private fun onScreen() = foreground || inPip
  // The film onPause just paused for leaving the app. Should Android say only afterwards that
  // the activity went into picture-in-picture, it plays on there.
  private var pausedForLeaving = false

  // ---- audio focus: ours, not Media3's. Media3's refuses to play at all while a call (WhatsApp,
  // the phone line) holds the focus, and freezes the picture when one starts. ----
  private val audio by lazy { activity.getSystemService(Context.AUDIO_SERVICE) as AudioManager }
  private var focusRequest: AudioFocusRequest? = null
  /** HELD: ours. PENDING: lost for a while or delayed; AUDIOFOCUS_GAIN comes by itself. */
  private enum class Focus { NONE, PENDING, HELD }
  private var focus = Focus.NONE
  // Lowered for a short sound on phones that don't duck by themselves (Android 7).
  private var ducked = false
  // Paused by a ring, a call or another short interruption: play again on AUDIOFOCUS_GAIN,
  // unless the person touched play/pause meanwhile or left the app.
  private var resumeOnGain = false
  // Audio mode as last seen: a call starting or ending is noticed from its change.
  private var wasInCall = false
  // The audio output was made during the current call. When a call or a ring starts, Android
  // mutes every media player that exists at that moment until the call ends (Telecom calls:
  // the phone line, and calling apps that go through it); a new output made afterwards plays.
  private var freshAudioForCall = false
  // Set when the address doesn't say what it is and the first try didn't recognise it.
  private var forcedMime: String? = null
  private var mediaSource: SideSubtitleMediaSource? = null
  private var mediaSourceFactory: androidx.media3.datasource.DataSource.Factory? = null

  // Subtitle look, merged from the page's partial updates (mpv property names translated in Rust).
  private val subStyle = JSONObject()
  // Subtitle delay (the page's sync control): shifts the text renderer, see SubtitleShift.kt.
  private val subShift = SubtitleShift()

  // The sound modes, surround on two speakers and volume above 100 % (Sound.kt).
  private val sound = SoundProcessor { channels, rate -> foldsHere(activity.applicationContext, channels, rate) }
  // Dolby or DTS is going undecoded to a receiver: nothing can be done to it on the way.
  private var undecoded = false

  // A frame was drawn (or data is ready) for the current file. Until then the position is
  // only where playback was asked to start: reporting it would tell the page the picture
  // arrived, which stops its watchdog from moving on from a dead link.
  private var started = false

  private val ticker = object : Runnable {
    override fun run() {
      val p = player ?: return
      if (p.playbackState != Player.STATE_IDLE) {
        if (started || p.playbackState == Player.STATE_READY) property("time-pos", p.currentPosition / 1000.0)
        property("demuxer-cache-time", p.bufferedPosition / 1000.0)
        sendDuration()
        watchCall()
      }
      main.postDelayed(this, 500)
    }
  }
  private val rebuild = Runnable { rebuildSource() }

  override fun load(webView: WebView) {
    current = this
    attach(webView)
  }

  // Tauri calls load() only for the first WebView. One made again with a recreated activity
  // reaches plugins only here: events and the video would otherwise go to the dead one.
  override fun onWebViewHistoryChanged(webView: WebView) {
    if (webView !== this.webView) attach(webView)
  }

  override fun onResume(activity: AppCompatActivity) {
    this.activity = activity
    // The old activity's onDestroy cleared it, and load() doesn't run again for a new one.
    current = this
  }

  private fun attach(webView: WebView) {
    this.webView = webView
    // The page lays out edge to edge; tell it where the system bars and cutouts are (CSS px),
    // on every side: in landscape the camera cutout sits left or right.
    ViewCompat.setOnApplyWindowInsetsListener(webView) { view, insets ->
      val bars = insets.getInsets(WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout())
      val d = activity.resources.displayMetrics.density
      // Edge to edge, the window no longer shrinks for the keyboard: shrink the page instead,
      // so the field being typed in scrolls into view above it. The navigation bar is then
      // under the keyboard, so the page needs no room for it.
      val ime = insets.getInsets(WindowInsetsCompat.Type.ime()).bottom
      val bottom = if (ime > 0) 0 else bars.bottom
      val css = mapOf("top" to bars.top, "bottom" to bottom, "left" to bars.left, "right" to bars.right)
      safeAreaJs = css.entries.joinToString(";") { (side, px) ->
        "document.documentElement.style.setProperty('--safe-$side','${px / d}px')"
      }
      pushSafeArea()
      (view.layoutParams as? ViewGroup.MarginLayoutParams)?.let { lp ->
        if (lp.bottomMargin != ime) {
          lp.bottomMargin = ime
          view.layoutParams = lp
        }
      }
      insets
    }
    // The first insets can arrive before the page exists: repeat once it has loaded.
    for (ms in listOf(800L, 2500L, 6000L)) main.postDelayed({ pushSafeArea() }, ms)
  }

  private var safeAreaJs: String? = null

  /** System bar sizes in CSS px, asked by the page at startup (it may reload). */
  @Command
  fun insets(invoke: Invoke) {
    val o = JSObject()
    val web = webView
    val insets = web?.let { ViewCompat.getRootWindowInsets(it) }
    val d = activity.resources.displayMetrics.density
    val bars = insets?.getInsets(WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout())
    o.put("top", (bars?.top ?: 0) / d)
    o.put("bottom", (bars?.bottom ?: 0) / d)
    o.put("left", (bars?.left ?: 0) / d)
    o.put("right", (bars?.right ?: 0) / d)
    invoke.resolve(o)
  }

  private fun pushSafeArea() {
    val js = safeAreaJs ?: return
    webView?.evaluateJavascript(js, null)
  }

  // ---- events ---------------------------------------------------------------------

  /** Straight into the page (`window.__tutioPlayer`, set by api.listen("player")). */
  private fun emit(obj: JSObject) {
    val js = "window.__tutioPlayer && window.__tutioPlayer($obj)"
    webView?.post { webView?.evaluateJavascript(js, null) }
  }

  private fun event(type: String) = emit(JSObject().put("type", type) as JSObject)

  private fun property(name: String, value: Any?) {
    val o = JSObject()
    o.put("type", "property")
    o.put("name", name)
    o.put("value", value ?: JSONObject.NULL)
    emit(o)
  }

  private fun endFile(reason: String, error: String? = null) {
    val o = JSObject()
    o.put("type", "endFile")
    o.put("reason", reason)
    o.put("error", error ?: JSONObject.NULL)
    emit(o)
  }

  private fun sendDuration() {
    val p = player ?: return
    val d = if (p.duration == C.TIME_UNSET) -1.0 else p.duration / 1000.0
    if (d > 0 && d != lastDuration) {
      lastDuration = d
      property("duration", d)
    }
  }

  private var ended = false

  private val listener = object : Player.Listener {
    override fun onPlaybackStateChanged(state: Int) {
      val p = player ?: return
      // Seeking back from the end ("next episode in 8 s") means "keep watching": tell the page,
      // as mpv does with eof-reached=false.
      if (ended && state != Player.STATE_ENDED && state != Player.STATE_IDLE) {
        ended = false
        property("eof-reached", false)
      }
      when (state) {
        Player.STATE_BUFFERING -> property("paused-for-cache", p.playWhenReady)
        Player.STATE_READY -> {
          if (!loadedSent) {
            loadedSent = true
            event("fileLoaded")
          }
          sendDuration()
          property("paused-for-cache", false)
        }
        Player.STATE_ENDED -> {
          ended = true
          property("eof-reached", true)
          endFile("eof")
        }
        else -> {}
      }
    }

    override fun onRenderedFirstFrame() {
      started = true
      event("playbackRestart")
      updatePip()
    }

    override fun onPlayWhenReadyChanged(playWhenReady: Boolean, reason: Int) {
      property("pause", !playWhenReady)
      keepScreenOn()
      updatePip()
    }

    override fun onPlayerError(error: PlaybackException) {
      // A live stream left paused longer than its window (the app was in the background): the
      // source is fine, so carry on at the live edge instead of reporting it broken.
      if (error.errorCode == PlaybackException.ERROR_CODE_BEHIND_LIVE_WINDOW) {
        player?.let {
          it.seekToDefaultPosition()
          it.prepare()
        }
        return
      }
      // Live and add-on streams are often HLS behind an address with no .m3u8 in it: Media3
      // then reads the playlist as a plain file and fails. Try once more as HLS.
      val unrecognised = error.errorCode == PlaybackException.ERROR_CODE_PARSING_CONTAINER_UNSUPPORTED ||
        error.errorCode == PlaybackException.ERROR_CODE_PARSING_CONTAINER_MALFORMED
      if (unrecognised && forcedMime == null && !loadedSent && url != null) {
        forcedMime = MimeTypes.APPLICATION_M3U8
        prepare(player?.currentPosition ?: 0L, player?.playWhenReady ?: onScreen())
        return
      }
      endFile("error", "${error.errorCodeName}: ${error.message ?: ""}".trim())
    }

    override fun onTracksChanged(tracks: Tracks) {
      applyPreferredAudio(tracks)
      applyWantedSub(tracks)
      if (dropMatchingSubs(tracks)) return
      sendTracks(tracks)
    }

    override fun onPlaybackParametersChanged(params: androidx.media3.common.PlaybackParameters) =
      property("speed", params.speed.toDouble())

    override fun onVideoSizeChanged(size: VideoSize) {
      if (size.width > 0 && size.height > 0) {
        ratio?.setAspectRatio(size.width * size.pixelWidthHeightRatio / size.height)
      }
      pipAspect = PipRules.aspect(size.width, size.height, size.pixelWidthHeightRatio)
      updatePip()
    }

    override fun onCues(cueGroup: CueGroup) {
      subtitleView?.setCues(cueGroup.cues)
    }
  }

  // ---- tracks ---------------------------------------------------------------------

  private data class Ref(val group: Tracks.Group, val index: Int)

  /** mpv numbering: tracks of each type counted from 1. */
  private fun numbered(tracks: Tracks, type: Int): List<Ref> {
    val out = mutableListOf<Ref>()
    for (g in tracks.groups) {
      if (g.type != type) continue
      for (i in 0 until g.length) if (g.isTrackSupported(i)) out += Ref(g, i)
    }
    return out
  }

  private fun sendTracks(tracks: Tracks) {
    val list = JSArray()
    var aid: Any = "no"
    var sid: Any = "no"
    for ((type, name) in listOf(C.TRACK_TYPE_AUDIO to "audio", C.TRACK_TYPE_TEXT to "sub", C.TRACK_TYPE_VIDEO to "video")) {
      numbered(tracks, type).forEachIndexed { n, ref ->
        val f = ref.group.getTrackFormat(ref.index)
        val selected = ref.group.isTrackSelected(ref.index)
        val o = JSObject()
        o.put("id", n + 1)
        o.put("type", name)
        f.label?.let { o.put("title", it) }
        f.language?.let { o.put("lang", it) }
        o.put("selected", selected)
        list.put(o)
        if (selected && type == C.TRACK_TYPE_AUDIO) aid = n + 1
        if (selected && type == C.TRACK_TYPE_TEXT) sid = n + 1
      }
    }
    property("track-list", list)
    property("aid", aid)
    property("sid", sid)
  }

  private fun baseLang(l: String?): String? = MediaRules.baseLang(l)

  /** A regional preference applies once, after real tracks arrive; a manual choice always wins. */
  private fun applyPreferredAudio(tracks: Tracks) {
    val p = player ?: return
    val audio = numbered(tracks, C.TRACK_TYPE_AUDIO)
    val wanted = audioChoice.choose(audioAttempt, audio.map {
      val f = it.group.getTrackFormat(it.index)
      MediaRules.AudioTrack(f.language, f.label)
    }) ?: return
    // The whole track is the key: `por` can occur on both a generic and a Brazilian-labeled track.
    val found = audio.firstOrNull {
      val f = it.group.getTrackFormat(it.index)
      f.language == wanted.language && f.label == wanted.label
    } ?: return
    if (found.group.isTrackSelected(found.index)) return
    // This property change reports new tracks immediately, before selectTrack would otherwise
    // be mistaken for a person's manual choice.
    pendingAutomaticAudio = audio.indexOf(found) + 1
    p.trackSelectionParameters = p.trackSelectionParameters.buildUpon()
      .setOverrideForType(TrackSelectionOverride(found.group.mediaTrackGroup, found.index))
      .build()
  }

  /** The UI and the shell's own audio selection must not become a manual choice on fallback. */
  private fun isAutomaticAudio(id: Int): Boolean {
    if (id < 0 || id == pendingAutomaticAudio) {
      pendingAutomaticAudio = -1
      return true
    }
    return false
  }

  /**
   * Like mpv's `subs-with-matching-audio=forced` on desktop: an automatically chosen subtitle
   * in the language already spoken (English subtitles on an English film, Portuguese ones on
   * a dub) is switched off unless it is a forced track. Returns true when it changed the
   * selection (a new onTracksChanged follows).
   */
  private fun dropMatchingSubs(tracks: Tracks): Boolean {
    if (!autoSub) return false
    val p = player ?: return false
    val audio = numbered(tracks, C.TRACK_TYPE_AUDIO).firstOrNull { it.group.isTrackSelected(it.index) }
      ?.let { baseLang(it.group.getTrackFormat(it.index).language) } ?: return false
    val text = numbered(tracks, C.TRACK_TYPE_TEXT).firstOrNull { it.group.isTrackSelected(it.index) }
      ?.let { it.group.getTrackFormat(it.index) } ?: return false
    if (text.selectionFlags and C.SELECTION_FLAG_FORCED != 0 || baseLang(text.language) != audio) return false
    autoSub = false
    p.trackSelectionParameters = p.trackSelectionParameters.buildUpon()
      .setTrackTypeDisabled(C.TRACK_TYPE_TEXT, true)
      .build()
    return true
  }

  private fun applyWantedSub(tracks: Tracks) {
    val (lang, label) = wantSub ?: return
    val p = player ?: return
    val ref = numbered(tracks, C.TRACK_TYPE_TEXT).firstOrNull {
      val f = it.group.getTrackFormat(it.index)
      f.label == label && (lang.isEmpty() || baseLang(f.language) == baseLang(lang))
    } ?: return
    wantSub = null
    autoSub = false
    p.trackSelectionParameters = p.trackSelectionParameters.buildUpon()
      .setTrackTypeDisabled(C.TRACK_TYPE_TEXT, false)
      .setOverrideForType(TrackSelectionOverride(ref.group.mediaTrackGroup, ref.index))
      .build()
  }

  // ---- surface --------------------------------------------------------------------

  private fun ensurePlayer(): ExoPlayer {
    player?.let { return it }
    val web = webView ?: throw IllegalStateException("webview not ready")
    val parent = web.parent as ViewGroup
    val frame = FrameLayout(activity)
    val surface = SurfaceView(activity)
    val subs = SubtitleView(activity)
    // Letterboxed: the picture keeps its shape whatever the screen's orientation.
    val box = AspectRatioFrameLayout(activity)
    box.resizeMode = AspectRatioFrameLayout.RESIZE_MODE_FIT
    box.addView(surface, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
    frame.addView(box, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT, Gravity.CENTER))
    ratio = box
    frame.addView(subs, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
    frame.setBackgroundColor(Color.BLACK)
    parent.addView(frame, 0, ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
    host = frame
    subtitleView = subs
    applySubStyle()

    // Platform decoders first; the bundled ffmpeg only for audio the phone can't decode
    // (AC3/EAC3/DTS/TrueHD on most phones).
    val renderers = subShift.wrap(
      object : DefaultRenderersFactory(activity) {
        override fun buildAudioSink(context: Context, float: Boolean, params: Boolean): AudioSink =
          soundSink(context, sound)
      }
        .setExtensionRendererMode(DefaultRenderersFactory.EXTENSION_RENDERER_MODE_ON)
        .setEnableDecoderFallback(true),
    )
    val p = ExoPlayer.Builder(activity, renderers)
      .setAudioAttributes(
        AudioAttributes.Builder().setUsage(C.USAGE_MEDIA).setContentType(C.AUDIO_CONTENT_TYPE_MOVIE).build(),
        false, // focus handled below ("audio focus")
      )
      .setHandleAudioBecomingNoisy(true)
      .build()
    p.setVideoSurfaceView(surface)
    p.addListener(listener)
    p.addAnalyticsListener(object : AnalyticsListener {
      override fun onAudioTrackInitialized(time: AnalyticsListener.EventTime, config: AudioSink.AudioTrackConfig) {
        undecoded = !Util.isEncodingLinearPcm(config.encoding)
      }
    })
    player = p
    return p
  }

  private fun showHost(on: Boolean) {
    host?.visibility = if (on) android.view.View.VISIBLE else android.view.View.GONE
    // Transparent while a title is open so the video underneath shows; the page itself
    // stays opaque until the first frame (the `playing` class).
    webView?.setBackgroundColor(if (on) Color.TRANSPARENT else Color.rgb(13, 16, 25))
    keepScreenOn()
  }

  /** The screen stays on while a film plays (or loads to play), not while it is paused. */
  private fun keepScreenOn() {
    val playing = host?.visibility == android.view.View.VISIBLE && player?.playWhenReady == true
    if (playing) activity.window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
    else activity.window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
  }

  /**
   * HLS or DASH named in the address but not as its extension: a query value
   * (`?format=m3u8`, `?url=…/index.m3u8`) or a path segment (`/index.m3u8/token`). Folder
   * names like `/hls/` say nothing: progressive files live under them too.
   */
  private fun streamMime(url: String): String? {
    val uri = Uri.parse(url)
    val parts = uri.pathSegments + uri.queryParameterNames.mapNotNull { uri.getQueryParameter(it) }
    return MediaRules.streamMime(uri.path, parts)
  }

  private fun subtitleMime(url: String): String = MediaRules.subtitleMime(Uri.parse(url).path)

  private fun prepare(startMs: Long, playWhenReady: Boolean) {
    val p = player ?: return
    val u = url ?: return
    // Media3 sets User-Agent after the request headers, so an add-on's own one (some servers
    // check it) has to go through setUserAgent or it is replaced.
    val agent = headers.entries.firstOrNull { it.key.equals("User-Agent", ignoreCase = true) }?.value
    val http = DefaultHttpDataSource.Factory()
      .setUserAgent(agent ?: "Tutio")
      .setAllowCrossProtocolRedirects(true)
      .setConnectTimeoutMs(15_000)
      .setReadTimeoutMs(20_000)
      .setDefaultRequestProperties(headers.filterKeys { !it.equals("User-Agent", ignoreCase = true) })
    val item = MediaItem.Builder()
      .setUri(u)
      .setMimeType(forcedMime ?: streamMime(u))
      .setSubtitleConfigurations(sideSubs.toList())
      .build()
    // Subtitles are local files (downloaded by the Rust side): read from disk, they can't fail
    // mid-film or receive the add-on's headers. Web addresses still go through `http`. Nothing
    // else opens: a playlist from an add-on naming file://, content:// or asset:// addresses
    // can't make the player read the app's own files.
    val subtitleDir = File(activity.cacheDir, "subtitles").canonicalPath + File.separator
    val sources = ResolvingDataSource.Factory(DefaultDataSource.Factory(activity, http)) { spec ->
      when (spec.uri.scheme?.lowercase()) {
        "http", "https" -> spec
        "file" -> {
          val path = spec.uri.path?.let { File(it).canonicalPath }
          if (path == null || !path.startsWith(subtitleDir)) throw IOException("file outside the subtitle cache")
          spec
        }
        else -> throw IOException("unsupported address")
      }
    }
    // The primary is built once. Later subtitle batches are children only: unlike the old
    // full-source replacement, this keeps the video's buffer and current position intact.
    mediaSourceFactory = sources
    val composite = SideSubtitleMediaSource(DefaultMediaSourceFactory(activity).setDataSourceFactory(sources).createMediaSource(item))
    mediaSource = composite
    p.setMediaSource(composite, startMs)
    p.prepare()
    p.playWhenReady = playWhenReady
  }

  /** Subtitles added after the start: one rebuild for a burst of them, at the same spot. */
  private fun rebuildSource() {
    val p = player ?: return
    if (url == null) return
    prepare(p.currentPosition, p.playWhenReady)
  }

  // ---- audio focus ----------------------------------------------------------------

  /** Ringing or in a call, on the phone line or in any calling app (they all switch the mode). */
  private fun inCall() = audio.mode != AudioManager.MODE_NORMAL

  private val focusListener = AudioManager.OnAudioFocusChangeListener { change ->
    when (change) {
      AudioManager.AUDIOFOCUS_GAIN -> {
        focus = Focus.HELD
        ducked = false
        applyVolume()
        if (resumeOnGain) {
          resumeOnGain = false
          if (onScreen() && url != null) player?.playWhenReady = true
        }
      }
      AudioManager.AUDIOFOCUS_LOSS_TRANSIENT_CAN_DUCK -> {
        ducked = true
        applyVolume()
      }
      AudioManager.AUDIOFOCUS_LOSS_TRANSIENT -> {
        // A ring, a call, the assistant, a voice message: pause for real (the page shows it and
        // saves the spot) and pick up on AUDIOFOCUS_GAIN. Play still works meanwhile: setPlaying.
        focus = Focus.PENDING
        player?.let {
          if (it.playWhenReady) {
            resumeOnGain = true
            it.playWhenReady = false
          }
        }
      }
      AudioManager.AUDIOFOCUS_LOSS -> {
        // Another player took over for good: pause; only the person starts it again.
        resumeOnGain = false
        abandonFocus()
        player?.let { if (it.playWhenReady) it.playWhenReady = false }
      }
    }
  }

  /**
   * Right before playing. Outside a call: the focus. During one, nothing is asked (a calling
   * app outside Android's Telecom would lose its focus to us), and the film plays with sound,
   * through the call's device (earpiece, speaker or headset) and at most as loud as the call.
   */
  private fun readyToPlay() {
    wasInCall = inCall()
    if (!wasInCall) {
      if (focus != Focus.HELD) requestFocus()
      return
    }
    if (!freshAudioForCall) renewAudioOutput()
    property("call-audio", true)
  }

  /**
   * A new AudioTrack (a new player for the system): the one that existed when the call began is
   * muted by Android until the call ends. A new session id makes Media3 flush and rebuild it.
   */
  private fun renewAudioOutput() {
    freshAudioForCall = true
    player?.setAudioSessionId(audio.generateAudioSessionId())
  }

  @SuppressLint("InlinedApi")
  private fun requestFocus() {
    val result = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
      val req = focusRequest ?: AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
        .setAudioAttributes(
          android.media.AudioAttributes.Builder()
            .setUsage(android.media.AudioAttributes.USAGE_MEDIA)
            .setContentType(android.media.AudioAttributes.CONTENT_TYPE_MOVIE)
            .build(),
        )
        // Still locked by a call that is ending: AUDIOFOCUS_REQUEST_DELAYED, then GAIN.
        .setAcceptsDelayedFocusGain(true)
        .setWillPauseWhenDucked(false) // Android ducks us by itself
        .setOnAudioFocusChangeListener(focusListener, main)
        .build()
        .also { focusRequest = it }
      audio.requestAudioFocus(req)
    } else {
      @Suppress("DEPRECATION")
      audio.requestAudioFocus(focusListener, AudioManager.STREAM_MUSIC, AudioManager.AUDIOFOCUS_GAIN)
    }
    focus = when (result) {
      AudioManager.AUDIOFOCUS_REQUEST_GRANTED -> {
        ducked = false
        applyVolume()
        Focus.HELD
      }
      AudioManager.AUDIOFOCUS_REQUEST_DELAYED -> Focus.PENDING
      else -> Focus.NONE // FAILED (Android 7 while a call ends): the ticker asks again
    }
  }

  private fun abandonFocus() {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
      focusRequest?.let { audio.abandonAudioFocusRequest(it) }
    } else {
      @Suppress("DEPRECATION")
      audio.abandonAudioFocus(focusListener)
    }
    focus = Focus.NONE
  }

  /** From the ticker (every 500 ms while on screen): a call starting or ending. */
  private fun watchCall() {
    val now = inCall()
    if (now != wasInCall) {
      wasInCall = now
      freshAudioForCall = false
      val p = player
      // A call began and no focus loss paused us (we were playing without the focus, or the
      // calling app didn't ask for it): pause as for any incoming call. The person may press play.
      if (now && p != null && p.playWhenReady) {
        resumeOnGain = false
        p.playWhenReady = false
      }
      if (!now) property("call-audio", false)
    }
    // After the call: playing without the focus, so ask for it (Android 7 retries here).
    if (!now && focus == Focus.NONE && player?.playWhenReady == true && onScreen()) requestFocus()
  }

  /** Every play/pause from the page. */
  private fun setPlaying(on: Boolean) {
    val p = player ?: return
    resumeOnGain = false
    val go = MediaRules.plays(on, onScreen(), url != null)
    if (go) readyToPlay()
    p.playWhenReady = go
  }

  private fun applyVolume() {
    player?.volume = SoundRules.playerVolume(volume, muted, ducked)
    askSound { sound.ask(boostDb = SoundRules.boostDb(volume)) }
  }

  /** A change to the sound itself. A receiver getting Dolby or DTS as it is needs it decoded from
   * now on (or no longer): the source opens again at the same moment. */
  private fun askSound(change: () -> Unit) {
    val before = sound.touches()
    change()
    if (undecoded && !before && sound.touches() && url != null) rebuildSource()
  }

  // ---- commands -------------------------------------------------------------------

  @Command
  fun open(invoke: Invoke) {
    try {
      val args = invoke.getArgs()
      val p = ensurePlayer()
      url = args.getString("url")
      val h = args.optJSONObject("headers")
      headers = h?.keys()?.asSequence()?.associateWith { h.getString(it) } ?: emptyMap()
      sideSubs.clear()
      wantSub = null
      forcedMime = null
      audioAttempt++
      loadedSent = false
      started = false
      ended = false
      lastDuration = -1.0
      // Each file has its own timing: a delay set for the last one means nothing here.
      subShift.us = 0L
      main.removeCallbacks(rebuild)
      val start = args.optDouble("start", 0.0).let { if (it.isNaN()) 0.0 else it }
      showHost(true)
      watching = true
      resumeOnGain = false
      if (onScreen()) readyToPlay()
      applyVolume()
      prepare((start * 1000).toLong(), onScreen())
      // Said every time: opened in the background, the title stays paused, and setting
      // playWhenReady to the value it already had sends no event, so the page would show it
      // as playing.
      property("pause", !onScreen())
      // A new page (the next episode) learns whether it opens in the small window.
      property("pip", inPip)
      main.removeCallbacks(ticker)
      // In the background the ticker waits for onResume.
      if (onScreen()) main.post(ticker)
      updatePip()
      invoke.resolve()
    } catch (e: Exception) {
      invoke.reject(e.message)
    }
  }

  @Command
  fun stop(invoke: Invoke) {
    main.removeCallbacks(ticker)
    main.removeCallbacks(rebuild)
    player?.let {
      it.stop()
      it.clearMediaItems()
    }
    url = null
    sideSubs.clear()
    subtitleView?.setCues(emptyList())
    resumeOnGain = false
    abandonFocus()
    showHost(false)
    watching = false
    pipAspect = null
    updatePip()
    endFile("stop")
    invoke.resolve()
  }

  @Command
  fun pause(invoke: Invoke) {
    setPlaying(!invoke.getArgs().optBoolean("paused"))
    invoke.resolve()
  }

  @Command
  fun togglePause(invoke: Invoke) {
    player?.let { setPlaying(!it.playWhenReady) }
    invoke.resolve()
  }

  @Command
  fun seek(invoke: Invoke) {
    val p = player
    if (p != null) {
      val args = invoke.getArgs()
      val target = MediaRules.seekTarget(
        position = p.currentPosition,
        duration = p.duration.takeIf { it != C.TIME_UNSET },
        seconds = args.optDouble("seconds", 0.0),
        relative = args.optBoolean("relative"),
        // A share of the title (keys 0-9).
        percent = if (args.has("percent")) args.optDouble("percent", 0.0) else null,
      )
      if (target != null) p.seekTo(target)
    }
    invoke.resolve()
  }

  @Command
  fun volume(invoke: Invoke) {
    volume = invoke.getArgs().optDouble("volume", 100.0).coerceIn(0.0, 130.0)
    applyVolume()
    property("volume", volume)
    invoke.resolve()
  }

  /** The sound mode, as numbers (`tutio_core::sound`). */
  @Command
  fun sound(invoke: Invoke) {
    try {
      val shape = soundShape(invoke.getArgs())
      askSound { sound.ask(shape = shape) }
      invoke.resolve()
    } catch (e: JSONException) {
      invoke.reject(e.message)
    }
  }

  @Command
  fun toggleMute(invoke: Invoke) {
    muted = !muted
    applyVolume()
    property("mute", muted)
    invoke.resolve()
  }

  @Command
  fun speed(invoke: Invoke) {
    player?.setPlaybackSpeed(invoke.getArgs().optDouble("speed", 1.0).toFloat().coerceIn(0.25f, 4f))
    invoke.resolve()
  }

  /** Subtitles later (positive seconds) or earlier. Lines inside the video too, not only files. */
  @Command
  fun subDelay(invoke: Invoke) {
    subShift.us = MediaRules.delayUs(invoke.getArgs().optDouble("seconds", 0.0))
    invoke.resolve()
  }

  @Command
  fun languages(invoke: Invoke) {
    try {
      val p = player ?: ensurePlayer()
      val args = invoke.getArgs()
      val b = p.trackSelectionParameters.buildUpon()
      fun list(s: String) = MediaRules.languageList(s)
      if (args.has("audio")) {
        audioChoice = AudioAutoChoice(args.getString("audio"))
        b.setPreferredAudioLanguages(*list(args.getString("audio")))
      }
      if (args.has("subs")) b.setPreferredTextLanguages(*list(args.getString("subs")))
      p.trackSelectionParameters = b.build()
      invoke.resolve()
    } catch (e: Exception) {
      invoke.reject(e.message)
    }
  }

  @Command
  fun selectTrack(invoke: Invoke) {
    try {
      val p = player
      if (p != null) {
        val args = invoke.getArgs()
        val type = if (args.getString("kind") == "audio") C.TRACK_TYPE_AUDIO else C.TRACK_TYPE_TEXT
        val b = p.trackSelectionParameters.buildUpon()
        if (args.isNull("id")) {
          if (type == C.TRACK_TYPE_TEXT) autoSub = false
          b.setTrackTypeDisabled(type, true)
        } else {
          val id = args.getInt("id")
          if (type == C.TRACK_TYPE_TEXT) autoSub = id <= 0
          else {
            // `aid=auto` comes from the shell as a file opens, never from the person: don't
            // mistake it for a manual track or erase what they chose on the previous source.
            if (id > 0 && !isAutomaticAudio(id)) numbered(p.currentTracks, C.TRACK_TYPE_AUDIO).getOrNull(id - 1)?.let {
              val f = it.group.getTrackFormat(it.index)
              audioChoice.manual(audioAttempt, MediaRules.AudioTrack(f.language, f.label))
            }
          }
          b.setTrackTypeDisabled(type, false).clearOverridesOfType(type)
          if (id > 0) {
            numbered(p.currentTracks, type).getOrNull(id - 1)?.let {
              b.setOverrideForType(TrackSelectionOverride(it.group.mediaTrackGroup, it.index))
            }
          }
        }
        p.trackSelectionParameters = b.build()
      }
      invoke.resolve()
    } catch (e: Exception) {
      invoke.reject(e.message)
    }
  }

  @Command
  fun addSubtitle(invoke: Invoke) {
    try {
      val args = invoke.getArgs()
      val subUrl = args.getString("url")
      val title = args.optString("title", "")
      val lang = args.optString("lang", "")
      // A local file (the usual case) or a web address.
      val uri = if (subUrl.startsWith("/")) Uri.fromFile(File(subUrl)) else Uri.parse(subUrl)
      if (sideSubs.none { it.uri == uri }) {
        val sub = MediaItem.SubtitleConfiguration.Builder(uri)
          .setMimeType(subtitleMime(subUrl))
          .setLanguage(lang.ifEmpty { null })
          .setLabel(title.ifEmpty { null })
          .build()
        sideSubs += sub
        mediaSourceFactory?.let { factory ->
          mediaSource?.addSubtitles(listOf(SingleSampleMediaSource.Factory(factory).createMediaSource(sub, C.TIME_UNSET)))
        }
        if (args.optBoolean("select")) wantSub = lang to title
        // A batch of answers is still debounced so the player doesn't rebuild its track list
        // dozens of times, but it no longer rebuilds the media source itself.
        main.removeCallbacks(rebuild)
        main.postDelayed(rebuild, 400)
      }
      invoke.resolve()
    } catch (e: Exception) {
      invoke.reject(e.message)
    }
  }

  @Command
  fun subStyle(invoke: Invoke) {
    val args = invoke.getArgs()
    for (k in args.keys()) subStyle.put(k, args.get(k))
    applySubStyle()
    invoke.resolve()
  }

  private fun color(s: String?, fallback: Int): Int =
    try { if (s.isNullOrEmpty()) fallback else Color.parseColor(s) } catch (_: Exception) { fallback }

  private fun applySubStyle() {
    val view = subtitleView ?: return
    val fg = color(subStyle.optString("color"), Color.WHITE)
    val back = color(subStyle.optString("backColor"), Color.TRANSPARENT)
    val border = subStyle.optDouble("borderSize", 3.0)
    val shadow = subStyle.optDouble("shadowOffset", 1.0)
    val edge = when {
      Color.alpha(back) > 0 -> CaptionStyleCompat.EDGE_TYPE_NONE
      border > 0 -> CaptionStyleCompat.EDGE_TYPE_OUTLINE
      shadow > 0 -> CaptionStyleCompat.EDGE_TYPE_DROP_SHADOW
      else -> CaptionStyleCompat.EDGE_TYPE_NONE
    }
    val face = if (subStyle.optBoolean("bold")) Typeface.DEFAULT_BOLD else Typeface.DEFAULT
    view.setStyle(CaptionStyleCompat(fg, back, Color.TRANSPARENT, edge, Color.BLACK, face))
    view.setApplyEmbeddedStyles(false)
    val scale = subStyle.optDouble("scale", 1.0).coerceIn(0.5, 2.5)
    view.setFractionalTextSize((SubtitleView.DEFAULT_TEXT_SIZE_FRACTION * scale).toFloat())
    // mpv margins are in a 720-line frame; position 100 = bottom edge.
    val margin = subStyle.optDouble("marginY", 22.0) / 720.0
    val pos = (100.0 - subStyle.optDouble("position", 100.0)) / 100.0
    view.setBottomPaddingFraction((margin + pos).coerceIn(0.0, 0.6).toFloat())
  }

  @Command
  fun state(invoke: Invoke) {
    val o = JSObject()
    val p = player
    if (p == null) {
      invoke.resolve(o)
      return
    }
    o.put("duration", if (p.duration == C.TIME_UNSET) JSONObject.NULL else p.duration / 1000.0)
    var sid: Any = "no"
    var audioLang: Any = JSONObject.NULL
    numbered(p.currentTracks, C.TRACK_TYPE_AUDIO).forEach { r ->
      if (r.group.isTrackSelected(r.index)) {
        r.group.getTrackFormat(r.index).language?.let { audioLang = it }
      }
    }
    numbered(p.currentTracks, C.TRACK_TYPE_TEXT).forEachIndexed { n, r ->
      if (r.group.isTrackSelected(r.index)) sid = n + 1
    }
    o.put("sid", sid)
    o.put("audioLang", audioLang)
    invoke.resolve(o)
  }

  /** Player screen: landscape and no system bars; back to normal when it closes. */
  @Command
  fun fullscreen(invoke: Invoke) {
    val on = invoke.getArgs().optBoolean("on")
    activity.requestedOrientation =
      if (on) ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE else ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
    val ctl = WindowCompat.getInsetsController(activity.window, activity.window.decorView)
    if (on) {
      ctl.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
      ctl.hide(WindowInsetsCompat.Type.systemBars())
    } else {
      ctl.show(WindowInsetsCompat.Type.systemBars())
    }
    // The player screen opening: the page starts its brightness swipe from here, and offers
    // the small window where the phone has one.
    if (on) {
      property("brightness", currentBrightness())
      property("pip-available", pipSupported())
      // The small window may have closed with no player page there to hear it: the page would
      // start as if still in it, with no controls and no error shown.
      property("pip", inPip)
    }
    // As the window's own X does: the app goes behind, on the page the player was opened from.
    if (PipRules.closesWindow(inPip, playerOpen = on)) activity.moveTaskToBack(true)
    invoke.resolve()
  }

  /** The window's own brightness while the swipe set one, else the system's (0..1). */
  private fun currentBrightness(): Double {
    val own = activity.window.attributes.screenBrightness
    if (own >= 0f) return own.toDouble()
    val system = try {
      Settings.System.getInt(activity.contentResolver, Settings.System.SCREEN_BRIGHTNESS) / 255.0
    } catch (_: Exception) {
      0.5
    }
    // Some phones count past 255.
    return system.coerceIn(0.02, 1.0)
  }

  /** Screen brightness for the swipe gesture (0..1), or -1 to follow the system again. */
  @Command
  fun brightness(invoke: Invoke) {
    val v = invoke.getArgs().optDouble("value", -1.0)
    val lp = activity.window.attributes
    lp.screenBrightness = if (v < 0) WindowManager.LayoutParams.BRIGHTNESS_OVERRIDE_NONE else v.coerceIn(0.01, 1.0).toFloat()
    activity.window.attributes = lp
    invoke.resolve()
  }

  // Leaving the app pauses the film; the page saves the position on the `pause` event.
  // The position ticker stops too: nothing moves while paused, and the page is hidden.
  // Going into picture-in-picture pauses the activity too, but the film goes on there: playing,
  // the ticker running (positions, calls), until the small window is closed (onStop).
  override fun onPause() {
    foreground = false
    if (pipNow()) {
      pipChanged(true)
      return
    }
    resumeOnGain = false
    pausedForLeaving = player?.playWhenReady == true
    player?.let { if (it.playWhenReady) it.playWhenReady = false }
    main.removeCallbacks(ticker)
  }

  // The small window was closed (or the app left some other way): pause as on leaving. Nothing
  // to do when onPause already did.
  override fun onStop(activity: AppCompatActivity) {
    if (inPip) pipChanged(false)
    pausedForLeaving = false
    resumeOnGain = false
    player?.let { if (it.playWhenReady) it.playWhenReady = false }
    main.removeCallbacks(ticker)
  }

  // The small window is back after the phone was locked: Android stopped the activity (onStop
  // took the window for closed) and shows it again without resuming it. Its play button works
  // again; the film stays paused.
  override fun onRestart(activity: AppCompatActivity) {
    if (pipNow()) pipChanged(true)
  }

  // Back in front: the film stays paused (the person presses play), as on leaving.
  override fun onResume() {
    foreground = true
    pausedForLeaving = false
    // Back to full screen from the small window (Android may say so only after this).
    if (inPip && !pipNow()) pipChanged(false)
    // A call may have started or ended (or both) while away: rebuild the audio on the next play
    // if one is on.
    wasInCall = inCall()
    freshAudioForCall = false
    main.removeCallbacks(ticker)
    if (player?.let { it.playbackState != Player.STATE_IDLE } == true) main.post(ticker)
  }

  /** Whether the app is on screen: background sync waits while it isn't. */
  @Command
  fun foreground(invoke: Invoke) {
    val o = JSObject()
    o.put("foreground", foreground)
    invoke.resolve(o)
  }

  // ---- picture-in-picture --------------------------------------------------------

  // The film's shape (thousandths), for the small window; null until the size is known.
  private var pipAspect: Pair<Int, Int>? = null
  private var pipReceiver: BroadcastReceiver? = null
  // The play/pause button's names, in the app's language (the page sends them).
  private var pipNames = "Play" to "Pause"

  private fun pipSupported() =
    PipRules.supported(Build.VERSION.SDK_INT, activity.packageManager.hasSystemFeature(PackageManager.FEATURE_PICTURE_IN_PICTURE))

  private fun pipNow() = activity.isInPictureInPictureMode

  /** Leaving now would put the film in the small window. */
  private fun pipOnLeave() =
    PipRules.enterOnLeave(url != null && watching, started, player?.playWhenReady == true)

  /**
   * Tells Android, ahead of time, the small window's shape and its play/pause button, and (12+)
   * whether leaving the app enters it by itself. Called whenever one of those changes.
   */
  private fun updatePip() {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O || !pipSupported()) return
    try {
      activity.setPictureInPictureParams(pipParams())
    } catch (e: Exception) {
      // A shape this phone won't take, or the activity going away: the defaults stay.
      android.util.Log.w("Tutio", "picture-in-picture params refused", e)
    }
  }

  @SuppressLint("NewApi") // callers check Android 8
  private fun pipParams(): PictureInPictureParams {
    val b = PictureInPictureParams.Builder()
    pipAspect?.let { (num, den) -> b.setAspectRatio(Rational(num, den)) }
    b.setActions(pipActions())
    if (Build.VERSION.SDK_INT >= PipRules.AUTO_ENTER_SDK) b.setAutoEnterEnabled(pipOnLeave())
    return b.build()
  }

  /** Play or pause, whichever the film isn't doing. Through setPlaying, like the page's button:
   * the audio focus and a call in progress are handled the same way. */
  @SuppressLint("NewApi")
  private fun pipActions(): List<RemoteAction> {
    ensurePipReceiver()
    val playing = player?.playWhenReady == true
    val intent = Intent(PIP_TOGGLE).setPackage(activity.packageName)
    val pending = PendingIntent.getBroadcast(activity, 0, intent, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
    val label = if (playing) pipNames.second else pipNames.first
    val icon = Icon.createWithResource(activity, if (playing) android.R.drawable.ic_media_pause else android.R.drawable.ic_media_play)
    return listOf(RemoteAction(icon, label, label, pending))
  }

  private fun ensurePipReceiver() {
    if (pipReceiver != null) return
    val receiver = object : BroadcastReceiver() {
      override fun onReceive(context: Context, intent: Intent) {
        if (intent.action == PIP_TOGGLE) player?.let { setPlaying(!it.playWhenReady) }
      }
    }
    // Not exported: only this app's own PendingIntent (the small window's button) reaches it.
    ContextCompat.registerReceiver(activity.applicationContext, receiver, IntentFilter(PIP_TOGGLE), ContextCompat.RECEIVER_NOT_EXPORTED)
    pipReceiver = receiver
  }

  /** Into the small window now; false when Android won't (turned off for Tutio, an old phone). */
  private fun enterPip(): Boolean {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O || !pipSupported()) return false
    return try {
      activity.enterPictureInPictureMode(pipParams())
    } catch (e: Exception) {
      android.util.Log.w("Tutio", "picture-in-picture refused", e)
      false
    }
  }

  /** From MainActivity.onUserLeaveHint (Home, Recents, a notification's app): Android 8 to 11
   * enter here; 12+ entered already by itself (auto-enter). */
  fun userLeaving() {
    if (PipRules.enterFromLeaveHint(Build.VERSION.SDK_INT) && pipOnLeave()) enterPip()
  }

  /**
   * In or out of the small window (MainActivity.onPictureInPictureModeChanged, or noticed in
   * onPause/onResume/onStop, whichever comes first). The WebView is hidden there: its page is
   * paused with the activity and would keep showing its last frame (the controls, a menu) over
   * the tiny picture. The page hears it too, to close its menus and hide its controls.
   */
  fun pipChanged(on: Boolean) {
    if (on == inPip) return
    inPip = on
    webView?.visibility = if (on) android.view.View.INVISIBLE else android.view.View.VISIBLE
    property("pip", on)
    if (on) {
      if (pausedForLeaving) {
        pausedForLeaving = false
        setPlaying(true)
      }
      main.removeCallbacks(ticker)
      if (player?.let { it.playbackState != Player.STATE_IDLE } == true) main.post(ticker)
    }
  }

  /** The page's button in the player bar. */
  @Command
  fun pip(invoke: Invoke) {
    if (!enterPip()) property("pip-refused", true)
    invoke.resolve()
  }

  /** The small window's play/pause names, in the app's language. */
  @Command
  fun pipLabels(invoke: Invoke) {
    val args = invoke.getArgs()
    pipNames = args.optString("play", pipNames.first) to args.optString("pause", pipNames.second)
    updatePip()
    invoke.resolve()
  }

  override fun onDestroy(activity: AppCompatActivity) {
    // Opened again right after leaving, the new activity can be on screen before Android destroys
    // the old one: the page and what waits to be told to it are the new one's. The video never is.
    if (activity === this.activity) {
      if (current === this) current = null
      main.removeCallbacksAndMessages(null)
      webView = null
    }
    pipReceiver?.let { runCatching { activity.applicationContext.unregisterReceiver(it) } }
    pipReceiver = null
    main.removeCallbacks(ticker)
    main.removeCallbacks(rebuild)
    watching = false
    abandonFocus()
    player?.removeListener(listener)
    player?.release()
    player = null
    url = null
    sideSubs.clear()
    host = null
    subtitleView = null
    ratio = null
  }
}
