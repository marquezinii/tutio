package app.tutio.android

import android.app.Activity
import android.content.pm.ActivityInfo
import android.graphics.Color
import android.graphics.Typeface
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.view.SurfaceView
import android.view.ViewGroup
import android.view.WindowManager
import android.webkit.WebView
import android.view.Gravity
import android.widget.FrameLayout
import androidx.annotation.OptIn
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
import androidx.media3.datasource.DefaultHttpDataSource
import androidx.media3.exoplayer.DefaultRenderersFactory
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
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
import org.json.JSONObject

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
class PlayerPlugin(private val activity: Activity) : Plugin(activity) {
  companion object {
    /** A video is open (even paused): a silent update must not close it under the person. */
    @Volatile
    var watching = false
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
  private var loadedSent = false
  private var lastDuration = -1.0
  private var volume = 100.0
  private var muted = false
  // False while the app is in the background: nothing starts playing then (a source that
  // finishes connecting after the person switched apps must not start sound behind them).
  private var foreground = true
  // Set when the address doesn't say what it is and the first try didn't recognise it.
  private var forcedMime: String? = null

  // Subtitle look, merged from the page's partial updates (mpv property names translated in Rust).
  private val subStyle = JSONObject()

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
      }
      main.postDelayed(this, 500)
    }
  }
  private val rebuild = Runnable { rebuildSource() }

  override fun load(webView: WebView) {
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
    }

    override fun onPlayWhenReadyChanged(playWhenReady: Boolean, reason: Int) {
      property("pause", !playWhenReady)
      keepScreenOn()
    }

    override fun onPlayerError(error: PlaybackException) {
      // Live and add-on streams are often HLS behind an address with no .m3u8 in it: Media3
      // then reads the playlist as a plain file and fails. Try once more as HLS.
      val unrecognised = error.errorCode == PlaybackException.ERROR_CODE_PARSING_CONTAINER_UNSUPPORTED ||
        error.errorCode == PlaybackException.ERROR_CODE_PARSING_CONTAINER_MALFORMED
      if (unrecognised && forcedMime == null && !loadedSent && url != null) {
        forcedMime = MimeTypes.APPLICATION_M3U8
        prepare(player?.currentPosition ?: 0L, player?.playWhenReady ?: foreground)
        return
      }
      endFile("error", "${error.errorCodeName}: ${error.message ?: ""}".trim())
    }

    override fun onTracksChanged(tracks: Tracks) {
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

  /** "spa", "es-ES" and "es" are one language; so are "por", "pob" and "pt-BR". */
  private fun baseLang(l: String?): String? {
    if (l.isNullOrBlank()) return null
    val n = (Util.normalizeLanguageCode(l) ?: l).lowercase().substringBefore('-').substringBefore('_')
    return if (n == "pob" || n == "pb") "pt" else n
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
    val renderers = DefaultRenderersFactory(activity)
      .setExtensionRendererMode(DefaultRenderersFactory.EXTENSION_RENDERER_MODE_ON)
      .setEnableDecoderFallback(true)
    val p = ExoPlayer.Builder(activity, renderers)
      .setAudioAttributes(
        AudioAttributes.Builder().setUsage(C.USAGE_MEDIA).setContentType(C.AUDIO_CONTENT_TYPE_MOVIE).build(),
        true,
      )
      .setHandleAudioBecomingNoisy(true)
      .build()
    p.setVideoSurfaceView(surface)
    p.addListener(listener)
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
    val path = uri.path?.lowercase() ?: ""
    if (path.endsWith(".m3u8") || path.endsWith(".mpd")) return null // Media3 sees these itself
    val parts = uri.pathSegments.map { it.lowercase() } +
      uri.queryParameterNames.mapNotNull { uri.getQueryParameter(it)?.lowercase() }
    fun names(ext: String) = parts.any { it == ext || it.endsWith(".$ext") }
    return when {
      names("m3u8") -> MimeTypes.APPLICATION_M3U8
      names("mpd") -> MimeTypes.APPLICATION_MPD
      else -> null
    }
  }

  private fun subtitleMime(url: String): String {
    val path = Uri.parse(url).path?.lowercase() ?: ""
    return when {
      path.endsWith(".vtt") -> MimeTypes.TEXT_VTT
      path.endsWith(".ass") || path.endsWith(".ssa") -> MimeTypes.TEXT_SSA
      path.endsWith(".ttml") || path.endsWith(".xml") -> MimeTypes.APPLICATION_TTML
      else -> MimeTypes.APPLICATION_SUBRIP
    }
  }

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
    p.setMediaSource(DefaultMediaSourceFactory(activity).setDataSourceFactory(http).createMediaSource(item), startMs)
    p.prepare()
    p.playWhenReady = playWhenReady
  }

  /** Subtitles added after the start: one rebuild for a burst of them, at the same spot. */
  private fun rebuildSource() {
    val p = player ?: return
    if (url == null) return
    prepare(p.currentPosition, p.playWhenReady)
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
      loadedSent = false
      started = false
      ended = false
      lastDuration = -1.0
      main.removeCallbacks(rebuild)
      val start = args.optDouble("start", 0.0).let { if (it.isNaN()) 0.0 else it }
      showHost(true)
      watching = true
      p.volume = if (muted) 0f else (volume / 100.0).coerceIn(0.0, 1.0).toFloat()
      prepare((start * 1000).toLong(), foreground)
      main.removeCallbacks(ticker)
      main.post(ticker)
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
    showHost(false)
    watching = false
    endFile("stop")
    invoke.resolve()
  }

  @Command
  fun pause(invoke: Invoke) {
    player?.playWhenReady = !invoke.getArgs().optBoolean("paused") && foreground
    invoke.resolve()
  }

  @Command
  fun togglePause(invoke: Invoke) {
    player?.let { it.playWhenReady = !it.playWhenReady && foreground }
    invoke.resolve()
  }

  @Command
  fun seek(invoke: Invoke) {
    val p = player
    if (p != null) {
      val args = invoke.getArgs()
      val secs = args.optDouble("seconds", 0.0)
      val base = if (args.optBoolean("relative")) p.currentPosition else 0L
      var target = base + (secs * 1000).toLong()
      // "percent": a share of the title (keys 0-9); unknown length, nothing to aim at.
      if (args.has("percent")) {
        if (p.duration == C.TIME_UNSET) {
          invoke.resolve()
          return
        }
        target = (p.duration * args.optDouble("percent", 0.0).coerceIn(0.0, 100.0) / 100.0).toLong()
      }
      if (p.duration != C.TIME_UNSET) target = target.coerceAtMost(p.duration)
      p.seekTo(target.coerceAtLeast(0))
    }
    invoke.resolve()
  }

  @Command
  fun volume(invoke: Invoke) {
    volume = invoke.getArgs().optDouble("volume", 100.0).coerceIn(0.0, 130.0)
    if (!muted) player?.volume = (volume / 100.0).coerceIn(0.0, 1.0).toFloat()
    property("volume", volume)
    invoke.resolve()
  }

  private fun setMuted(m: Boolean) {
    muted = m
    player?.volume = if (m) 0f else (volume / 100.0).coerceIn(0.0, 1.0).toFloat()
    property("mute", m)
  }

  @Command
  fun mute(invoke: Invoke) {
    setMuted(invoke.getArgs().optBoolean("muted"))
    invoke.resolve()
  }

  @Command
  fun toggleMute(invoke: Invoke) {
    setMuted(!muted)
    invoke.resolve()
  }

  @Command
  fun speed(invoke: Invoke) {
    player?.setPlaybackSpeed(invoke.getArgs().optDouble("speed", 1.0).toFloat().coerceIn(0.25f, 4f))
    invoke.resolve()
  }

  @Command
  fun languages(invoke: Invoke) {
    val p = player ?: ensurePlayer()
    val args = invoke.getArgs()
    val b = p.trackSelectionParameters.buildUpon()
    fun list(s: String) = s.split(',').map { it.trim() }.filter { it.isNotEmpty() }.toTypedArray()
    if (args.has("audio")) b.setPreferredAudioLanguages(*list(args.getString("audio")))
    if (args.has("subs")) b.setPreferredTextLanguages(*list(args.getString("subs")))
    p.trackSelectionParameters = b.build()
    invoke.resolve()
  }

  @Command
  fun selectTrack(invoke: Invoke) {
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
  }

  @Command
  fun addSubtitle(invoke: Invoke) {
    val args = invoke.getArgs()
    val subUrl = args.getString("url")
    val title = args.optString("title", "")
    val lang = args.optString("lang", "")
    if (sideSubs.none { it.uri.toString() == subUrl }) {
      sideSubs += MediaItem.SubtitleConfiguration.Builder(Uri.parse(subUrl))
        .setMimeType(subtitleMime(subUrl))
        .setLanguage(lang.ifEmpty { null })
        .setLabel(title.ifEmpty { null })
        .build()
      if (args.optBoolean("select")) wantSub = lang to title
      main.removeCallbacks(rebuild)
      main.postDelayed(rebuild, 400)
    }
    invoke.resolve()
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
    o.put("position", p.currentPosition / 1000.0)
    var aid: Any = "no"
    var sid: Any = "no"
    var audioLang: Any = JSONObject.NULL
    numbered(p.currentTracks, C.TRACK_TYPE_AUDIO).forEachIndexed { n, r ->
      if (r.group.isTrackSelected(r.index)) {
        aid = n + 1
        r.group.getTrackFormat(r.index).language?.let { audioLang = it }
      }
    }
    numbered(p.currentTracks, C.TRACK_TYPE_TEXT).forEachIndexed { n, r ->
      if (r.group.isTrackSelected(r.index)) sid = n + 1
    }
    o.put("aid", aid)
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
    invoke.resolve()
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
  override fun onPause() {
    foreground = false
    player?.let { if (it.playWhenReady) it.playWhenReady = false }
    main.removeCallbacks(ticker)
  }

  // Back in front: the film stays paused (the person presses play), as on leaving.
  override fun onResume() {
    foreground = true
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

  override fun onDestroy() {
    main.removeCallbacks(ticker)
    player?.release()
    player = null
  }
}
