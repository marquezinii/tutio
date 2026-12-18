package app.tutio.android

import android.app.Activity
import android.app.PendingIntent
import android.app.job.JobInfo
import android.app.job.JobParameters
import android.app.job.JobScheduler
import android.app.job.JobService
import android.content.BroadcastReceiver
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInstaller
import android.content.pm.PackageManager
import android.content.pm.SigningInfo
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.provider.Settings
import android.util.Log
import android.webkit.WebView
import androidx.appcompat.app.AppCompatActivity
import androidx.core.content.pm.PackageInfoCompat
import androidx.core.os.HandlerCompat
import androidx.lifecycle.DefaultLifecycleObserver
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.ProcessLifecycleOwner
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.io.File
import java.util.concurrent.Executors

@InvokeArg
class StageArgs {
  lateinit var path: String
  var versionCode: Long = 0
  /** Its version name, for Settings after a restart. */
  var version: String? = null
}

@InvokeArg
class HoldArgs {
  var ms: Long = 0
}

/**
 * Installs Tutio's own updates without asking. Rust downloads the APK and checks its SHA-256;
 * `stage` checks it is a newer Tutio signed like this one and, while the app is still on
 * screen, copies it into a PackageInstaller session. The next time Tutio sits in the background
 * with nothing playing, only that session is committed (quick, so the process isn't frozen
 * halfway). Android installs it with no window and no tap when Tutio updates itself on Android
 * 12+ and may install apps (the "install unknown apps" switch). Anything that would need a tap
 * waits for the person in Settings instead. If the process dies before that moment (swiped away
 * from recent apps), [UpdateJob] commits it.
 */
@TauriPlugin
class UpdatePlugin(private val activity: Activity) : Plugin(activity) {
  private val context: Context get() = activity.applicationContext

  override fun load(webView: WebView) {
    // The whole app went to the background (all activities stopped): the quiet moment.
    Handler(Looper.getMainLooper()).post {
      ProcessLifecycleOwner.get().lifecycle.addObserver(object : DefaultLifecycleObserver {
        override fun onStop(owner: LifecycleOwner) = Updates.installQuietly(context)
      })
    }
  }

  // The activity left the screen: in case the process dies before the timer above fires, a job
  // commits the update a little later. Here, not on the process-wide stop, which comes 0.7 s
  // later: a quick swipe from recent apps ends the process before that.
  override fun onStop(activity: AppCompatActivity) = Updates.scheduleQuiet(context)

  // Back on screen: neither the timer nor the job may install now. A good moment to write the
  // session ahead, if the person just allowed installs in Android's settings.
  override fun onResume(activity: AppCompatActivity) {
    Updates.cancelQuiet(context)
    Updates.prepareAhead(context)
  }

  @Command
  fun stage(invoke: Invoke) {
    val args = invoke.parseArgs(StageArgs::class.java)
    Updates.stage(context, args.path, args.versionCode, args.version) { problem ->
      if (problem == null) invoke.resolve() else invoke.reject(problem)
    }
  }

  @Command
  fun clear(invoke: Invoke) {
    Updates.clear(context)
    invoke.resolve()
  }

  /**
   * `blocked`: what keeps the staged update from installing by itself, if anything; `ready`:
   * the version staged (an earlier run's too); `installedCode`: this app's versionCode;
   * `watching`: a video is open.
   */
  @Command
  fun state(invoke: Invoke) {
    val result = JSObject()
    Updates.blocked(context)?.let { result.put("blocked", it) }
    Updates.readyVersion(context)?.let { result.put("ready", it) }
    result.put("installedCode", Updates.installedCode(context))
    result.put("watching", PlayerPlugin.watching)
    invoke.resolve(result)
  }

  /**
   * The page sent the person somewhere on purpose (a link, a file picker, the email with a
   * code): no quiet install for [HoldArgs.ms] even if they stay away. 0 lets go.
   */
  @Command
  fun hold(invoke: Invoke) {
    Updates.hold(context, invoke.parseArgs(HoldArgs::class.java).ms)
    invoke.resolve()
  }

  /**
   * Whether downloading now could cost the person money. Wi-Fi behind a VPN counts as free
   * (VPNs are marked metered by default since Android 10); no network at all counts as metered.
   */
  @Command
  fun network(invoke: Invoke) {
    val cm = context.getSystemService(ConnectivityManager::class.java)
    val caps = cm?.activeNetwork?.let { cm.getNetworkCapabilities(it) }
    val free = caps != null && (
      caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED) ||
        (caps.hasTransport(NetworkCapabilities.TRANSPORT_VPN) &&
          (caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) ||
            caps.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET)))
      )
    val result = JSObject()
    result.put("metered", !free)
    invoke.resolve(result)
  }

  /** Android 8+: the per-app switch that lets Tutio install apps (its own updates). */
  @Command
  fun openPermission(invoke: Invoke) {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
      // Turning the switch on would otherwise install the update under the person while they
      // are still in Android's settings.
      Updates.hold(context, 10 * 60 * 1000L)
      activity.startActivity(
        Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:${activity.packageName}"))
      )
    }
    invoke.resolve()
  }

  /** The person asked from Settings: install now, showing the system's confirmation if it wants one. */
  @Command
  fun installNow(invoke: Invoke) {
    if (Updates.install(context, interactive = true)) invoke.resolve() else invoke.reject("no_pending_update")
  }
}

/** The staged update, kept in preferences so it survives the process (and the install). */
object Updates {
  private const val TAG = "Tutio"
  /** Quiet installs that failed for one build before waiting a day (Settings can still try). */
  private const val MAX_QUIET_FAILURES = 3
  private const val DAY_MS = 24 * 60 * 60 * 1000L
  /** In the background this long before committing: a quick trip to another app (a link,
   * the share sheet) and back doesn't get the app replaced under the person, and the sync the
   * page starts on leaving (1.5 s in) has finished. Under the ~10 s after which Android may
   * freeze a background app. If the process doesn't live that long, [UpdateJob] takes over. */
  private const val SETTLE_MS = 8000L
  private const val JOB_ID = 0x74757064 // "tupd"
  /** The job waits a little longer than the timer, so the timer wins while the process lives;
   * the deadline keeps Android from moving it to a much later batch. */
  private const val JOB_DELAY_MS = SETTLE_MS + 2_000
  private const val JOB_WINDOW_MS = 120_000L
  /** A commit this recent is still installing: another one would trip Android's limit of one
   * silent update every 30 s, which then asks for a tap ("confirm") for this build. */
  private const val COMMIT_GRACE_MS = 2 * 60 * 1000L
  /** The longest the page may hold quiet installs back. */
  private const val MAX_HOLD_MS = 30 * 60 * 1000L
  /** Set by the developer-verification check when an install fails (Android 16.1+). */
  private const val VERIFICATION_REASON = "android.content.pm.extra.DEVELOPER_VERIFICATION_FAILURE_REASON"
  private const val VERIFICATION_NETWORK = 1
  private const val VERIFICATION_BLOCKED = 2

  private val main = Handler(Looper.getMainLooper())
  /** Tags the timer's callback, so coming back cancels it. */
  private val TIMER = Any()
  /** Writing sessions and committing them, one at a time and in order: "Install now" tapped
   * while the session is still being written waits for it instead of doing nothing. */
  private val worker = Executors.newSingleThreadExecutor()

  private fun prefs(ctx: Context) = ctx.getSharedPreferences("tutio-update", Context.MODE_PRIVATE)

  private fun staged(ctx: Context): File? =
    prefs(ctx).getString("path", null)?.let(::File)?.takeIf { it.isFile }

  private fun mayInstall(ctx: Context) =
    Build.VERSION.SDK_INT < Build.VERSION_CODES.O || ctx.packageManager.canRequestPackageInstalls()

  /** Android 12 lets an app update itself without a tap (SessionParams.setRequireUserAction),
   * except on phones that refused it already (Xiaomi's HyperOS rejects such sessions with
   * "Permission denied"); a system update there gets another try. */
  private fun canBeSilent(ctx: Context) =
    Build.VERSION.SDK_INT >= Build.VERSION_CODES.S &&
      prefs(ctx).getString("noSilent", null) != Build.FINGERPRINT

  private fun inBackground() =
    !ProcessLifecycleOwner.get().lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED)

  fun installedCode(ctx: Context): Long {
    @Suppress("DEPRECATION")
    val info = ctx.packageManager.getPackageInfo(ctx.packageName, 0)
    return PackageInfoCompat.getLongVersionCode(info)
  }

  /** Samsung's Auto Blocker (One UI 6.1.1+, often on by default) also keeps the "install
   * unknown apps" switch from turning on: Settings says where to turn it off. */
  private fun autoBlockerLikely() =
    Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE &&
      Build.MANUFACTURER.equals("samsung", ignoreCase = true)

  /** Too many quiet failures lately: wait a day before trying quietly again. */
  private fun restingAfterFailures(ctx: Context): Boolean {
    val p = prefs(ctx)
    if (p.getInt("failures", 0) < MAX_QUIET_FAILURES) return false
    if (System.currentTimeMillis() - p.getLong("failedAt", 0) > DAY_MS) {
      p.edit().putInt("failures", 0).apply()
      return false
    }
    return true
  }

  /** The system asked for a tap: Settings offers it. A day later one more quiet try, since what
   * asked (a busy verifier, another installer's claim) may have passed. */
  private fun waitingForTap(ctx: Context): Boolean {
    val p = prefs(ctx)
    if (p.getString("result", null) != "confirm") return false
    return System.currentTimeMillis() - p.getLong("confirmAt", 0) < DAY_MS
  }

  /**
   * Takes the APK Rust downloaded (hash already checked) if it really is the next Tutio: this
   * app, the build the feed announced, newer than the installed one, signed by the same key.
   * Anything else would install as the same version again and again, or fail every time.
   * [done] gets null, or the error the page shows. What can't be read here passes: Android
   * checks it again when installing, and a wrong refusal would stop every update for good.
   */
  fun stage(ctx: Context, path: String, versionCode: Long, version: String?, done: (String?) -> Unit) {
    worker.execute {
      val problem = try {
        checkApk(ctx, File(path), versionCode)
      } catch (e: Exception) {
        Log.w(TAG, "update APK not checked here; Android checks it when installing", e)
        null
      }
      if (problem != null) {
        Log.w(TAG, "update APK rejected: $problem")
        done(problem)
        return@execute
      }
      val p = prefs(ctx)
      if (p.getLong("code", 0) != versionCode) {
        abandonSession(ctx)
        p.edit()
          .putString("path", path)
          .putLong("code", versionCode)
          .putString("version", version)
          .putInt("failures", 0)
          .remove("result")
          .remove("confirmAt")
          .apply()
      } else {
        p.edit().putString("path", path).putString("version", version).apply()
      }
      done(null)
      prepareLocked(ctx)
    }
  }

  /** Copies the staged APK into a session while the app runs, when it will install by itself:
   * the background moment then only has to commit it. Otherwise "Install now" writes it. Not
   * during a video: tens of MB written beside the stream; the next return to the app does it. */
  fun prepareAhead(ctx: Context) {
    worker.execute { prepareLocked(ctx) }
  }

  private fun prepareLocked(ctx: Context) {
    try {
      if (staged(ctx) != null && !PlayerPlugin.watching && quietPossible(ctx) && !sessionReady(ctx)) {
        prepareSessionLocked(ctx)
      }
    } catch (e: Exception) {
      Log.w(TAG, "update session could not be prepared", e)
    }
  }

  private fun checkApk(ctx: Context, apk: File, code: Long): String? {
    val pm = ctx.packageManager
    val signed = Build.VERSION.SDK_INT >= Build.VERSION_CODES.P
    val flags = if (signed) PackageManager.GET_SIGNING_CERTIFICATES else 0
    val archive = pm.getPackageArchiveInfo(apk.path, flags)
    if (archive == null) {
      Log.w(TAG, "update APK not readable here; Android checks it when installing")
      return null
    }
    val archiveCode = PackageInfoCompat.getLongVersionCode(archive)
    if (archive.packageName != ctx.packageName || archiveCode != code || archiveCode <= installedCode(ctx)) {
      return "update_mismatch"
    }
    if (signed) {
      val installed = pm.getPackageInfo(ctx.packageName, PackageManager.GET_SIGNING_CERTIFICATES)
      val theirs = signers(archive.signingInfo)
      val ours = signers(installed.signingInfo)
      // Only a clear mismatch: both known, no key in common (a rotation Android accepts keeps
      // the old key in the history).
      if (theirs.isNotEmpty() && ours.isNotEmpty() && theirs.intersect(ours).isEmpty()) {
        return "update_signature"
      }
    }
    return null
  }

  private fun signers(info: SigningInfo?): Set<String> {
    if (info == null) return emptySet()
    val certs = if (info.hasMultipleSigners()) info.apkContentsSigners else info.signingCertificateHistory
    return certs.orEmpty().map { it.toCharsString() }.toSet()
  }

  /** The version staged and still to install, if any. */
  fun readyVersion(ctx: Context): String? {
    if (staged(ctx) == null || alreadyInstalled(ctx)) return null
    return prefs(ctx).getString("version", null)
  }

  /** Forgets the staged update. Keeps what was learned about the phone itself. */
  fun clear(ctx: Context) {
    abandonSession(ctx)
    val p = prefs(ctx)
    val noSilent = p.getString("noSilent", null)
    p.edit().clear().apply { noSilent?.let { putString("noSilent", it) } }.apply()
  }

  fun blocked(ctx: Context): String? {
    if (staged(ctx) == null) return null
    val result = prefs(ctx).getString("result", null)
    return when {
      !mayInstall(ctx) -> if (autoBlockerLikely()) "autoblocker" else "permission"
      result == "unverified" || result == "incompatible" -> result
      !canBeSilent(ctx) || waitingForTap(ctx) -> "confirm"
      result == "space" -> "space"
      restingAfterFailures(ctx) -> "retry"
      else -> null
    }
  }

  /** No quiet install until [ms] from now (at most half an hour, 0 lets go). In preferences, so
   * a job in a fresh process sees it too. */
  fun hold(ctx: Context, ms: Long) {
    val edit = prefs(ctx).edit()
    if (ms <= 0) {
      edit.remove("holdUntil")
    } else {
      edit.putLong("holdUntil", SystemClock.elapsedRealtime() + ms.coerceAtMost(MAX_HOLD_MS))
    }
    edit.apply()
  }

  /** What is left of a hold; 0 when none (or the phone restarted since: the clock went back). */
  private fun holdLeft(ctx: Context): Long {
    val left = prefs(ctx).getLong("holdUntil", 0) - SystemClock.elapsedRealtime()
    return if (left in 1..MAX_HOLD_MS) left else 0
  }

  fun installQuietly(ctx: Context) {
    if (!canBeSilent(ctx)) return
    main.removeCallbacksAndMessages(TIMER)
    HandlerCompat.postDelayed(main, { if (quietInstallDue(ctx)) install(ctx, interactive = false) }, TIMER, SETTLE_MS)
  }

  /** A quiet install may go ahead now: the app is in the background with no video open, the
   * page isn't holding it back, and nothing keeps the update from installing silently. */
  fun quietInstallDue(ctx: Context): Boolean =
    inBackground() && !PlayerPlugin.watching && holdLeft(ctx) == 0L && quietPossible(ctx)

  /** Everything but the moment: a staged build newer than the installed one, not committed
   * already, that Android would install without a tap. */
  private fun quietPossible(ctx: Context): Boolean {
    if (!canBeSilent(ctx) || !mayInstall(ctx)) return false
    val result = prefs(ctx).getString("result", null)
    if (result == "unverified" || result == "incompatible" || waitingForTap(ctx)) return false
    if (restingAfterFailures(ctx) || staged(ctx) == null) return false
    if (alreadyInstalled(ctx)) {
      clear(ctx)
      return false
    }
    return !committing(ctx)
  }

  /** The staged build is installed already (its success broadcast never came, or a job from
   * before the update ran): committing it again would only fail. */
  private fun alreadyInstalled(ctx: Context): Boolean =
    prefs(ctx).getLong("code", 0) in 1..installedCode(ctx)

  /** This build was committed moments ago and Android is still installing it. */
  private fun committing(ctx: Context): Boolean {
    val p = prefs(ctx)
    if (p.getLong("committedCode", 0) != p.getLong("code", -1)) return false
    // Negative: the phone restarted since, so that install is long over.
    val since = SystemClock.elapsedRealtime() - p.getLong("committedAt", 0)
    return since in 0 until COMMIT_GRACE_MS
  }

  /** Android 12+: asks for [UpdateJob] in case the process dies before the quiet moment's timer
   * fires, or after a hold ends with the person still away. Runs in the activity's onStop, so
   * it never throws. */
  fun scheduleQuiet(ctx: Context) {
    try {
      if (!quietPossible(ctx)) return
      val wait = maxOf(JOB_DELAY_MS, holdLeft(ctx) + 2_000)
      val job = JobInfo.Builder(JOB_ID, ComponentName(ctx, UpdateJob::class.java))
        .setMinimumLatency(wait)
        .setOverrideDeadline(wait + JOB_WINDOW_MS)
        .build()
      ctx.getSystemService(JobScheduler::class.java)?.schedule(job)
    } catch (e: Exception) {
      Log.w(TAG, "quiet update job not scheduled", e)
    }
  }

  /** The app is on screen again (or the update went in): neither the timer nor the job. */
  fun cancelQuiet(ctx: Context) {
    main.removeCallbacksAndMessages(TIMER)
    try {
      ctx.getSystemService(JobScheduler::class.java)?.cancel(JOB_ID)
    } catch (e: Exception) {
      Log.w(TAG, "quiet update job not cancelled", e)
    }
  }

  /**
   * Commits the update, after whatever the worker is doing. False when nothing is staged. A
   * quiet install looks once more right before committing: writing the session can take a few
   * seconds, and the person may be back by then. [done] (the job) runs once the attempt is over.
   */
  fun install(ctx: Context, interactive: Boolean, done: (() -> Unit)? = null): Boolean {
    if (staged(ctx) == null) return false
    worker.execute {
      try {
        // Already going in: Android closes the app any moment now.
        if (committing(ctx)) return@execute
        if (!interactive && !quietInstallDue(ctx)) return@execute
        val id = if (sessionReady(ctx)) prefs(ctx).getInt("session", -1) else prepareSessionLocked(ctx)
        if (id < 0) return@execute
        if (!interactive && !quietInstallDue(ctx)) return@execute
        commit(ctx, id, interactive)
        // The job isn't needed any more; when this is the job, it ends by itself.
        if (done == null) cancelQuiet(ctx)
      } catch (e: Exception) {
        Log.w(TAG, "update install could not start", e)
        failed(ctx)
      } finally {
        done?.invoke()
      }
    }
    return true
  }

  private fun sessionReady(ctx: Context): Boolean {
    val id = prefs(ctx).getInt("session", -1)
    if (id < 0) return false
    val info = ctx.packageManager.packageInstaller.getSessionInfo(id)
    // Fully staged: setStagingProgress(1) shows as 0.8 overall (the rest is the system's).
    return info != null && !info.isActive && info.progress >= 0.79f
  }

  /** A new session holding the staged APK, written and synced. Returns its id, or -1. Every
   * other session of Tutio's goes first: ones left by a process that died while writing, or
   * waiting for a tap nobody gave, count against Android's limit of 50. */
  private fun prepareSessionLocked(ctx: Context): Int {
    val apk = staged(ctx) ?: return -1
    abandonSession(ctx)
    val installer = ctx.packageManager.packageInstaller
    for (other in installer.mySessions) {
      try {
        installer.abandonSession(other.sessionId)
      } catch (_: Exception) {
        // Committed already, or gone.
      }
    }
    val params = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL)
    params.setAppPackageName(ctx.packageName)
    params.setSize(apk.length())
    val silent = canBeSilent(ctx)
    if (silent) params.setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_NOT_REQUIRED)
    val id = installer.createSession(params)
    try {
      installer.openSession(id).use { session ->
        session.openWrite("tutio.apk", 0, apk.length()).use { out ->
          apk.inputStream().use { it.copyTo(out) }
          session.fsync(out)
        }
        session.setStagingProgress(1f)
      }
    } catch (e: Exception) {
      installer.abandonSession(id)
      throw e
    }
    prefs(ctx).edit().putInt("session", id).putBoolean("sessionSilent", silent).apply()
    return id
  }

  private fun commit(ctx: Context, id: Int, interactive: Boolean) {
    val p = prefs(ctx)
    val done = Intent(ctx, UpdateReceiver::class.java)
      .putExtra(UpdateReceiver.INTERACTIVE, interactive)
      .putExtra(UpdateReceiver.SILENT, p.getBoolean("sessionSilent", false))
    // Mutable: the system adds the status to it. Explicit, so that is allowed.
    val flags = PendingIntent.FLAG_UPDATE_CURRENT or
      (if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) PendingIntent.FLAG_MUTABLE else 0)
    ctx.packageManager.packageInstaller.openSession(id).use { session ->
      // A committed session is spent whatever happens: a retry needs a new one. Written now,
      // and synchronously: a successful install ends this process.
      p.edit()
        .remove("session")
        .putLong("committedCode", p.getLong("code", 0))
        .putLong("committedAt", SystemClock.elapsedRealtime())
        .commit()
      session.commit(PendingIntent.getBroadcast(ctx, id, done, flags).intentSender)
    }
  }

  private fun abandonSession(ctx: Context) {
    val id = prefs(ctx).getInt("session", -1)
    if (id < 0) return
    prefs(ctx).edit().remove("session").apply()
    try {
      ctx.packageManager.packageInstaller.abandonSession(id)
    } catch (_: Exception) {
      // Already gone (committed, expired, or the system cleaned it up).
    }
  }

  /** How a commit ended, kept for diagnosis (`adb shell run-as app.tutio.android cat
   * shared_prefs/tutio-update.xml`); the commit is over either way. */
  fun settled(ctx: Context, status: Int, message: String?) {
    prefs(ctx).edit()
      .putInt("lastStatus", status)
      .putString("lastMessage", message?.take(300))
      .putLong("lastAt", System.currentTimeMillis())
      .remove("committedCode")
      .remove("committedAt")
      .apply()
  }

  /** A failed quiet install: counts toward the day's rest; [kind] "space" also tells Settings. */
  fun failed(ctx: Context, kind: String = "failed") {
    val p = prefs(ctx)
    p.edit()
      .putString("result", kind)
      .putInt("failures", p.getInt("failures", 0) + 1)
      .putLong("failedAt", System.currentTimeMillis())
      .apply()
  }

  fun result(ctx: Context, value: String?) {
    val edit = prefs(ctx).edit()
    if (value == null) edit.remove("result") else edit.putString("result", value)
    if (value == "confirm") edit.putLong("confirmAt", System.currentTimeMillis())
    edit.apply()
  }

  /** This phone refused a session that asked for no tap: from now on (until a system update)
   * sessions leave it to the system, which asks. */
  fun refuseSilent(ctx: Context) {
    prefs(ctx).edit().putString("noSilent", Build.FINGERPRINT).apply()
  }

  /** The system's own screen for a pending install (its confirmation, or why it was blocked).
   * Only when the person asked: a quiet install never puts a window up. */
  fun showSystemScreen(ctx: Context, intent: Intent) {
    val screen = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
      intent.getParcelableExtra(Intent.EXTRA_INTENT, Intent::class.java)
    } else {
      @Suppress("DEPRECATION") intent.getParcelableExtra(Intent.EXTRA_INTENT)
    }
    screen?.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)?.let(ctx::startActivity)
  }

  internal fun verificationReason(intent: Intent) = intent.getIntExtra(VERIFICATION_REASON, -1)
  internal const val UNVERIFIED = VERIFICATION_BLOCKED
  internal const val VERIFIER_OFFLINE = VERIFICATION_NETWORK
}

/**
 * The quiet install's second chance. Swiping Tutio away from recent apps (or Android reclaiming
 * memory) ends the process, and the timer in [Updates.installQuietly] with it. This job, asked
 * for when the activity stops and cancelled when it comes back, then starts a fresh process a
 * little later that commits the session already written. Not persisted: after a restart the
 * update waits for the next time the app is left.
 */
class UpdateJob : JobService() {
  override fun onStartJob(params: JobParameters): Boolean {
    val ctx = applicationContext
    if (!Updates.quietInstallDue(ctx)) return false
    return Updates.install(ctx, interactive = false) { jobFinished(params, false) }
  }

  // Stopped early: the install looks again right before committing, and leaving the app next
  // time asks for another job.
  override fun onStopJob(params: JobParameters) = false
}

/** Hears how an install session ended. A successful self-update replaces the process first. */
class UpdateReceiver : BroadcastReceiver() {
  companion object {
    const val INTERACTIVE = "interactive"
    /** The session asked for no tap (USER_ACTION_NOT_REQUIRED). */
    const val SILENT = "silent"
  }

  override fun onReceive(context: Context, intent: Intent) {
    val status = intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)
    val message = intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE)
    val interactive = intent.getBooleanExtra(INTERACTIVE, false)
    val silent = intent.getBooleanExtra(SILENT, false)
    val verification = Updates.verificationReason(intent)
    Updates.settled(context, status, message)
    if (status != PackageInstaller.STATUS_SUCCESS) {
      Log.w("Tutio", "update install ended: status=$status verification=$verification $message")
    }
    when {
      status == PackageInstaller.STATUS_SUCCESS -> Updates.clear(context)
      // Android's developer verification blocked it: no tap will help. When the person asked,
      // the system's screen says why.
      verification == Updates.UNVERIFIED -> {
        Updates.result(context, "unverified")
        if (interactive) Updates.showSystemScreen(context, intent)
      }
      // The verifier couldn't be reached: not this build's fault, nothing to count. Next time.
      verification == Updates.VERIFIER_OFFLINE ->
        if (interactive && status == PackageInstaller.STATUS_PENDING_USER_ACTION) {
          Updates.showSystemScreen(context, intent)
        }
      // HyperOS refuses sessions that ask for no tap before showing anything. Learn it once,
      // and when the person asked, go again the ordinary way (the system's confirmation).
      silent && status != PackageInstaller.STATUS_PENDING_USER_ACTION &&
        message?.contains("Permission denied", ignoreCase = true) == true -> {
        Updates.refuseSilent(context)
        if (interactive) Updates.install(context, interactive = true)
      }
      status == PackageInstaller.STATUS_PENDING_USER_ACTION -> {
        Updates.result(context, "confirm")
        if (interactive) Updates.showSystemScreen(context, intent)
      }
      // The person said no to the system's window: theirs to change their mind on in Settings.
      status == PackageInstaller.STATUS_FAILURE_ABORTED -> Updates.result(context, "confirm")
      // Signed by another key (a copy from elsewhere): only reinstalling from the site helps.
      status == PackageInstaller.STATUS_FAILURE_INCOMPATIBLE -> Updates.result(context, "incompatible")
      status == PackageInstaller.STATUS_FAILURE_STORAGE -> Updates.failed(context, "space")
      else -> Updates.failed(context)
    }
  }
}
